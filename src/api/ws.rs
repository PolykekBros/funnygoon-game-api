use crate::auth::hash_token;
use crate::error::{ApiError, ApiResult};
use crate::models::Player;
use crate::state::AppState;
use crate::ws::{ClientMessage, Role, RoomCommand, ServerMessage};
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::response::Response;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct WsQuery {
    pub role: Role,
    /// Host bearer token (role=host) or player reconnect token (role=player).
    pub token: Option<String>,
    pub player_id: Option<Uuid>,
}

/// GET /ws/:code — upgrade to WebSocket for a room.
pub async fn ws_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    if !state.rooms.read().await.contains_key(&code) {
        return Err(ApiError::NotFound);
    }

    match q.role {
        Role::Host => {
            let token = q.token.as_deref().ok_or(ApiError::Unauthorized)?;
            let hash = hash_token(token);
            let ok = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM hosts h JOIN sessions s ON s.host_id = h.id WHERE h.token_hash = $1 AND s.room_code = $2)",
            )
            .bind(&hash)
            .bind(&code)
            .fetch_one(&state.db)
            .await?;
            if !ok {
                return Err(ApiError::Forbidden);
            }
        }
        Role::Player => {
            let token = q.token.as_deref().ok_or(ApiError::Unauthorized)?;
            let pid = q
                .player_id
                .ok_or_else(|| ApiError::BadRequest("player_id required".into()))?;
            let player = sqlx::query_as::<_, Player>("SELECT * FROM players WHERE id = $1")
                .bind(pid)
                .fetch_optional(&state.db)
                .await?
                .ok_or(ApiError::Unauthorized)?;
            if player.reconnect_token_hash != hash_token(token) {
                return Err(ApiError::Unauthorized);
            }
        }
        Role::Screen => { /* big screen is read-only, no auth needed */ }
    }

    Ok(ws.on_upgrade(move |socket| handle_socket(socket, state, code, q.role, q.player_id)))
}

async fn handle_socket(
    mut socket: WebSocket,
    state: AppState,
    code: String,
    role: Role,
    player_id: Option<Uuid>,
) {
    let mut rx = {
        let rooms = state.rooms.read().await;
        match rooms.get(&code) {
            Some(room) => room.tx.subscribe(),
            None => return,
        }
    };

    // Request a state snapshot (supports reconnect). While the game is
    // running the runtime actor answers; in the lobby there is no runtime,
    // so build the snapshot from the live room roster here.
    let running = {
        let rooms = state.rooms.read().await;
        match rooms.get(&code) {
            Some(room) if room.cmd.is_some() => true,
            Some(room) => {
                let view = serde_json::json!({
                    "status": room.status,
                    "scores": room.players.values().collect::<Vec<_>>(),
                });
                let out = match role {
                    Role::Screen => {
                        crate::ws::Outgoing::screen(ServerMessage::State { role, view })
                    }
                    Role::Host => crate::ws::Outgoing::host(ServerMessage::State { role, view }),
                    Role::Player => match player_id {
                        Some(id) => {
                            crate::ws::Outgoing::player(id, ServerMessage::State { role, view })
                        }
                        None => crate::ws::Outgoing::all(ServerMessage::State { role, view }),
                    },
                };
                room.broadcast(out);
                false
            }
            None => false,
        }
    };
    if running {
        send_cmd(&state, &code, RoomCommand::Snapshot { role, player_id }).await;
    }

    // Per-connection message throttle: burst 2x the sustained rate.
    let rate = state.config.ws_rate_per_sec;
    let mut throttle = crate::ratelimit::RateLimiter::<()>::new(rate * 2, rate as f64);

    state
        .metrics
        .ws_connections
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _guard = WsConnGuard(state.metrics.clone());

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(out) => {
                        if !out.matches(role, player_id) {
                            continue;
                        }
                        if let Ok(text) = serde_json::to_string(&out.msg)
                            && socket.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        crate::metrics::Metrics::inc(&state.metrics.ws_messages_in);
                        if !throttle.check(()) {
                            crate::metrics::Metrics::inc(&state.metrics.rate_limited);
                            let err = ServerMessage::Error {
                                message: "rate limited: slow down".into(),
                            };
                            if let Ok(text) = serde_json::to_string(&err)
                                && socket.send(Message::Text(text.into())).await.is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        if let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) {
                            handle_client_message(&state, &code, role, player_id, client_msg).await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

async fn handle_client_message(
    state: &AppState,
    code: &str,
    role: Role,
    player_id: Option<Uuid>,
    msg: ClientMessage,
) {
    match msg {
        ClientMessage::Ping => {
            let rooms = state.rooms.read().await;
            if let Some(room) = rooms.get(code) {
                room.broadcast(crate::ws::Outgoing::all(ServerMessage::Pong));
            }
        }
        ClientMessage::PlayerAction { payload } => {
            if role != Role::Player {
                return;
            }
            if let Some(pid) = player_id {
                send_cmd(
                    state,
                    code,
                    RoomCommand::PlayerAction {
                        player_id: pid,
                        payload,
                    },
                )
                .await;
            }
        }
        ClientMessage::HostAction { action, payload } => {
            if role != Role::Host {
                return;
            }
            // Reserved core-level navigation: step back through the playlist.
            // Never forwarded to Lua, so round scripts can't shadow it.
            let cmd = if action == "prev_round" {
                RoomCommand::PrevRound
            } else if action == "jump_round" {
                match payload.get("index").and_then(|value| value.as_u64()) {
                    Some(index) => RoomCommand::JumpRound {
                        index: index as usize,
                    },
                    None => return,
                }
            } else {
                RoomCommand::HostAction { action, payload }
            };
            send_cmd(state, code, cmd).await;
        }
    }
}

async fn send_cmd(state: &AppState, code: &str, cmd: RoomCommand) {
    let rooms = state.rooms.read().await;
    if let Some(room) = rooms.get(code) {
        let _ = room.send_cmd(cmd).await;
    }
}

/// Decrements the live-connection gauge when the socket loop exits.
struct WsConnGuard(std::sync::Arc<crate::metrics::Metrics>);

impl Drop for WsConnGuard {
    fn drop(&mut self) {
        self.0
            .ws_connections
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}
