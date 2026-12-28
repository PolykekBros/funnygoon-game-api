pub mod auth;
pub mod games;
pub mod hosts;
pub mod sessions;
pub mod ws;

use crate::state::AppState;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

/// Build the full application router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(health))
        // Hosts
        .route("/api/hosts", post(hosts::create_host))
        .route("/api/hosts/me", get(hosts::me))
        // Game definitions (content CRUD)
        .route(
            "/api/games",
            get(games::list_games).post(games::create_game),
        )
        .route(
            "/api/games/{id}",
            get(games::get_game)
                .patch(games::update_game)
                .delete(games::delete_game),
        )
        // Sessions / rooms
        .route(
            "/api/sessions",
            get(sessions::list_sessions).post(sessions::create_session),
        )
        .route(
            "/api/sessions/{code}",
            get(sessions::get_session).delete(sessions::delete_session),
        )
        .route("/api/sessions/{code}/join", post(sessions::join_session))
        .route("/api/sessions/{code}/start", post(sessions::start_session))
        .route(
            "/api/sessions/{code}/finish",
            post(sessions::finish_session),
        )
        .route(
            "/api/sessions/{code}/players/{pid}/score",
            post(sessions::adjust_score),
        )
        .route(
            "/api/sessions/{code}/players/{pid}",
            axum::routing::delete(sessions::kick_player),
        )
        // Realtime
        .route("/ws/{code}", get(ws::ws_handler))
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "service": "funnygoon-game-api" }))
}
