use crate::auth::hash_token;
use crate::error::{ApiError, ApiResult};
use crate::models::Host;
use crate::state::AppState;
use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;

/// Authenticated host, resolved from `Authorization: Bearer <token>`.
pub struct AuthHost(pub Host);

impl FromRequestParts<AppState> for AuthHost {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;

        let hash = hash_token(token);
        let host = sqlx::query_as::<_, Host>("SELECT * FROM hosts WHERE token_hash = $1")
            .bind(&hash)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::Unauthorized)?;

        Ok(AuthHost(host))
    }
}

/// Allows `Option<AuthHost>` in handlers: missing/invalid token yields `None`
/// instead of rejecting the request (used for public game listings).
impl OptionalFromRequestParts<AppState> for AuthHost {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Option<Self>> {
        let has_token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some();
        if !has_token {
            return Ok(None);
        }
        match <AuthHost as FromRequestParts<AppState>>::from_request_parts(parts, state).await {
            Ok(host) => Ok(Some(host)),
            Err(_) => Ok(None),
        }
    }
}
