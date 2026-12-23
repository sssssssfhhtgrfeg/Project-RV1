//! Embedded web admin & moderation dashboard (`/admin`) and its JSON API.

use crate::registry::KvTable;
use crate::{api_error, events, shop, AppState};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use project_r_shared::McpItem;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub const ADMIN_HTML: &str = include_str!("admin_ui.html");

fn is_authed(state: &AppState, headers: &HeaderMap, query: &HashMap<String, String>) -> bool {
    state
        .shield
        .is_admin(headers, query.get("token").map(String::as_str))
}

/// `GET /admin` — single-file dashboard shell. Data calls need the bearer token.
pub async fn admin_page() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        ADMIN_HTML,
    )
        .into_response()
}

/// `GET /admin/api/overview` — aggregated live state for the dashboard.
pub async fn admin_overview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if !is_authed(&state, &headers, &query) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let players = state.shield.players_snapshot();
    let suspicion = state.shield.engine.suspicion_snapshot();
    let bans = state.shield.bans();
    let presence: Vec<Value> = state
        .social
        .presence
        .iter()
        .map(|p| json!(p.value()))
        .collect();
    let matches: Vec<Value> = state
        .registry
        .kv_list(KvTable::Matches)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<Value>(&raw).ok())
        .map(|m| {
            json!({
                "key": m.get("key").cloned().unwrap_or(Value::Null),
                "matchId": m.get("matchId").cloned().unwrap_or(Value::Null),
                "playlistId": m.get("playlistId").cloned().unwrap_or(Value::Null),
                "players": m.get("players").cloned().unwrap_or_else(|| json!([])),
                "started": m.get("started").cloned().unwrap_or(Value::Null),
                "ended": m.get("ended").cloned().unwrap_or(Value::Null),
                "activeEvent": m.get("activeEvent").cloned().unwrap_or(Value::Null),
                "udpPort": m.get("udpPort").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let replay_count = state.registry.kv_list(KvTable::Replays).map(|r| r.len()).unwrap_or(0);
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "shield": {
            "players": players,
            "suspicion": suspicion,
            "bans": bans,
            "kickThreshold": state.shield.engine.config().scoring.kick_threshold,
            "banThreshold": state.shield.engine.config().scoring.ban_threshold,
            "totalBlocked": state.shield.bans().len(),
        },
        "presence": presence,
        "matches": matches,
        "servers": state.orchestrator.status(),
        "shop": shop::status(&state),
        "events": events::snapshot(&state),
        "replays": { "count": replay_count },
        "crashes": state.shield.crashes().len(),
        "bridge": {
            "enabled": state.config.bridge.enabled || state.bridge_active.load(std::sync::atomic::Ordering::Relaxed),
            "lanIp": state.config.bridge.lan_ip,
            "httpPort": state.config.bridge.http_port,
            "httpsPort": state.config.bridge.https_port,
        },
        "time": chrono::Utc::now().to_rfc3339(),
    }))
    .into_response()
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRequest {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub vbucks: i64,
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub quantity: u32,
    #[serde(default)]
    pub set_vbucks: Option<i64>,
}

/// `POST /admin/api/grant` — grant V-Bucks and/or one cosmetic to an account.
pub async fn admin_grant(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let req: GrantRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, format!("Invalid grant JSON: {err}")).into_response(),
    };
    let account_id = if req.account_id.trim().is_empty() {
        "ProjectR_OfflineUser".to_string()
    } else {
        req.account_id.trim().to_string()
    };
    let item_id = req.item_id.trim().to_string();
    let quantity = req.quantity.max(1);
    let mut applied_item = String::new();
    let mut new_balance = 0i64;
    let result = state.store.mutate_account(&account_id, |vault| {
        if let Some(target) = req.set_vbucks {
            vault.vbucks = target.max(0);
        } else if req.vbucks != 0 {
            vault.vbucks = (vault.vbucks + req.vbucks).max(0);
        }
        if !item_id.is_empty() {
            if !item_id.contains(':') {
                return Err("itemId must be a full template id such as AthenaCharacter:CID_...".to_string());
            }
            let athena = vault
                .profiles
                .get_mut("athena")
                .ok_or_else(|| "athena profile missing".to_string())?;
            athena.items.insert(
                item_id.clone(),
                McpItem {
                    template_id: item_id.clone(),
                    attributes: json!({ "item_seen": true, "granted_by": "ProjectR-Admin-Dashboard" }),
                    quantity: i64::from(quantity),
                },
            );
            athena.rvn += 1;
            athena.command_revision += 1;
            applied_item = item_id.clone();
        }
        new_balance = vault.vbucks;
        Ok(())
    });
    match result {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accountId": vault.account_id,
                "vbucks": vault.vbucks,
                "grantedItem": if applied_item.is_empty() { Value::Null } else { json!(applied_item) },
                "quantity": if applied_item.is_empty() { 0 } else { quantity },
                "deltaVbucks": new_balance,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}
