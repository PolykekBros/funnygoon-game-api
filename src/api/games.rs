use crate::api::auth::AuthHost;
use crate::error::{ApiError, ApiResult};
use crate::models::Game;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateGame {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_rounds")]
    pub rounds: serde_json::Value,
    #[serde(default)]
    pub is_public: bool,
}

fn default_rounds() -> serde_json::Value {
    serde_json::json!([])
}

#[derive(Debug, Deserialize)]
pub struct UpdateGame {
    pub title: Option<String>,
    pub description: Option<String>,
    pub rounds: Option<serde_json::Value>,
    pub is_public: Option<bool>,
}

/// GET /api/games — list public games plus the caller's own (if authenticated).
pub async fn list_games(
    State(state): State<AppState>,
    auth: Option<AuthHost>,
) -> ApiResult<Json<Vec<Game>>> {
    let games = match auth {
        Some(AuthHost(host)) => sqlx::query_as::<_, Game>(
            "SELECT * FROM games WHERE is_public = true OR owner_host_id = $1 ORDER BY created_at DESC",
        )
        .bind(host.id)
        .fetch_all(&state.db)
        .await?,
        None => sqlx::query_as::<_, Game>("SELECT * FROM games WHERE is_public = true ORDER BY created_at DESC")
            .fetch_all(&state.db)
            .await?,
    };
    Ok(Json(games))
}

/// GET /api/games/:id
pub async fn get_game(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    auth: Option<AuthHost>,
) -> ApiResult<Json<Game>> {
    let game = sqlx::query_as::<_, Game>("SELECT * FROM games WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;

    if !game.is_public && game.owner_host_id != auth.map(|a| a.0.id) {
        return Err(ApiError::NotFound);
    }
    Ok(Json(game))
}

/// POST /api/games — create a game definition (host only).
pub async fn create_game(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Json(body): Json<CreateGame>,
) -> ApiResult<Json<Game>> {
    if body.slug.trim().is_empty() || body.title.trim().is_empty() {
        return Err(ApiError::BadRequest("slug and title are required".into()));
    }
    let game = sqlx::query_as::<_, Game>(
        r#"INSERT INTO games (slug, title, description, rounds, is_public, owner_host_id)
           VALUES ($1, $2, $3, $4, $5, $6) RETURNING *"#,
    )
    .bind(&body.slug)
    .bind(&body.title)
    .bind(&body.description)
    .bind(&body.rounds)
    .bind(body.is_public)
    .bind(host.id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("slug already exists".into())
        }
        other => ApiError::Database(other),
    })?;
    Ok(Json(game))
}

/// PATCH /api/games/:id — edit a game definition (owner only).
pub async fn update_game(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateGame>,
) -> ApiResult<Json<Game>> {
    let existing = sqlx::query_as::<_, Game>("SELECT * FROM games WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if existing.owner_host_id != Some(host.id) {
        return Err(ApiError::Forbidden);
    }

    let game = sqlx::query_as::<_, Game>(
        r#"UPDATE games SET
             title = COALESCE($2, title),
             description = COALESCE($3, description),
             rounds = COALESCE($4, rounds),
             is_public = COALESCE($5, is_public),
             updated_at = now()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(id)
    .bind(body.title)
    .bind(body.description)
    .bind(body.rounds)
    .bind(body.is_public)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(game))
}

/// DELETE /api/games/:id — delete a game definition (owner only).
pub async fn delete_game(
    State(state): State<AppState>,
    AuthHost(host): AuthHost,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::http::StatusCode> {
    let existing = sqlx::query_as::<_, Game>("SELECT * FROM games WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if existing.owner_host_id != Some(host.id) {
        return Err(ApiError::Forbidden);
    }
    sqlx::query("DELETE FROM games WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
