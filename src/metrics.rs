//! Minimal Prometheus-style metrics (text exposition format, no deps).
//!
//! Counters are monotonic; gauges are set/inc/dec by the code that owns the
//! resource. `/metrics` renders a snapshot; live-room gauges are read from
//! `AppState.rooms` at scrape time.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct Metrics {
    pub sessions_created: AtomicU64,
    pub players_joined: AtomicU64,
    pub rounds_started: AtomicU64,
    pub rounds_completed: AtomicU64,
    pub ws_connections: AtomicI64,
    pub ws_messages_in: AtomicU64,
    pub rate_limited: AtomicU64,
}

impl Metrics {
    pub fn inc(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// Render the Prometheus text exposition for the fixed counters/gauges.
    /// `rooms` and `players` are sampled from live state by the caller.
    pub fn render(&self, rooms: usize, players: usize) -> String {
        let g = |c: &AtomicU64| c.load(Ordering::Relaxed);
        format!(
            "# TYPE funnygoon_rooms gauge\n\
             funnygoon_rooms {rooms}\n\
             # TYPE funnygoon_players gauge\n\
             funnygoon_players {players}\n\
             # TYPE funnygoon_ws_connections gauge\n\
             funnygoon_ws_connections {}\n\
             # TYPE funnygoon_sessions_created_total counter\n\
             funnygoon_sessions_created_total {}\n\
             # TYPE funnygoon_players_joined_total counter\n\
             funnygoon_players_joined_total {}\n\
             # TYPE funnygoon_rounds_started_total counter\n\
             funnygoon_rounds_started_total {}\n\
             # TYPE funnygoon_rounds_completed_total counter\n\
             funnygoon_rounds_completed_total {}\n\
             # TYPE funnygoon_ws_messages_in_total counter\n\
             funnygoon_ws_messages_in_total {}\n\
             # TYPE funnygoon_rate_limited_total counter\n\
             funnygoon_rate_limited_total {}\n",
            self.ws_connections.load(Ordering::Relaxed),
            g(&self.sessions_created),
            g(&self.players_joined),
            g(&self.rounds_started),
            g(&self.rounds_completed),
            g(&self.ws_messages_in),
            g(&self.rate_limited),
        )
    }
}
