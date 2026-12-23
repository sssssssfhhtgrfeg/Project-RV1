//! `.prdemo` replay storage and retrieval.
//!
//! A `.prdemo` file is UTF-8 JSON:
//! `{ "format": "prdemo/1", "matchId": "...", "playlist": "...", "durationMs": 90000,
//!    "players": [{"accountId": "...", "platform": "ps5", "team": 1}],
//!    "frames": [{"t": 0, "players": {"acc1": [x,y,z,yaw,hp]}, "events": []}] }`

use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

const MAX_REPLAY_BYTES: usize = 512 * 1024;
const MAX_REPLAY_FRAMES: usize = 20_000;

fn summarize(raw: &str, id: &str) -> Option<Value> {
    let demo: Value = serde_json::from_str(raw).ok()?;
    let frames = demo
        .get("frames")
        .and_then(|f| f.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    Some(json!({
        "id": id,
        "format": demo.get("format").and_then(|v| v.as_str()).unwrap_or("prdemo/1"),
        "matchId": demo.get("matchId").and_then(|v| v.as_str()).unwrap_or(""),
        "playlist": demo.get("playlist").and_then(|v| v.as_str()).unwrap_or(""),
        "durationMs": demo.get("durationMs").and_then(|v| v.as_u64()).unwrap_or(0),
        "players": demo.get("players").cloned().unwrap_or_else(|| json!([])),
        "frameCount": frames,
        "sizeBytes": raw.len(),
        "uploadedAt": demo.get("uploadedAt").cloned().unwrap_or(Value::Null),
    }))
}

/// `POST /api/projectr/replays` — upload a `.prdemo` document.
pub async fn post_replay(State(state): State<Arc<AppState>>, body: Bytes) -> impl IntoResponse {
    if body.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Empty replay body.").into_response();
    }
    if body.len() > MAX_REPLAY_BYTES {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(".prdemo exceeds the {MAX_REPLAY_BYTES} byte limit."),
        )
        .into_response();
    }
    let Ok(mut demo) = serde_json::from_slice::<Value>(&body) else {
        return api_error(StatusCode::BAD_REQUEST, ".prdemo must be valid JSON.").into_response();
    };
    let format = demo.get("format").and_then(|v| v.as_str()).unwrap_or("");
    if !format.starts_with("prdemo/") {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Replay format must start with 'prdemo/'.",
        )
        .into_response();
    }
    let frames = demo
        .get("frames")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if frames.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Replay has no frames.").into_response();
    }
    if frames.len() > MAX_REPLAY_FRAMES {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!("Replay exceeds {MAX_REPLAY_FRAMES} frames."),
        )
        .into_response();
    }
    let id = format!("prdemo-{}", Uuid::new_v4().simple());
    if let Some(obj) = demo.as_object_mut() {
        obj.insert("id".to_string(), json!(id));
        obj.insert("uploadedAt".to_string(), json!(Utc::now().to_rfc3339()));
    }
    let raw = match serde_json::to_string(&demo) {
        Ok(raw) => raw,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };
    if let Err(err) = state.registry.kv_put(KvTable::Replays, &id, &raw) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let summary = summarize(&raw, &id).unwrap_or_else(|| json!({ "id": id }));
    (StatusCode::CREATED, Json(summary)).into_response()
}

/// `GET /api/projectr/replays` — list replay summaries (newest first).
pub async fn list_replays(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let rows = state.registry.kv_list(KvTable::Replays).unwrap_or_default();
    let mut items: Vec<Value> = rows
        .iter()
        .filter_map(|(id, raw)| summarize(raw, id))
        .collect();
    items.sort_by(|a, b| {
        let ka = a.get("uploadedAt").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.get("uploadedAt").and_then(|v| v.as_str()).unwrap_or("");
        kb.cmp(ka)
    });
    Json(json!({ "replays": items, "count": items.len() }))
}

/// `GET /api/projectr/replays/:id` — full `.prdemo` document.
pub async fn get_replay(
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match state.registry.kv_get(KvTable::Replays, &id) {
        Ok(Some(raw)) => match serde_json::from_str::<Value>(&raw) {
            Ok(demo) => (StatusCode::OK, Json(demo)).into_response(),
            Err(err) => {
                api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response()
            }
        },
        Ok(None) => {
            api_error(StatusCode::NOT_FOUND, format!("Replay {id} not found.")).into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `DELETE /api/projectr/replays/:id` — admin only.
pub async fn delete_replay(
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    match state.registry.kv_delete(KvTable::Replays, &id) {
        Ok(removed) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "removed": removed, "id": id })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// Seed a tiny example replay when the store has none (useful for the admin
/// dashboard viewer on a fresh install).
pub fn ensure_example_replay(registry: &crate::registry::RegistryStore) {
    let has_any = registry
        .kv_list(KvTable::Replays)
        .map(|rows| !rows.is_empty())
        .unwrap_or(false);
    if has_any {
        return;
    }
    let demo = json!({
        "format": "prdemo/1",
        "matchId": "pr-match-example",
        "playlist": "Playlist_DefaultSolo",
        "durationMs": 3000,
        "players": [
            { "accountId": "ExamplePlayer", "platform": "ps5", "team": 1 },
            { "accountId": "ExampleRival", "platform": "xbox_series", "team": 2 }
        ],
        "frames": [
            { "t": 0, "players": { "ExamplePlayer": [0.0, 0.0, 100.0, 0.0, 100.0], "ExampleRival": [800.0, 400.0, 100.0, 180.0, 100.0] }, "events": [] },
            { "t": 1000, "players": { "ExamplePlayer": [150.0, 60.0, 100.0, 20.0, 100.0], "ExampleRival": [650.0, 420.0, 100.0, 190.0, 80.0] }, "events": [{"t": 1000, "type": "shot", "text": "ExamplePlayer hit ExampleRival"}] },
            { "t": 2000, "players": { "ExamplePlayer": [300.0, 120.0, 100.0, 25.0, 100.0], "ExampleRival": [500.0, 440.0, 100.0, 200.0, 35.0] }, "events": [] },
            { "t": 3000, "players": { "ExamplePlayer": [420.0, 160.0, 100.0, 30.0, 100.0], "ExampleRival": [430.0, 450.0, 100.0, 210.0, 0.0] }, "events": [{"t": 3000, "type": "elimination", "text": "ExamplePlayer eliminated ExampleRival"}] }
        ]
    });
    let raw = serde_json::to_string(&demo).unwrap_or_default();
    let _ = registry.kv_put(KvTable::Replays, "prdemo-example", &raw);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_extracts_demo_fields() {
        let raw = r#"{"format":"prdemo/1","matchId":"m1","playlist":"Playlist_DefaultSolo","durationMs":3000,"players":[{"accountId":"a"}],"frames":[{"t":0},{"t":100}]}"#;
        let s = summarize(raw, "prdemo-1").unwrap();
        assert_eq!(s["id"], "prdemo-1");
        assert_eq!(s["matchId"], "m1");
        assert_eq!(s["frameCount"], 2);
        assert_eq!(s["sizeBytes"], raw.len());
    }
}
