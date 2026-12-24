pub mod sprites;

use crate::cosmetic_locks::CosmeticLockTable;
use axum::extract::Path;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use std::path::PathBuf;

/// Tiny valid transparent PNG used when a local shop icon asset is absent.
const FALLBACK_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
    0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
    0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
    0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

pub async fn http_cosmetic_locks() -> Json<CosmeticLockTable> {
    Json(CosmeticLockTable::load_from_catalog(
        std::path::Path::new("assets/cosmetics/catalog.json"),
    ))
}

/// `GET /api/cdn/shop-icons/:id.png` — local CDN for shop tile icons with a
/// guaranteed valid PNG fallback so clients never display blank tiles.
pub async fn http_shop_icon(Path(id): Path<String>) -> Response {
    let clean = id
        .trim()
        .trim_end_matches(".png")
        .replace(['/', '\\', ':'], "_");
    let mut candidates: Vec<PathBuf> = Vec::new();
    candidates.push(PathBuf::from("data/assets/icons").join(format!("{clean}.png")));
    if let Some((_, short)) = clean.split_once('_').or_else(|| clean.split_once(':')) {
        candidates.push(PathBuf::from("data/assets/icons").join(format!("{short}.png")));
    }
    candidates.push(PathBuf::from("data/assets/icons").join("fallback.png"));
    let bytes = candidates
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .unwrap_or_else(|| FALLBACK_PNG.to_vec());
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    (StatusCode::OK, headers, bytes).into_response()
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/cosmetics/locks", get(http_cosmetic_locks))
        .route("/api/cdn/shop-icons/:id", get(http_shop_icon))
}
