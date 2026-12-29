use crate::api::auth::AuthHost;
use crate::auth::{generate_room_code, generate_token, hash_token};
use crate::error::{ApiError, ApiResult};
use crate::models::{Game, Player, Session};
use crate::state::AppState;
use crate::ws::runtime::{RoomRuntime, parse_playlist};
use crate::ws::{Outgoing, PlayerScore, Room, RoomCommand};
use axum::Json;
use axum::extract::{ConnectInfo, Path, State};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateSession {
    pub game_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct JoinSession {
    pub name: String,
    #[serde(default = "default_emoji")]
    pub emoji: String,
}

fn default_emoji() -> String {
    "🙂".into()
}

/// POST /api/sessions — host opens a new room (lobby).
pub async fn create_session(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Json(body): Json<CreateSession>,
) -> ApiResult<Json<serde_json::Value>> {
    // Generate a unique room code (retry on the rare collision).
    let mut code = generate_room_code();
    for _ in 0..5 {
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE room_code = $1 AND status IN ('lobby','running'))",
        )
        .bind(&code)
        .fetch_one(&state.db)
        .await?;
        if !exists {
            break;
        }
        code = generate_room_code();
    }

    let session = sqlx::query_as::<_, Session>(
        r#"INSERT INTO sessions (game_id, host_id, room_code, status, state)
           VALUES ($1, $2, $3, 'lobby', '{}'::jsonb) RETURNING *"#,
    )
    .bind(body.game_id)
    .bind(host.id)
    .bind(&code)
    .fetch_one(&state.db)
    .await?;

    state.rooms.write().await.insert(code, Room::new());
    crate::metrics::Metrics::inc(&state.metrics.sessions_created);

    Ok(Json(
        json!({ "session": session, "room_code": session.room_code }),
    ))
}

/// GET /api/sessions/:code — public room info (for the join screen).
pub async fn get_session(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let session = sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE room_code = $1")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let players = sqlx::query_as::<_, Player>(
        "SELECT * FROM players WHERE session_id = $1 ORDER BY joined_at",
    )
    .bind(session.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "session": session, "players": players })))
}

/// POST /api/sessions/:code/join — a player joins, receives a reconnect token.
pub async fn join_session(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(code): Path<String>,
    Json(body): Json<JoinSession>,
) -> ApiResult<Json<serde_json::Value>> {
    if !state.join_rl.lock().unwrap().check(addr.ip()) {
        crate::metrics::Metrics::inc(&state.metrics.rate_limited);
        return Err(ApiError::RateLimited);
    }
    if body.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name is required".into()));
    }
    let session = sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE room_code = $1")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if session.status != "lobby" && session.status != "running" {
        return Err(ApiError::Conflict("session is not joinable".into()));
    }

    // Capacity check against the live room (authoritative player roster).
    if let Some(room) = state.rooms.read().await.get(&code)
        && room.players.len() >= state.config.max_players
    {
        return Err(ApiError::Conflict("room is full".into()));
    }

    let token = generate_token();
    let player = sqlx::query_as::<_, Player>(
        r#"INSERT INTO players (session_id, name, emoji, reconnect_token_hash)
           VALUES ($1, $2, $3, $4) RETURNING *"#,
    )
    .bind(session.id)
    .bind(&body.name)
    .bind(&body.emoji)
    .bind(hash_token(&token))
    .fetch_one(&state.db)
    .await?;

    if let Some(room) = state.rooms.write().await.get_mut(&code) {
        room.players.insert(
            player.id,
            PlayerScore {
                player_id: player.id,
                name: player.name.clone(),
                emoji: player.emoji.clone(),
                score: 0,
                is_active: true,
            },
        );
        room.broadcast(Outgoing::all(room.scores_message()));
    }
    crate::metrics::Metrics::inc(&state.metrics.players_joined);

    Ok(Json(
        json!({ "player": player, "reconnect_token": token, "session_id": session.id }),
    ))
}

/// POST /api/sessions/:code/start — host starts the game; spawns the round runtime.
pub async fn start_session(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path(code): Path<String>,
) -> ApiResult<Json<Session>> {
    let session = load_owned(&state, &code, host.id).await?;
    if session.status != "lobby" {
        return Err(ApiError::Conflict("session already started".into()));
    }

    // Load the round playlist from the game definition (empty = free-play lobby).
    let playlist = match session.game_id {
        Some(gid) => {
            let game = sqlx::query_as::<_, Game>("SELECT * FROM games WHERE id = $1")
                .bind(gid)
                .fetch_optional(&state.db)
                .await?
                .ok_or(ApiError::NotFound)?;
            parse_playlist(&game.rounds)
        }
        None => Vec::new(),
    };

    let updated = sqlx::query_as::<_, Session>(
        "UPDATE sessions SET status = 'running' WHERE id = $1 RETURNING *",
    )
    .bind(session.id)
    .fetch_one(&state.db)
    .await?;

    // Spawn the runtime actor and attach its command channel to the room.
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(256);
    {
        let mut rooms = state.rooms.write().await;
        let room = rooms.get_mut(&code).ok_or(ApiError::NotFound)?;
        room.status = "running".into();
        room.cmd = Some(cmd_tx);
        let runtime = RoomRuntime::new(
            state.clone(),
            code.clone(),
            session.id,
            state.config.games_dir.clone().into(),
            playlist,
            room.players.clone(),
            room.tx.clone(),
            cmd_rx,
        );
        tokio::spawn(runtime.run());
    }

    Ok(Json(updated))
}

/// POST /api/sessions/:code/finish — host ends the game; results are persisted.
pub async fn finish_session(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path(code): Path<String>,
) -> ApiResult<Json<Session>> {
    let session = load_owned(&state, &code, host.id).await?;

    // If a runtime is active, let it persist results and clean up.
    let sent = {
        let rooms = state.rooms.read().await;
        match rooms.get(&code) {
            Some(room) => room.send_cmd(RoomCommand::Finish).await,
            None => false,
        }
    };
    if sent {
        // Wait briefly for the runtime to persist, then return the durable row.
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let row = sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE id = $1")
                .bind(session.id)
                .fetch_one(&state.db)
                .await?;
            if row.status == "finished" {
                return Ok(Json(row));
            }
        }
    }

    // Fallback (lobby / no runtime): persist current scores directly.
    let scores: Vec<PlayerScore> = state
        .rooms
        .read()
        .await
        .get(&code)
        .map(|r| r.players.values().cloned().collect())
        .unwrap_or_default();
    let updated = sqlx::query_as::<_, Session>(
        "UPDATE sessions SET status = 'finished', finished_at = now(), state = $2 WHERE id = $1 RETURNING *",
    )
    .bind(session.id)
    .bind(serde_json::json!({ "final_scores": scores }))
    .fetch_one(&state.db)
    .await?;
    state.rooms.write().await.remove(&code);
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
pub struct ScoreAdjust {
    pub delta: i32,
}

/// POST /api/sessions/:code/players/:pid/score — host manual +/- score.
pub async fn adjust_score(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path((code, pid)): Path<(String, Uuid)>,
    Json(body): Json<ScoreAdjust>,
) -> ApiResult<Json<serde_json::Value>> {
    load_owned(&state, &code, host.id).await?;
    {
        let rooms = state.rooms.read().await;
        let room = rooms.get(&code).ok_or(ApiError::NotFound)?;
        // Running: route through the runtime so Lua state and broadcasts stay consistent.
        if room
            .send_cmd(RoomCommand::AdjustScore {
                player_id: pid,
                delta: body.delta,
            })
            .await
        {
            return Ok(Json(json!({ "ok": true })));
        }
    }

    // Lobby: adjust directly.
    let mut rooms = state.rooms.write().await;
    let room = rooms.get_mut(&code).ok_or(ApiError::NotFound)?;
    let p = room.players.get_mut(&pid).ok_or(ApiError::NotFound)?;
    p.score += body.delta;
    let score = p.score;
    room.broadcast(Outgoing::all(room.scores_message()));
    drop(rooms);
    sqlx::query("UPDATE players SET score = $2 WHERE id = $1")
        .bind(pid)
        .bind(score)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true, "score": score })))
}

/// DELETE /api/sessions/:code/players/:pid — host kicks a player.
pub async fn kick_player(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path((code, pid)): Path<(String, Uuid)>,
) -> ApiResult<axum::http::StatusCode> {
    load_owned(&state, &code, host.id).await?;
    {
        let rooms = state.rooms.read().await;
        if let Some(room) = rooms.get(&code)
            && room.send_cmd(RoomCommand::Kick { player_id: pid }).await
        {
            return Ok(axum::http::StatusCode::NO_CONTENT);
        }
    }
    // Lobby: remove directly.
    let mut rooms = state.rooms.write().await;
    if let Some(room) = rooms.get_mut(&code) {
        room.players.remove(&pid);
        room.broadcast(Outgoing::all(room.scores_message()));
    }
    drop(rooms);
    sqlx::query("UPDATE players SET is_active = false WHERE id = $1")
        .bind(pid)
        .execute(&state.db)
        .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// DELETE /api/sessions/:code — host aborts/removes a session.
pub async fn delete_session(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path(code): Path<String>,
) -> ApiResult<axum::http::StatusCode> {
    let session = load_owned(&state, &code, host.id).await?;
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(session.id)
        .execute(&state.db)
        .await?;
    // Tell connected clients the room is gone before dropping the channel,
    // so they exit instead of silently reconnecting forever.
    {
        let mut rooms = state.rooms.write().await;
        if let Some(room) = rooms.remove(&code) {
            room.broadcast(crate::ws::Outgoing::all(crate::ws::ServerMessage::Error {
                message: "room closed by host".into(),
            }));
        }
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// GET /api/sessions — host's session history.
pub async fn list_sessions(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
) -> ApiResult<Json<Vec<Session>>> {
    let sessions = sqlx::query_as::<_, Session>(
        "SELECT * FROM sessions WHERE host_id = $1 ORDER BY created_at DESC",
    )
    .bind(host.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(sessions))
}

async fn load_owned(state: &AppState, code: &str, host_id: Uuid) -> ApiResult<Session> {
    let session = sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE room_code = $1")
        .bind(code)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if session.host_id != host_id {
        return Err(ApiError::Forbidden);
    }
    Ok(session)
}
