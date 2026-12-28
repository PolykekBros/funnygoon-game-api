use crate::config::Config;
use crate::ratelimit::RateLimiter;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;

/// Shared application state injected into every handler.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    /// Live rooms keyed by room code. Authoritative runtime state lives here;
    /// the database holds the durable record and final results.
    pub rooms: Arc<RwLock<HashMap<String, crate::ws::Room>>>,
    /// Per-IP limiter for host registration (burst 60, 1/s sustained).
    pub host_rl: Arc<Mutex<RateLimiter<IpAddr>>>,
    /// Per-IP limiter for room joins (burst 60, 2/s sustained).
    pub join_rl: Arc<Mutex<RateLimiter<IpAddr>>>,
    /// Prometheus-style counters/gauges exposed at /metrics.
    pub metrics: Arc<crate::metrics::Metrics>,
}

impl AppState {
    pub async fn new(config: Config) -> anyhow::Result<Self> {
        let db = PgPoolOptions::new()
            .max_connections(10)
            .connect(&config.database_url)
            .await?;

        sqlx::migrate!("./migrations").run(&db).await?;

        Ok(Self {
            db,
            config: Arc::new(config),
            rooms: Arc::new(RwLock::new(HashMap::new())),
            host_rl: Arc::new(Mutex::new(RateLimiter::new(60, 1.0))),
            join_rl: Arc::new(Mutex::new(RateLimiter::new(60, 2.0))),
            metrics: Arc::new(crate::metrics::Metrics::default()),
        })
    }
}
