mod api;
mod auth;
mod config;
mod error;
mod lua;
mod metrics;
mod models;
mod ratelimit;
mod state;
mod ws;

use crate::auth::hash_token;
use crate::config::Config;
use crate::state::AppState;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "funnygoon_game_api=debug,tower_http=info".into()),
        )
        .init();

    let config = Config::from_env()?;
    let bind_addr = config.bind_addr.clone();
    let state = AppState::new(config).await?;

    // Optionally ensure a bootstrap host exists (handy for local development).
    if let Some(token) = &state.config.bootstrap_host_token {
        sqlx::query(
            "INSERT INTO hosts (display_name, token_hash) VALUES ('bootstrap', $1) ON CONFLICT (token_hash) DO NOTHING",
        )
        .bind(hash_token(token))
        .execute(&state.db)
        .await?;
        tracing::info!("bootstrap host ensured");
    }

    let app = api::router(state)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("funnygoon-game-api listening on {bind_addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}
