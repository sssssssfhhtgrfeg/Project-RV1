//! Stateful backend endpoints that replace earlier placeholders.
//!
//! * EULA tracking (`/eulatracking/...`) — acceptance is stored per account.
//! * Data Router (`/datarouter/...`) — posted events are stored (last 200).
//! * Access grants (`/fortnite/api/game/v2/grant_access/:account_id`).
//! * Waiting room queue (`/waitingroom/api/waitingroom`) — set by an admin.
//! * Version packs (`/api/projectr/versions...`).
//!
//! All state lives in the `backend_state` table of the existing redb vault.

use crate::db::VaultStore;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use project_r_shared::version_packs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

pub const EULA_KEY_PREFIX: &str = "eula:";
pub const DATAROUTER_KEY_PREFIX: &str = "datarouter:";
pub const GRANT_KEY_PREFIX: &str = "grant:";
pub const QUEUE_KEY: &str = "queue_state";
pub const DATAROUTER_MAX_EVENTS: usize = 200;
pub const EULA_AGREEMENT_ID: &str = "fn";
pub const EULA_REVISION: u32 = 1;
const DATAROUTER_MAX_BYTES: usize = 64 * 1024;

// ---------------------------------------------------------------------------
// EULA
// ---------------------------------------------------------------------------

pub fn eula_key(account_id: &str) -> String {
    format!("{EULA_KEY_PREFIX}{}", account_id.trim().to_ascii_lowercase())
}

/// Store an EULA acceptance for an account and return the record.
pub fn mark_eula_accepted(
    store: &VaultStore,
    account_id: &str,
    now: DateTime<Utc>,
) -> Result<Value, String> {
    let account = account_id.trim();
    if account.is_empty() {
        return Err("accountId is required".to_string());
    }
    let record = json!({
        "accountId": account,
        "agreementId": EULA_AGREEMENT_ID,
        "revision": EULA_REVISION,
        "accepted": true,
        "acceptedAt": now.to_rfc3339(),
    });
    store.state_put(&eula_key(account), &record)?;
    Ok(record)
}

/// Read the EULA acceptance status for an account (not accepted yet → false).
pub fn eula_status(store: &VaultStore, account_id: &str) -> Result<Value, String> {
    let account = account_id.trim();
    let existing = if account.is_empty() {
        None
    } else {
        store.state_get(&eula_key(account))?
    };
    Ok(match existing {
        Some(record) => record,
        None => json!({
            "accountId": account,
            "agreementId": EULA_AGREEMENT_ID,
            "revision": EULA_REVISION,
            "accepted": false,
            "acceptedAt": Value::Null,
        }),
    })
}

/// Every stored EULA acceptance (for diagnostics).
pub fn eula_acceptances(state: &AppState) -> Vec<Value> {
    state
        .store
        .state_list_prefix(EULA_KEY_PREFIX)
        .map(|rows| rows.into_iter().map(|(_, v)| v).collect())
        .unwrap_or_default()
}

/// `GET /eulatracking/api/shared/agreements/fn`
pub async fn eula_shared() -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "id": EULA_AGREEMENT_ID,
            "agreementId": EULA_AGREEMENT_ID,
            "revision": EULA_REVISION,
            "title": "Fortnite End User License Agreement (offline Project R copy)",
            "locale": "en",
            "accepted": false,
        })),
    )
        .into_response()
}

/// `GET /eulatracking/api/public/agreements/fn/account/:account_id`
pub async fn eula_account_get(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    match eula_status(&state.store, &account_id) {
        Ok(record) => (StatusCode::OK, Json(record)).into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

async fn accept_eula_inner(state: Arc<AppState>, account_id: String) -> Response {
    let account = if account_id.trim().is_empty() {
        "ProjectR_OfflineUser".to_string()
    } else {
        account_id
    };
    match mark_eula_accepted(&state.store, &account, Utc::now()) {
        Ok(record) => {
            // Ensure the account exists so acceptances and vaults stay in sync.
            let _ = state.store.get_or_create_account(account.trim(), "ProjectRUser");
            (StatusCode::OK, Json(record)).into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

/// `POST /eulatracking/api/public/agreements/fn/account/:account_id`
/// (also served at `.../account/:account_id/accept` and
/// `POST/PUT /api/projectr/eula/:account_id`).
pub async fn eula_account_accept(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    accept_eula_inner(state, account_id).await
}

// ---------------------------------------------------------------------------
// Data Router
// ---------------------------------------------------------------------------

pub fn datarouter_key(timestamp_millis: i64) -> String {
    format!(
        "{DATAROUTER_KEY_PREFIX}{timestamp_millis:013}:{}",
        uuid::Uuid::new_v4().simple()
    )
}

/// Store one Data Router event and trim the table to the newest
/// `DATAROUTER_MAX_EVENTS` entries. Returns the stored value.
pub fn record_datarouter_event(
    store: &VaultStore,
    payload: Value,
    now: DateTime<Utc>,
) -> Result<Value, String> {
    let event = json!({
        "receivedAt": now.to_rfc3339(),
        "payload": payload,
    });
    let key = datarouter_key(now.timestamp_millis());
    store.state_put(&key, &event)?;
    let rows = store.state_list_prefix(DATAROUTER_KEY_PREFIX)?;
    if rows.len() > DATAROUTER_MAX_EVENTS {
        // Keys start with a zero-padded millisecond timestamp, so string order
        // is oldest-first.
        let mut keys: Vec<String> = rows.into_iter().map(|(k, _)| k).collect();
        keys.sort();
        let excess = keys.len().saturating_sub(DATAROUTER_MAX_EVENTS);
        for old in keys.into_iter().take(excess) {
            let _ = store.state_delete(&old);
        }
    }
    Ok(event)
}

/// `POST /datarouter/api/v1/public/data` — accepts JSON and returns 204 like
/// the live service. Data is persisted for the admin dashboard/diagnostics.
pub async fn datarouter_post(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    if body.len() > DATAROUTER_MAX_BYTES {
        return api_error(StatusCode::PAYLOAD_TOO_LARGE, "Data Router payload is too large.").into_response();
    }
    let payload = if body.is_empty() {
        json!({ "empty": true })
    } else {
        serde_json::from_slice::<Value>(&body).unwrap_or_else(|_| {
            json!({ "raw": String::from_utf8_lossy(&body).chars().take(4096).collect::<String>() })
        })
    };
    if let Err(err) = record_datarouter_event(&state.store, payload, Utc::now()) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}

/// `GET /api/projectr/datarouter/events` — admin only, newest first.
pub async fn list_datarouter_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let mut rows = state
        .store
        .state_list_prefix(DATAROUTER_KEY_PREFIX)
        .unwrap_or_default();
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let total = rows.len();
    let events: Vec<Value> = rows.into_iter().take(50).map(|(_, v)| v).collect();
    (StatusCode::OK, Json(json!({ "total": total, "events": events }))).into_response()
}

// ---------------------------------------------------------------------------
// Access grants
// ---------------------------------------------------------------------------

pub fn grant_key(account_id: &str) -> String {
    format!("{GRANT_KEY_PREFIX}{}", account_id.trim().to_ascii_lowercase())
}

pub fn record_access_grant(
    store: &VaultStore,
    account_id: &str,
    now: DateTime<Utc>,
) -> Result<Value, String> {
    let account = account_id.trim();
    if account.is_empty() {
        return Err("accountId is required".to_string());
    }
    let record = json!({
        "accountId": account,
        "granted": true,
        "grantedAt": now.to_rfc3339(),
    });
    store.state_put(&grant_key(account), &record)?;
    Ok(record)
}

/// `POST /fortnite/api/game/v2/grant_access/:account_id` — records the grant
/// and returns it. The default offline account is always granted access.
pub async fn grant_access(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    let account = if account_id.trim().is_empty() {
        "ProjectR_OfflineUser".to_string()
    } else {
        account_id
    };
    match record_access_grant(&state.store, &account, Utc::now()) {
        Ok(record) => (StatusCode::OK, Json(record)).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub fn access_grants(state: &AppState) -> Vec<Value> {
    state
        .store
        .state_list_prefix(GRANT_KEY_PREFIX)
        .map(|rows| rows.into_iter().map(|(_, v)| v).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Waiting room queue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    pub enabled: bool,
    #[serde(default)]
    pub position: u32,
    #[serde(default = "default_wait_seconds")]
    pub estimated_wait_seconds: u32,
    #[serde(default)]
    pub message: String,
}

fn default_wait_seconds() -> u32 {
    180
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            enabled: false,
            position: 0,
            estimated_wait_seconds: 0,
            message: String::new(),
        }
    }
}

pub fn load_queue_state(store: &VaultStore) -> Result<QueueState, String> {
    match store.state_get(QUEUE_KEY)? {
        Some(value) => Ok(serde_json::from_value(value).unwrap_or_default()),
        None => Ok(QueueState::default()),
    }
}

pub fn save_queue_state(store: &VaultStore, queue: &QueueState) -> Result<QueueState, String> {
    let normalized = QueueState {
        enabled: queue.enabled,
        position: queue.position,
        estimated_wait_seconds: queue.estimated_wait_seconds,
        message: queue.message.chars().take(160).collect(),
    };
    store.state_put(QUEUE_KEY, &json!(normalized))?;
    Ok(normalized)
}

pub fn queue_state_snapshot(state: &AppState) -> QueueState {
    load_queue_state(&state.store).unwrap_or_default()
}

/// `GET /waitingroom/api/waitingroom` — 204 when the queue is disabled (the
/// default), otherwise the live queue position.
pub async fn waitingroom_get(State(state): State<Arc<AppState>>) -> Response {
    let queue = queue_state_snapshot(&state);
    if !queue.enabled {
        return StatusCode::NO_CONTENT.into_response();
    }
    let mut response = (
        StatusCode::OK,
        Json(json!({
            "queueId": "projectr-offline",
            "position": queue.position,
            "estimatedWaitSec": queue.estimated_wait_seconds,
            "message": if queue.message.is_empty() { "Project R queue" } else { queue.message.as_str() },
        })),
    )
        .into_response();
    let retry_after = queue.estimated_wait_seconds.clamp(5, 3600).to_string();
    if let Ok(value) = HeaderValue::from_str(&retry_after) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// `POST /api/projectr/admin/queue` — admin only. Enable/disable the waiting
/// room and set the queue position shown to clients.
pub async fn admin_set_queue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let queue: QueueState = match serde_json::from_slice(&body) {
        Ok(queue) => queue,
        Err(err) => {
            return api_error(StatusCode::BAD_REQUEST, format!("Invalid queue JSON: {err}")).into_response()
        }
    };
    match save_queue_state(&state.store, &queue) {
        Ok(saved) => (StatusCode::OK, Json(json!({ "ok": true, "queue": saved }))).into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Version packs
// ---------------------------------------------------------------------------

pub fn active_version(state: &AppState) -> String {
    state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone())
}

/// `GET /api/projectr/versions` — version pack catalog and the resolved pack
/// for the active build.
pub async fn list_versions(State(state): State<Arc<AppState>>) -> Response {
    let dir = version_packs::default_version_packs_dir();
    let active = active_version(&state);
    let catalog = version_packs::versions_catalog(dir.as_deref(), &active);
    (StatusCode::OK, Json(catalog)).into_response()
}

/// `GET /api/projectr/versions/:version` — resolved version pack for a build.
pub async fn get_version_pack(
    State(_state): State<Arc<AppState>>,
    Path(version): Path<String>,
) -> Response {
    match version_packs::ensure_version_pack(&version) {
        Ok(resolution) => (StatusCode::OK, Json(json!(resolution))).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

/// `POST /api/projectr/versions/sync` — admin only. Pulls the pack feed now and
/// merges new packs. The body is optional; send `{"url": "http://.../version-packs"}`
/// to use another feed, otherwise `PROJECTR_PACK_SYNC_URL` or the default feed is used.
pub async fn sync_version_packs(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let url = if body.is_empty() {
        version_packs::default_pack_feed_url()
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(v) => v
                .get("url")
                .and_then(|u| u.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(version_packs::default_pack_feed_url),
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "Body must be empty or JSON like {\"url\":\"https://.../version-packs\"}",
                )
                .into_response()
            }
        }
    };
    let target = version_packs::default_version_packs_dir().unwrap_or_else(version_packs::auto_packs_dir);
    let url_for_job = url.clone();
    let target_for_job = target.clone();
    let joined = tokio::task::spawn_blocking(move || {
        version_packs::sync_packs_from_feed_url(&url_for_job, &target_for_job)
    })
    .await;
    let value = match joined {
        Ok(Ok(report)) => json!({
            "at": Utc::now().to_rfc3339(),
            "ok": true,
            "url": url,
            "targetDir": target.display().to_string(),
            "report": report,
        }),
        Ok(Err(err)) => json!({
            "at": Utc::now().to_rfc3339(),
            "ok": false,
            "url": url,
            "targetDir": target.display().to_string(),
            "error": err,
        }),
        Err(join_err) => json!({
            "at": Utc::now().to_rfc3339(),
            "ok": false,
            "url": url,
            "targetDir": target.display().to_string(),
            "error": join_err.to_string(),
        }),
    };
    let _ = state.store.state_put("pack_sync_last", &value);
    if value["ok"] == true {
        (StatusCode::OK, Json(value)).into_response()
    } else {
        (StatusCode::BAD_GATEWAY, Json(value)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProjectRConfig;

    fn temp_store(tag: &str) -> (Arc<VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("projectr_stateful_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = ProjectRConfig::default();
        cfg.storage.database_dir = dir.display().to_string();
        cfg.storage.database_file = dir.join("vault.redb").display().to_string();
        let store = VaultStore::open(&cfg).expect("open temp vault");
        (store, dir)
    }

    #[test]
    fn eula_acceptance_is_persisted_per_account() {
        let (store, dir) = temp_store("eula");
        let now = Utc::now();
        let before = eula_status(&store, "Player_One").unwrap();
        assert_eq!(before["accepted"], false);
        assert_eq!(before["agreementId"], "fn");

        let accepted = mark_eula_accepted(&store, "Player_One", now).unwrap();
        assert_eq!(accepted["accepted"], true);
        assert!(accepted["acceptedAt"].as_str().unwrap().len() > 10);
        let after = eula_status(&store, "player_one").unwrap();
        assert_eq!(after["accepted"], true);
        // Other accounts stay unaccepted.
        assert_eq!(eula_status(&store, "Player_Two").unwrap()["accepted"], false);
        assert!(mark_eula_accepted(&store, "  ", now).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn datarouter_events_are_stored_and_trimmed() {
        let (store, dir) = temp_store("datarouter");
        let base = Utc::now();
        // Insert one more than the cap with increasing timestamps.
        for i in 0..(DATAROUTER_MAX_EVENTS as i64 + 5) {
            let payload = json!({ "app": "test", "n": i });
            let ts = base + chrono::Duration::milliseconds(i);
            record_datarouter_event(&store, payload, ts).unwrap();
        }
        let rows = store.state_list_prefix(DATAROUTER_KEY_PREFIX).unwrap();
        assert_eq!(rows.len(), DATAROUTER_MAX_EVENTS);
        let mut keys: Vec<String> = rows.into_iter().map(|(k, _)| k).collect();
        keys.sort();
        // Oldest five entries were trimmed: first stored value is n = 5.
        let first = store.state_get(&keys[0]).unwrap().unwrap();
        assert_eq!(first["payload"]["n"], 5);
        let last = store.state_get(&keys[keys.len() - 1]).unwrap().unwrap();
        assert_eq!(last["payload"]["n"], DATAROUTER_MAX_EVENTS as i64 + 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn queue_state_round_trips_and_clamps_message() {
        let (store, dir) = temp_store("queue");
        assert!(!load_queue_state(&store).unwrap().enabled);
        let saved = save_queue_state(
            &store,
            &QueueState {
                enabled: true,
                position: 12,
                estimated_wait_seconds: 90,
                message: "x".repeat(400),
            },
        )
        .unwrap();
        assert!(saved.enabled);
        assert_eq!(saved.position, 12);
        assert_eq!(saved.message.chars().count(), 160);
        let loaded = load_queue_state(&store).unwrap();
        assert_eq!(loaded, saved);
        let cleared = save_queue_state(
            &store,
            &QueueState {
                enabled: false,
                ..QueueState::default()
            },
        )
        .unwrap();
        assert!(!cleared.enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn access_grants_are_recorded() {
        let (store, dir) = temp_store("grant");
        let record = record_access_grant(&store, "ProjectR_OfflineUser", Utc::now()).unwrap();
        assert_eq!(record["granted"], true);
        let stored = store.state_get(&grant_key("projectr_offlineuser")).unwrap().unwrap();
        assert_eq!(stored["accountId"], "ProjectR_OfflineUser");
        assert!(record_access_grant(&store, " ", Utc::now()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
