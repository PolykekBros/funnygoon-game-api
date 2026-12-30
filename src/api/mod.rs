pub mod auth;
pub mod games;
pub mod hosts;
pub mod sessions;
pub mod uploads;
pub mod ws;

use crate::state::AppState;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

/// Build the full application router.
pub fn router(state: AppState) -> Router {
    let mut router = Router::new()
        .route("/healthz", get(health))
        .route("/metrics", get(metrics))
        .route("/api/uploads/images", post(uploads::upload_images))
        .route("/uploads/{name}", get(uploads::get_image))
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
        .with_state(state.clone());

    // Optionally serve the compiled Flutter Web client (SPA fallback to
    // index.html) so the whole game ships as one binary/container.
    if let Some(dir) = &state.config.web_dir
        && std::path::Path::new(dir).is_dir()
    {
        let index = std::path::Path::new(dir).join("index.html");
        let serve = tower_http::services::ServeDir::new(dir)
            .fallback(tower_http::services::ServeFile::new(index));
        router = router.fallback_service(serve);
        tracing::info!(dir = %dir, "serving web client");
    }
    router = router.nest_service(
        "/uploads",
        tower_http::services::ServeDir::new(&state.config.uploads_dir),
    );
    router
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "service": "funnygoon-game-api" }))
}

/// GET /metrics — Prometheus text exposition (counters + live-room gauges).
async fn metrics(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> axum::response::Response {
    let rooms = state.rooms.read().await;
    let players: usize = rooms.values().map(|r| r.players.len()).sum();
    let body = state.metrics.render(rooms.len(), players);
    axum::response::IntoResponse::into_response((
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        body,
    ))
}
