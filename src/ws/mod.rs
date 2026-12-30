use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::broadcast;
use uuid::Uuid;

pub mod runtime;

/// A connected client role within a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Screen,
    Host,
    Player,
}

/// Messages sent from a client to the server over WebSocket.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Player action forwarded to the active Lua round: `on_player_action`.
    PlayerAction { payload: serde_json::Value },
    /// Host control forwarded to the active Lua round: `on_host_action`.
    HostAction {
        action: String,
        #[serde(default)]
        payload: serde_json::Value,
    },
    /// Heartbeat / latency probe.
    Ping,
}

/// Who a server message is addressed to. Broadcasts reach everyone; targeted
/// messages are filtered per-connection in the WebSocket loop.
#[derive(Debug, Clone)]
pub enum Audience {
    All,
    Screen,
    Host,
    Player(Uuid),
}

/// A server message plus its audience, fanned out over the room channel.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub audience: Audience,
    pub msg: ServerMessage,
}

impl Outgoing {
    pub fn all(msg: ServerMessage) -> Self {
        Self {
            audience: Audience::All,
            msg,
        }
    }
    pub fn screen(msg: ServerMessage) -> Self {
        Self {
            audience: Audience::Screen,
            msg,
        }
    }
    pub fn host(msg: ServerMessage) -> Self {
        Self {
            audience: Audience::Host,
            msg,
        }
    }
    pub fn player(id: Uuid, msg: ServerMessage) -> Self {
        Self {
            audience: Audience::Player(id),
            msg,
        }
    }

    /// Whether a connection with the given role/player_id should receive this.
    pub fn matches(&self, role: Role, player_id: Option<Uuid>) -> bool {
        match &self.audience {
            Audience::All => true,
            Audience::Screen => role == Role::Screen,
            Audience::Host => role == Role::Host,
            Audience::Player(id) => role == Role::Player && player_id == Some(*id),
        }
    }
}

/// Messages broadcast from the server to clients.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// State snapshot for a role (sent on connect / reconnect).
    State {
        role: Role,
        view: serde_json::Value,
    },
    /// Server-driven UI render command produced by Lua.
    Render {
        target: RenderTarget,
        view: serde_json::Value,
    },
    /// Score update for the leaderboard.
    Scores {
        scores: Vec<PlayerScore>,
    },
    /// Round lifecycle notification.
    Round {
        event: String,
        module: Option<String>,
        /// Human-readable round title from the module's config.json.
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        total: Option<usize>,
    },
    /// Client-side sound effect trigger from Lua (`play_sound("tick")`).
    Sound {
        name: String,
    },
    Error {
        message: String,
    },
    Pong,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderTarget {
    Screen,
    Host,
    Player,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerScore {
    pub player_id: Uuid,
    pub name: String,
    pub emoji: String,
    pub score: i32,
    pub is_active: bool,
}

/// Commands sent to a room's runtime actor over its mpsc channel.
#[derive(Debug)]
pub enum RoomCommand {
    PlayerAction {
        player_id: Uuid,
        payload: serde_json::Value,
    },
    HostAction {
        action: String,
        payload: serde_json::Value,
    },
    /// Host manual score adjustment (lobby or running).
    AdjustScore { player_id: Uuid, delta: i32 },
    /// Host removes a player from the room.
    Kick { player_id: Uuid },
    /// Host steps back: restart the previous round, rolling back the scores
    /// it awarded (snapshot taken when that round first started).
    PrevRound,
    /// Host jumps to a playlist round, rolling scores back to its snapshot.
    JumpRound { index: usize },
    /// A (re)connecting client requests a state snapshot.
    Snapshot { role: Role, player_id: Option<Uuid> },
    /// Host ends the game; runtime persists results and stops.
    Finish,
}

/// In-RAM authoritative state for one live room.
#[derive(Clone)]
pub struct Room {
    pub status: String,
    pub players: HashMap<Uuid, PlayerScore>,
    /// Fan-out channel for server -> client messages.
    pub tx: broadcast::Sender<Outgoing>,
    /// Command channel to the room runtime actor (set when the game starts).
    pub cmd: Option<tokio::sync::mpsc::Sender<RoomCommand>>,
}

impl Room {
    pub fn new() -> Self {
        let (tx, _rx) = broadcast::channel(256);
        Self {
            status: "lobby".into(),
            players: HashMap::new(),
            tx,
            cmd: None,
        }
    }

    pub fn broadcast(&self, msg: Outgoing) {
        // Ignore error when there are no active subscribers yet.
        let _ = self.tx.send(msg);
    }

    pub fn scores_message(&self) -> ServerMessage {
        ServerMessage::Scores {
            scores: self.players.values().cloned().collect(),
        }
    }

    /// Send a command to the runtime actor if the game is running.
    pub async fn send_cmd(&self, cmd: RoomCommand) -> bool {
        match &self.cmd {
            Some(tx) => tx.send(cmd).await.is_ok(),
            None => false,
        }
    }
}
