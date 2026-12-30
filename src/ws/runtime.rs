use crate::lua::{LuaCommand, RoundEngine};
use crate::state::AppState;
use crate::ws::{Outgoing, PlayerScore, RenderTarget, Role, RoomCommand, ServerMessage};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::{broadcast, mpsc};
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
/// receives commands over mpsc and broadcasts SDUI messages over the room
/// channel. All pacing is host-driven — the runtime has no timers.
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
    finished: bool,
    /// Roster snapshot taken when each round first started; stepping back
    /// restores it so a replayed round doesn't double-award points.
    round_start_scores: Vec<HashMap<Uuid, PlayerScore>>,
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
            finished: false,
            round_start_scores: Vec::new(),
            last_screen_view: None,
            last_host_view: None,
            last_player_views: HashMap::new(),
        }
    }

    pub async fn run(mut self) {
        self.start_round();
        while !self.finished {
            match self.rx.recv().await {
                Some(c) => self.handle(c).await,
                None => break,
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
            RoomCommand::PrevRound => {
                self.prev_round();
            }
            RoomCommand::JumpRound { index } => {
                self.jump_round(index);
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
                title: None,
                index: None,
                total: Some(self.playlist.len()),
            }));
            self.broadcast(Outgoing::all(self.scores_msg()));
            return;
        };

        // Snapshot the roster the first time this round starts so stepping
        // back can roll the scores it awards back to this point.
        if self.round_start_scores.len() <= self.round_index {
            self.round_start_scores.push(self.players.clone());
        }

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
                    title: Some(self.module_title(&step.module)),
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

    /// Human-readable round title from `games/<module>/config.json`,
    /// falling back to the module id.
    fn module_title(&self, module: &str) -> String {
        let path = self.games_dir.join(module).join("config.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.get("title").and_then(|t| t.as_str()).map(String::from))
            .unwrap_or_else(|| module.to_string())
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
        self.engine = None;
        self.clear_views();
        self.round_index += 1;
        // Leaderboard between rounds.
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.start_round();
    }

    /// Step back to the previous round (or restart the current one when the
    /// playlist is exhausted). Scores roll back to the snapshot taken when
    /// the target round first started; players who joined later are kept.
    fn prev_round(&mut self) {
        if self.playlist.is_empty() {
            return;
        }
        let target = self
            .round_index
            .saturating_sub(1)
            .min(self.playlist.len() - 1);
        let Some(snapshot) = self.round_start_scores.get(target) else {
            return;
        };
        for (id, saved) in snapshot {
            if let Some(p) = self.players.get_mut(id) {
                p.score = saved.score;
            }
        }
        self.round_start_scores.truncate(target);
        self.engine = None;
        self.clear_views();
        self.round_index = target;
        for id in self.players.keys().copied().collect::<Vec<_>>() {
            self.persist_player(id);
        }
        self.broadcast(Outgoing::all(self.scores_msg()));
        self.start_round();
    }

    fn jump_round(&mut self, target: usize) {
        if target >= self.playlist.len() {
            return;
        }
        let Some(snapshot) = self.round_start_scores.get(target) else {
            return;
        };
        for (id, saved) in snapshot {
            if let Some(player) = self.players.get_mut(id) {
                player.score = saved.score;
            }
        }
        self.round_start_scores.truncate(target);
        self.engine = None;
        self.clear_views();
        self.round_index = target;
        for id in self.players.keys().copied().collect::<Vec<_>>() {
            self.persist_player(id);
        }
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
        if let (Some(engine), Some(player)) = (&self.engine, self.players.get(&id))
            && let Err(e) = engine.on_score_changed(&id.to_string(), player.score)
        {
            self.lua_error(e);
        }
        self.drain();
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
            "title": self.playlist.get(self.round_index).map(|s| self.module_title(&s.module)),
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
            title: None,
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
