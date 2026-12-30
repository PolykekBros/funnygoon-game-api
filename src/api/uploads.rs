use crate::api::auth::AuthHost;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use std::path::Path as FsPath;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGES: usize = 50;

#[derive(Serialize)]
pub struct UploadedImage {
    name: String,
    url: String,
}

pub async fn upload_images(
    State(state): State<AppState>,
    AuthHost(_host): AuthHost,
    mut multipart: Multipart,
) -> ApiResult<Json<Vec<UploadedImage>>> {
    let mut images = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::BadRequest("Некорректный файл".into()))?
    {
        if images.len() == MAX_IMAGES {
            return Err(ApiError::BadRequest(
                "Можно загрузить не более 50 картинок за раз".into(),
            ));
        }
        let mime = field.content_type().unwrap_or_default().to_owned();
        let filename_ext = field
            .file_name()
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, ext)| ext.to_ascii_lowercase());
        let ext = match mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            _ => match filename_ext.as_deref() {
                Some("png") => "png",
                Some("jpg") | Some("jpeg") => "jpg",
                Some("webp") => "webp",
                Some("gif") => "gif",
                _ => {
                    return Err(ApiError::BadRequest(
                        "Поддерживаются PNG, JPEG, WebP и GIF".into(),
                    ));
                }
            },
        };
        let data = field
            .bytes()
            .await
            .map_err(|_| ApiError::BadRequest("Не удалось прочитать картинку".into()))?;
        if data.is_empty() || data.len() > MAX_IMAGE_BYTES {
            return Err(ApiError::BadRequest(
                "Размер картинки должен быть от 1 байта до 8 МБ".into(),
            ));
        }
        let valid = match ext {
            "png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpg" => data.starts_with(&[0xff, 0xd8, 0xff]),
            "webp" => data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP",
            "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
            _ => false,
        };
        if !valid {
            return Err(ApiError::BadRequest(
                "Содержимое файла не соответствует формату картинки".into(),
            ));
        }
        let name = format!("{}.{}", Uuid::new_v4(), ext);
        let path = FsPath::new(&state.config.uploads_dir).join(&name);
        tokio::fs::create_dir_all(&state.config.uploads_dir).await?;
        let mut file = tokio::fs::File::create(path).await?;
        file.write_all(&data).await?;
        images.push(UploadedImage {
            url: format!("/uploads/{name}"),
            name,
        });
    }
    if images.is_empty() {
        return Err(ApiError::BadRequest(
            "Выберите хотя бы одну картинку".into(),
        ));
    }
    Ok(Json(images))
}

pub async fn get_image(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    let (id, ext) = name.rsplit_once('.').ok_or(ApiError::NotFound)?;
    if Uuid::parse_str(id).is_err() {
        return Err(ApiError::NotFound);
    }
    let mime = match ext {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return Err(ApiError::NotFound),
    };
    let data = tokio::fs::read(FsPath::new(&state.config.uploads_dir).join(&name))
        .await
        .map_err(|_| ApiError::NotFound)?;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(data))
        .expect("valid image response"))
}
