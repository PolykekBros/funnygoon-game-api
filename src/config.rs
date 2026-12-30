use std::env;

/// Runtime configuration loaded from environment variables (see `.env.example`).
#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    pub games_dir: String,
    pub uploads_dir: String,
    /// Optional directory of compiled Flutter Web files to serve (SPA fallback
    /// to index.html). When unset or missing, only the API is served.
    pub web_dir: Option<String>,
    /// Optional bootstrap host token. If set, a host with this token is ensured on startup.
    pub bootstrap_host_token: Option<String>,
    /// Maximum players per room (join is rejected with 409 when full).
    pub max_players: usize,
    /// Sustained WS messages per second per connection (burst = 2x).
    pub ws_rate_per_sec: u32,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            database_url: env::var("DATABASE_URL").unwrap_or_else(|_| {
                "postgres://funnygoon:funnygoon@localhost:5432/funnygoon".into()
            }),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into()),
            games_dir: env::var("GAMES_DIR").unwrap_or_else(|_| "games".into()),
            uploads_dir: env::var("UPLOADS_DIR").unwrap_or_else(|_| "uploads".into()),
            web_dir: env::var("WEB_DIR").ok().filter(|s| !s.is_empty()),
            bootstrap_host_token: env::var("BOOTSTRAP_HOST_TOKEN")
                .ok()
                .filter(|s| !s.is_empty()),
            max_players: env::var("MAX_PLAYERS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(12),
            ws_rate_per_sec: env::var("WS_RATE_PER_SEC")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10),
        })
    }
}
