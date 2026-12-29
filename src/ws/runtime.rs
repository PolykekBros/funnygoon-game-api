use crate::lua::{LuaCommand, RoundEngine};
use crate::state::AppState;
use crate::ws::{Outgoing, PlayerScore, RenderTarget, Role, RoomCommand, ServerMessage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;
use uuid::Uuid;

/// One step in a game's round playlist.
#[derive(Debug, Clone)]
pub struct RoundStep {
    pub module: String,
    pub config: serde_json::Value,
}

/// Parse a game's `rounds` JSONB array into playlist steps.
pub fn parse_playlist(rounds: &serde_json::Value) -> Vec<RoundStep> {
    rounds
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let module = v.get("module")?.as_str()?.to_string();
                    let config = v.get("config").cloned().unwrap_or(serde_json::json!({}));
                    Some(RoundStep { module, config })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Per-room runtime actor. Owns the Lua engine and authoritative live state;
/// receives commands over mpsc and broadcasts SDUI messages over the room channel.
pub struct RoomRuntime {
    state: AppState,
    code: String,
    session_id: Uuid,
    games_dir: PathBuf,
    playlist: Vec<RoundStep>,
    round_index: usize,
    engine: Option<RoundEngine>,
    players: HashMap<Uuid, PlayerScore>,
    tx: broadcast::Sender<Outgoing>,
    rx: mpsc::Receiver<RoomCommand>,
    timer_deadline: Option<Instant>,
    finished: bool,
    /// Last rendered view per audience, replayed in reconnect snapshots.
    last_screen_view: Option<serde_json::Value>,
    last_host_view: Option<serde_json::Value>,
    last_player_views: HashMap<Uuid, serde_json::Value>,
}

impl RoomRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: AppState,
        code: String,
        session_id: Uuid,
        games_dir: PathBuf,
        playlist: Vec<RoundStep>,
        players: HashMap<Uuid, PlayerScore>,
        tx: broadcast::Sender<Outgoing>,
        rx: mpsc::Receiver<RoomCommand>,
    ) -> Self {
        Self {
            state,
            code,
            session_id,
            games_dir,
            playlist,
            round_index: 0,
            engine: None,
            players,
            tx,
            rx,
            timer_deadline: None,
            finished: false,
            last_screen_view: None,
            last_host_view: None,
            last_player_views: HashMap::new(),
        }
    }

    pub async fn run(mut self) {
        self.start_round();
        loop {
            if self.finished {
                break;
            }
            let sleep = match self.timer_deadline {
                Some(d) => tokio::time::sleep_until(d),
                None => tokio::time::sleep(Duration::from_secs(3600)),
            };
            tokio::pin!(sleep);
            tokio::select! {
                cmd = self.rx.recv() => {
                    match cmd {
                        Some(c) => self.handle(c).await,
                        None => break,
                    }
                }
                _ = &mut sleep => {
                    if self.timer_deadline.map(|d| Instant::now() >= d).unwrap_or(false) {
                        self.timer_deadline = None;
                        self.call_timer_end();
                    }
                }
            }
        }
    }

    async fn handle(&mut self, cmd: RoomCommand) {
        match cmd {
            RoomCommand::PlayerAction { player_id, payload } => {
                if let Some(engine) = &self.engine
                    && let Err(e) = engine.on_player_action(&player_id.to_string(), payload)
                {
                    self.lua_error(e);
                }
                self.drain();
            }
            RoomCommand::HostAction { action, payload } => {
                if let Some(engine) = &self.engine
                    && let Err(e) = engine.on_host_action(&action, payload)
                {
                    self.lua_error(e);
                }
                self.drain();
            }
            RoomCommand::AdjustScore { player_id, delta } => {
                self.adjust_score(player_id, delta).await;
            }
            RoomCommand::Kick { player_id } => {
                self.kick(player_id).await;
            }
            RoomCommand::Snapshot { role, player_id } => {
                self.send_snapshot(role, player_id);
            }
            RoomCommand::Finish => {
                self.finish().await;
            }
        }
    }

    fn start_round(&mut self) {
        let Some(step) = self.playlist.get(self.round_index).cloned() else {
            // No (more) rounds: show leaderboard and wait for the host to finish.
            self.engine = None;
            crate::metrics::Metrics::inc(&self.state.metrics.rounds_completed);
            self.broadcast(Outgoing::all(ServerMessage::Round {
                event: "completed".into(),
                module: None,
                index: None,
                total: Some(self.playlist.len()),
            }));
            self.broadcast(Outgoing::all(self.scores_msg()));
            return;
        };

        let roster: Vec<serde_json::Value> = self
            .players
            .values()
            .map(|p| serde_json::json!({"id": p.player_id.to_string(), "name": p.name, "emoji": p.emoji, "score": p.score}))
            .collect();
        let dir = self.games_dir.join(&step.module);
        match RoundEngine::load(&dir, &roster, &step.config) {
            Ok(engine) => {
                self.engine = Some(engine);
                crate::metrics::Metrics::inc(&self.state.metrics.rounds_started);
                self.broadcast(Outgoing::all(ServerMessage::Round {
                    event: "started".into(),
                    module: Some(step.module.clone()),
                    index: Some(self.round_index + 1),
                    total: Some(self.playlist.len()),
                }));
                if let Some(engine) = &self.engine
                    && let Err(e) = engine.on_start()
                {
                    self.lua_error(e);
                }
                self.drain();
            }
            Err(e) => {
                tracing::error!(module = %step.module, error = %e, "failed to load round");
                self.broadcast(Outgoing::all(ServerMessage::Error {
                    message: format!("failed to load round '{}'", step.module),
                }));
                // Skip the broken round.
                self.round_index += 1;
                self.start_round();
            }
        }
    }

    fn call_timer_end(&mut self) {
        if let Some(engine) = &self.engine
            && let Err(e) = engine.on_timer_end()
        {
            self.lua_error(e);
        }
        self.drain();
    }

    /// Drain Lua commands and apply/broadcast them.
    fn drain(&mut self) {
        let Some(engine) = &self.engine else { return };
        let cmds = engine.drain_commands();
        let mut finish = false;
        for cmd in cmds {
            match cmd {
                LuaCommand::RenderScreen(view) => {
                    self.last_screen_view = Some(view.clone());
                    self.broadcast(Outgoing::screen(ServerMessage::Render {
                        target: RenderTarget::Screen,
                        view,
                    }));
                }
                LuaCommand::RenderHost(view) => {
                    self.last_host_view = Some(view.clone());
                    self.broadcast(Outgoing::host(ServerMessage::Render {
                        target: RenderTarget::Host,
                        view,
                    }));
                }
                LuaCommand::RenderPlayer { player_id, view } => {
                    let msg = ServerMessage::Render {
                        target: RenderTarget::Player,
                        view: view.clone(),
                    };
                    if player_id == "*" {
                        for id in self.players.keys().copied().collect::<Vec<_>>() {
                            self.last_player_views.insert(id, view.clone());
                            self.broadcast(Outgoing::player(id, msg.clone()));
                        }
                    } else if let Ok(id) = Uuid::parse_str(&player_id) {
                        self.last_player_views.insert(id, view);
                        self.broadcast(Outgoing::player(id, msg));
                    }
                }
                LuaCommand::AddScore { player_id, points } => {
                    if let Ok(id) = Uuid::parse_str(&player_id) {
                        self.apply_score(id, points);
                    }
                }
                LuaCommand::StartTimer { seconds } => {
                    self.timer_deadline =
                        Some(Instant::now() + Duration::from_secs(seconds as u64));
                    self.broadcast(Outgoing::all(ServerMessage::Timer { seconds }));
                }
                LuaCommand::PlaySound { name } => {
                    self.broadcast(Outgoing::all(ServerMessage::Sound { name }));
                }
                LuaCommand::FinishRound => finish = true,
            }
        }
        if finish {
            self.advance_round();
        }
    }

    fn advance_round(&mut self) {
        self.timer_deadline = None;
        self.engine = None;
        self.clear_views();
        self.round_index += 1;
        // Leaderboard between rounds.
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.start_round();
    }

    fn apply_score(&mut self, id: Uuid, delta: i32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.score += delta;
        }
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.persist_player(id);
    }

    async fn adjust_score(&mut self, id: Uuid, delta: i32) {
        self.apply_score(id, delta);
    }

    async fn kick(&mut self, id: Uuid) {
        self.players.remove(&id);
        let _ = sqlx::query("UPDATE players SET is_active = false WHERE id = $1")
            .bind(id)
            .execute(&self.state.db)
            .await;
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.broadcast(Outgoing::player(
            id,
            ServerMessage::Error {
                message: "kicked by host".into(),
            },
        ));
    }

    fn clear_views(&mut self) {
        self.last_screen_view = None;
        self.last_host_view = None;
        self.last_player_views.clear();
    }

    fn send_snapshot(&self, role: Role, player_id: Option<Uuid>) {
        let current_view = match role {
            Role::Screen => self.last_screen_view.clone(),
            Role::Host => self.last_host_view.clone(),
            Role::Player => player_id.and_then(|id| self.last_player_views.get(&id).cloned()),
        };
        let view = serde_json::json!({
            "status": if self.finished { "finished" } else { "running" },
            "round_index": self.round_index + 1,
            "total_rounds": self.playlist.len(),
            "module": self.playlist.get(self.round_index).map(|s| s.module.clone()),
            "scores": self.players.values().collect::<Vec<_>>(),
            "view": current_view,
        });
        let out = match role {
            Role::Screen => Outgoing::screen(ServerMessage::State { role, view }),
            Role::Host => Outgoing::host(ServerMessage::State { role, view }),
            Role::Player => match player_id {
                Some(id) => Outgoing::player(id, ServerMessage::State { role, view }),
                None => return,
            },
        };
        self.broadcast(out);
    }

    async fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.timer_deadline = None;
        self.engine = None;
        self.clear_views();
        let scores: Vec<PlayerScore> = self.players.values().cloned().collect();
        let _ = sqlx::query(
            "UPDATE sessions SET status = 'finished', finished_at = now(), state = $2 WHERE id = $1",
        )
        .bind(self.session_id)
        .bind(serde_json::json!({ "final_scores": scores }))
        .execute(&self.state.db)
        .await;
        self.broadcast(Outgoing::all(ServerMessage::Round {
            event: "finished".into(),
            module: None,
            index: None,
            total: Some(self.playlist.len()),
        }));
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.state.rooms.write().await.remove(&self.code);
    }

    fn persist_player(&self, id: Uuid) {
        if let Some(p) = self.players.get(&id) {
            let db = self.state.db.clone();
            let score = p.score;
            tokio::spawn(async move {
                let _ = sqlx::query("UPDATE players SET score = $2 WHERE id = $1")
                    .bind(id)
                    .bind(score)
                    .execute(&db)
                    .await;
            });
        }
    }

    fn scores_msg(&self) -> ServerMessage {
        ServerMessage::Scores {
            scores: self.players.values().cloned().collect(),
        }
    }

    fn broadcast(&self, msg: Outgoing) {
        let _ = self.tx.send(msg);
    }

    fn lua_error(&self, e: mlua::Error) {
        tracing::error!(error = %e, "lua round error");
        self.broadcast(Outgoing::host(ServerMessage::Error {
            message: format!("round error: {e}"),
        }));
    }
}
