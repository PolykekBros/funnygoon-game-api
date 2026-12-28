use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A reusable game definition (content): an ordered playlist of round modules
/// plus metadata. Stored in the `games` table. Round scripts themselves live in
/// `games/<module>/` on disk and are referenced by `module` id.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Game {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub description: String,
    /// Ordered list of round steps, e.g. [{ "module": "funniest_answer", "config": {...} }]
    pub rounds: serde_json::Value,
    pub is_public: bool,
    pub owner_host_id: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// A host account. Identified by a bearer token (hashed at rest).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Host {
    pub id: Uuid,
    pub display_name: String,
    // Mapped from the DB row but never read in code; auth compares hashes in SQL.
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    pub token_hash: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// A live or finished play session (room). Live state is held in RAM; this row
/// is the durable record + final results.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Session {
    pub id: Uuid,
    pub game_id: Option<Uuid>,
    pub host_id: Uuid,
    pub room_code: String,
    pub status: String, // lobby | running | finished | aborted
    pub state: serde_json::Value,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub finished_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// A player within a session. `reconnect_token` lets a phone rejoin after lock.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Player {
    pub id: Uuid,
    pub session_id: Uuid,
    pub name: String,
    pub emoji: String,
    pub score: i32,
    pub is_active: bool,
    #[serde(skip_serializing)]
    pub reconnect_token_hash: String,
    pub joined_at: chrono::DateTime<chrono::Utc>,
}
