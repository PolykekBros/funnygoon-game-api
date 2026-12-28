use crate::api::auth::AuthHost;
use crate::auth::{generate_token, hash_token};
use crate::error::{ApiError, ApiResult};
use crate::models::Host;
use crate::state::AppState;
use axum::Json;
use axum::extract::{ConnectInfo, State};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;

#[derive(Debug, Deserialize)]
pub struct CreateHost {
    pub display_name: String,
}

/// POST /api/hosts — register a host and receive a bearer token (returned once).
pub async fn create_host(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<CreateHost>,
) -> ApiResult<Json<serde_json::Value>> {
    if !state.host_rl.lock().unwrap().check(addr.ip()) {
        crate::metrics::Metrics::inc(&state.metrics.rate_limited);
        return Err(ApiError::RateLimited);
    }
    if body.display_name.trim().is_empty() {
        return Err(ApiError::BadRequest("display_name is required".into()));
    }
    let token = generate_token();
    let host = sqlx::query_as::<_, Host>(
        "INSERT INTO hosts (display_name, token_hash) VALUES ($1, $2) RETURNING *",
    )
    .bind(&body.display_name)
    .bind(hash_token(&token))
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({ "host": host, "token": token })))
}

/// GET /api/hosts/me — current host profile.
pub async fn me(AuthHost(host): AuthHost) -> Json<Host> {
    Json(host)
}
