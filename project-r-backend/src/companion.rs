//! LAN companion: short-code pairing, per-device tokens and the phone /
//! Chromebook web app served at `/companion`.
//!
//! Flow:
//! 1. An admin opens the dashboard and calls `POST /admin/api/companion/pair/start`.
//!    The backend shows a 6-character code and a QR code for
//!    `http://<lan-ip>:3551/companion?pair=CODE`.
//! 2. The phone opens that URL (or types the code) and calls
//!    `POST /companion/api/pair/claim`.
//! 3. The backend returns a device token (shown once). The phone stores it and
//!    uses `Authorization: Bearer <token>` for `/companion/api/state`.
//!
//! Codes live 5 minutes and can be used once. Device tokens live 30 days and
//! are stored in redb as SHA-256 hashes, so the raw token is never written.

use crate::db::VaultStore;
use crate::registry::KvTable;
use crate::{api_error, effective_advertised_host, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use project_r_shared::version_packs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub const COMPANION_HTML: &str = include_str!("companion_ui.html");
pub const COMPANION_SW: &str = include_str!("companion_sw.js");
pub const COMPANION_MANIFEST: &str = include_str!("companion_manifest.json");
pub const COMPANION_ICON: &str = include_str!("companion_icon.svg");

pub const PAIR_CODE_TTL_SECONDS: i64 = 300;
pub const DEVICE_TTL_DAYS: i64 = 30;
const MAX_ACTIVE_CODES: usize = 8;
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const DEVICE_PREFIX: &str = "companion:device:";
const DEVICE_TOKEN_PREFIX: &str = "prc_";
const MAX_DEVICE_NAME_CHARS: usize = 48;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompanionDevice {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub expires_at: String,
    #[serde(default)]
    pub last_seen_at: Option<String>,
}

#[derive(Debug, Clone)]
struct PendingPair {
    code: String,
    created_at: i64,
    expires_at: i64,
}

/// In-memory store for short-lived pairing codes.
pub struct CompanionRuntime {
    pending: Mutex<Vec<PendingPair>>,
}

impl CompanionRuntime {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(Vec::new()),
        })
    }

    /// Create a new one-time pairing code. Codes use an unambiguous alphabet
    /// (no 0/O, 1/I) and live `PAIR_CODE_TTL_SECONDS`.
    pub fn issue_code(&self, now_unix: i64) -> (String, i64) {
        let bytes = Uuid::new_v4();
        let code: String = bytes
            .as_bytes()
            .iter()
            .take(6)
            .map(|b| CODE_ALPHABET[(*b as usize) % CODE_ALPHABET.len()] as char)
            .collect();
        let expires_at = now_unix + PAIR_CODE_TTL_SECONDS;
        let mut guard = self.pending.lock().unwrap();
        guard.retain(|p| p.expires_at > now_unix);
        while guard.len() >= MAX_ACTIVE_CODES {
            let oldest = guard
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.created_at)
                .map(|(i, _)| i)
                .unwrap_or(0);
            guard.remove(oldest);
        }
        guard.push(PendingPair {
            code: code.clone(),
            created_at: now_unix,
            expires_at,
        });
        (code, expires_at)
    }

    /// Consume a pairing code. A code can be used one time and expires after 5 minutes.
    pub fn claim_code(&self, raw_code: &str, now_unix: i64) -> Result<(), String> {
        let wanted: String = raw_code
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if wanted.len() != 6 {
            return Err("pairing code must contain 6 letters or digits".to_string());
        }
        let mut guard = self.pending.lock().unwrap();
        guard.retain(|p| p.expires_at > now_unix);
        let Some(index) = guard.iter().position(|p| p.code == wanted) else {
            return Err("pairing code is invalid or expired".to_string());
        };
        guard.remove(index);
        Ok(())
    }

    #[cfg(test)]
    fn active_code_count(&self) -> usize {
        self.pending.lock().unwrap().len()
    }
}

/// Pair a device token with a new device record and return the stored device.
pub fn register_device(
    store: &VaultStore,
    name: &str,
    token: &str,
    now: DateTime<Utc>,
) -> Result<CompanionDevice, String> {
    if !token.starts_with(DEVICE_TOKEN_PREFIX) || token.len() < 20 {
        return Err("device token has an invalid format".to_string());
    }
    let clean_name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    let name = if clean_name.is_empty() {
        "Companion".to_string()
    } else {
        clean_name
    };
    let device = CompanionDevice {
        id: Uuid::new_v4().simple().to_string()[..12].to_string(),
        name,
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::days(DEVICE_TTL_DAYS)).to_rfc3339(),
        last_seen_at: None,
    };
    let key = format!("{DEVICE_PREFIX}{}", hash_device_token(token));
    store.state_put(
        &key,
        &serde_json::to_value(&device).map_err(|e| e.to_string())?,
    )?;
    Ok(device)
}

/// Find a device by raw token. Expired devices are removed and rejected.
pub fn device_by_token(
    store: &VaultStore,
    token: &str,
    now: DateTime<Utc>,
) -> Result<Option<(String, CompanionDevice)>, String> {
    let token = token.trim();
    if !token.starts_with(DEVICE_TOKEN_PREFIX) {
        return Ok(None);
    }
    let key = format!("{DEVICE_PREFIX}{}", hash_device_token(token));
    let Some(value) = store.state_get(&key)? else {
        return Ok(None);
    };
    let Ok(device) = serde_json::from_value::<CompanionDevice>(value) else {
        let _ = store.state_delete(&key);
        return Ok(None);
    };
    let expired = DateTime::parse_from_rfc3339(&device.expires_at)
        .map(|expires| expires.with_timezone(&Utc) <= now)
        .unwrap_or(true);
    if expired {
        let _ = store.state_delete(&key);
        return Ok(None);
    }
    Ok(Some((key, device)))
}

/// Mark a device as seen now (caller throttles writes).
pub fn touch_device(
    store: &VaultStore,
    key: &str,
    device: &mut CompanionDevice,
    now: DateTime<Utc>,
) {
    device.last_seen_at = Some(now.to_rfc3339());
    if let Ok(value) = serde_json::to_value(&*device) {
        let _ = store.state_put(key, &value);
    }
}

pub fn list_registered_devices(store: &VaultStore) -> Result<Vec<CompanionDevice>, String> {
    let mut devices: Vec<CompanionDevice> = store
        .state_list_prefix(DEVICE_PREFIX)?
        .into_iter()
        .filter_map(|(_, value)| serde_json::from_value::<CompanionDevice>(value).ok())
        .collect();
    devices.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(devices)
}

/// Revoke a device by its public id. Returns true when a device was removed.
pub fn revoke_device_by_id(store: &VaultStore, id: &str) -> Result<bool, String> {
    let wanted = id.trim();
    if wanted.is_empty() {
        return Ok(false);
    }
    let mut removed = false;
    for (key, value) in store.state_list_prefix(DEVICE_PREFIX)? {
        if let Ok(device) = serde_json::from_value::<CompanionDevice>(value) {
            if device.id == wanted {
                removed |= store.state_delete(&key)?;
            }
        }
    }
    Ok(removed)
}

/// Hex-encoded SHA-256 of a device token. Only this hash is stored.
pub fn hash_device_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn qr_svg(data: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(data, qrcode::EcLevel::M).ok()?;
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    // Drop the XML prolog: the SVG is inserted inline in the HTML app and
    // returned in JSON, where a bare <svg> element is easier to handle.
    let start = svg.find("<svg").unwrap_or(0);
    Some(svg[start..].to_string())
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let trimmed = auth.trim();
    let token = trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))?
        .trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

fn active_build_version(state: &AppState) -> String {
    state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone())
}

fn companion_base_url(state: &AppState) -> (String, bool) {
    let host = effective_advertised_host(state);
    let port = state.config.network.http_eos_port;
    let lan_ready = host != "127.0.0.1" && host != "localhost";
    (format!("http://{host}:{port}"), lan_ready)
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `POST /admin/api/companion/pair/start` — admin only. Creates a one-time
/// pairing code and returns the phone URL, a QR code (SVG) and the expiry.
pub async fn pair_start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let device_name = if body.is_empty() {
        String::new()
    } else {
        serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("deviceName")
                    .and_then(|n| n.as_str())
                    .map(String::from)
            })
            .unwrap_or_default()
    };
    let now = Utc::now();
    let (code, expires_at) = state.companion.issue_code(now.timestamp());
    let (base_url, lan_ready) = companion_base_url(&state);
    let pair_url = format!("{base_url}/companion?pair={code}");
    let qr = qr_svg(&pair_url);
    let note = if lan_ready {
        format!("Open {base_url}/companion on the phone or Chromebook and enter the code. Both devices must be on the same Wi-Fi/LAN.")
    } else {
        "LAN bridge is off, so the phone cannot reach this PC yet. Enable the LAN bridge (platform.lan_bridge_enabled = true and a private lan_host_ip) before pairing.".to_string()
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "code": code,
            "expiresInSeconds": PAIR_CODE_TTL_SECONDS,
            "expiresAt": DateTime::<Utc>::from_timestamp(expires_at, 0).map(|t| t.to_rfc3339()).unwrap_or_default(),
            "pairUrl": pair_url,
            "baseUrl": format!("{base_url}/companion"),
            "qrSvg": qr,
            "lanReady": lan_ready,
            "suggestedDeviceName": device_name,
            "note": note,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairClaimRequest {
    code: String,
    #[serde(default)]
    device_name: String,
}

/// `POST /companion/api/pair/claim` — the phone exchanges a pairing code for a
/// device token. The raw token is returned once and never stored.
pub async fn pair_claim(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let req: PairClaimRequest = match serde_json::from_slice(&body) {
        Ok(req) => req,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid pairing JSON: {err}"),
            )
            .into_response()
        }
    };
    let now = Utc::now();
    if let Err(err) = state.companion.claim_code(&req.code, now.timestamp()) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let token = format!(
        "{DEVICE_TOKEN_PREFIX}{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    match register_device(&state.store, &req.device_name, &token, now) {
        Ok(device) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "token": token,
                "deviceId": device.id,
                "deviceName": device.name,
                "expiresAt": device.expires_at,
                "apiBase": "/companion/api",
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `GET /admin/api/companion/devices` — admin only. Lists paired devices.
pub async fn list_devices(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    match list_registered_devices(&state.store) {
        Ok(devices) => (StatusCode::OK, Json(json!({ "devices": devices }))).into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `DELETE /admin/api/companion/devices/:id` — admin only. Revokes a device.
pub async fn revoke_device(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    match revoke_device_by_id(&state.store, &id) {
        Ok(true) => (StatusCode::OK, Json(json!({ "ok": true, "revoked": id }))).into_response(),
        Ok(false) => {
            api_error(StatusCode::NOT_FOUND, "No paired device with this id.").into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `GET /companion/api/state` — read-only overview for the paired device
/// (or the admin token).
pub async fn companion_state(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let now = Utc::now();
    let mut via_device = None;
    if let Some(token) = bearer_token(&headers) {
        match device_by_token(&state.store, &token, now) {
            Ok(Some((key, mut device))) => {
                let needs_touch = device
                    .last_seen_at
                    .as_deref()
                    .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
                    .map(|seen| (now - seen.with_timezone(&Utc)).num_seconds() >= 60)
                    .unwrap_or(true);
                if needs_touch {
                    touch_device(&state.store, &key, &mut device, now);
                }
                via_device = Some(device);
            }
            Ok(None) => {}
            Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        }
    }
    let via_admin = via_device.is_none() && state.shield.is_admin(&headers, None);
    if via_device.is_none() && !via_admin {
        return api_error(StatusCode::UNAUTHORIZED, "Companion device token required.")
            .into_response();
    }

    let active = active_build_version(&state);
    let packs_dir = version_packs::default_version_packs_dir();
    let pack = version_packs::resolve_version_pack(packs_dir.as_deref(), &active).ok();
    let (base_url, lan_ready) = companion_base_url(&state);
    let vault = state
        .store
        .get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")
        .ok();
    let inventory = vault.as_ref().map(|v| {
        let profiles: Vec<Value> = v
            .profiles
            .iter()
            .map(|(name, profile)| json!({ "profile": name, "items": profile.items.len(), "version": profile.version }))
            .collect();
        json!({
            "accountId": v.account_id,
            "displayName": v.display_name,
            "vbucks": v.vbucks,
            "battlePassLevel": v.battle_pass_level,
            "xp": v.xp,
            "profiles": profiles,
        })
    });
    let presence: Vec<Value> = state
        .social
        .presence
        .iter()
        .map(|p| json!(p.value()))
        .collect();
    let party_count = state
        .registry
        .kv_list(KvTable::Parties)
        .map(|p| p.len())
        .unwrap_or(0);
    let match_count = state
        .registry
        .kv_list(KvTable::Matches)
        .map(|m| m.len())
        .unwrap_or(0);
    let body = json!({
        "server": {
            "name": state.config.project.name,
            "version": env!("CARGO_PKG_VERSION"),
            "activeVersion": active,
            "supportedRange": state.config.project.supported_version_range,
            "lanUrl": base_url,
            "lanReady": lan_ready,
            "targetDevice": state
                .target_device
                .read()
                .map(|d| d.id().to_string())
                .unwrap_or_else(|_| state.config.platform.target_device.id().to_string()),
            "lanBridgeEnabled": state.config.platform.lan_bridge_enabled
                || state.config.platform.target_device.requires_lan_bridge(),
        },
        "versionPack": pack,
        "inventory": inventory,
        "events": crate::events::snapshot(&state),
        "shop": crate::shop::status(&state),
        "servers": state.orchestrator.status(),
        "players": presence,
        "partyCount": party_count,
        "matchCount": match_count,
        "access": if via_device.is_some() { "device" } else { "admin" },
        "time": now.to_rfc3339(),
    });
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `GET /companion` — the phone / Chromebook companion web app.
pub async fn companion_page() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (
                header::HeaderName::from_static("x-content-type-options"),
                "nosniff",
            ),
        ],
        COMPANION_HTML,
    )
        .into_response()
}

/// `GET /companion/manifest.webmanifest`
pub async fn companion_manifest() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/manifest+json"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        COMPANION_MANIFEST,
    )
        .into_response()
}

/// `GET /companion/sw.js` — minimal service worker for the app shell.
pub async fn companion_sw() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (
                header::HeaderName::from_static("service-worker-allowed"),
                "/companion",
            ),
        ],
        COMPANION_SW,
    )
        .into_response()
}

/// `GET /companion/icon.svg`
pub async fn companion_icon() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        COMPANION_ICON,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProjectRConfig;

    fn temp_store(tag: &str) -> (Arc<VaultStore>, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("projectr_companion_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = ProjectRConfig::default();
        cfg.storage.database_dir = dir.display().to_string();
        cfg.storage.database_file = dir.join("vault.redb").display().to_string();
        let store = VaultStore::open(&cfg).expect("open temp vault");
        (store, dir)
    }

    #[test]
    fn pairing_codes_are_single_use_and_expire() {
        let rt = CompanionRuntime::new();
        let (code, expires_at) = rt.issue_code(1_000);
        assert_eq!(code.len(), 6);
        assert!(code
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        assert_eq!(expires_at, 1_300);

        // Wrong code does not consume the real one.
        assert!(rt.claim_code("WRONG1", 1_010).is_err());
        // Case and separators are ignored.
        let messy = format!(" {} ", code.to_lowercase());
        rt.claim_code(&messy, 1_010).expect("first claim works");
        // Second claim fails: single use.
        assert!(rt.claim_code(&code, 1_011).is_err());

        // Expired code fails and is removed.
        let (code2, _) = rt.issue_code(2_000);
        assert_eq!(rt.active_code_count(), 1);
        assert!(rt.claim_code(&code2, 2_301).is_err());
        assert_eq!(rt.active_code_count(), 0);
    }

    #[test]
    fn active_codes_are_capped() {
        let rt = CompanionRuntime::new();
        for i in 0..(MAX_ACTIVE_CODES as i64 + 4) {
            rt.issue_code(5_000 + i);
        }
        assert_eq!(rt.active_code_count(), MAX_ACTIVE_CODES);
    }

    #[test]
    fn device_tokens_are_hashed_stored_and_expire() {
        let (store, dir) = temp_store("device");
        let now = Utc::now();
        let token = format!("{DEVICE_TOKEN_PREFIX}{}", Uuid::new_v4().simple());
        let device = register_device(&store, "  Samsung Chromebook  ", &token, now).unwrap();
        assert_eq!(device.name, "Samsung Chromebook");
        assert!(device.created_at.len() > 10);

        // Only the hash is stored, never the raw token.
        let stored = store
            .state_get(&format!("{DEVICE_PREFIX}{}", hash_device_token(&token)))
            .unwrap();
        assert!(stored.is_some());
        assert!(!store
            .state_get(&format!("{DEVICE_PREFIX}{token}"))
            .unwrap()
            .is_some());
        let raw = serde_json::to_string(&stored.unwrap()).unwrap();
        assert!(!raw.contains(&token));

        // Valid token resolves before expiry.
        let found = device_by_token(&store, &token, now + Duration::days(1))
            .unwrap()
            .unwrap();
        assert_eq!(found.1.id, device.id);
        // Expired token is rejected and removed.
        assert!(
            device_by_token(&store, &token, now + Duration::days(DEVICE_TTL_DAYS + 1))
                .unwrap()
                .is_none()
        );
        assert!(list_registered_devices(&store).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn devices_can_be_listed_and_revoked() {
        let (store, dir) = temp_store("revoke");
        let now = Utc::now();
        let token_a = format!("{DEVICE_TOKEN_PREFIX}{}", Uuid::new_v4().simple());
        let token_b = format!("{DEVICE_TOKEN_PREFIX}{}", Uuid::new_v4().simple());
        let a = register_device(&store, "iPhone", &token_a, now).unwrap();
        let _b = register_device(&store, "Pixel", &token_b, now).unwrap();
        assert_eq!(list_registered_devices(&store).unwrap().len(), 2);

        assert!(!revoke_device_by_id(&store, "missing").unwrap());
        assert!(revoke_device_by_id(&store, &a.id).unwrap());
        assert_eq!(list_registered_devices(&store).unwrap().len(), 1);
        assert!(device_by_token(&store, &token_a, now).unwrap().is_none());
        assert!(device_by_token(&store, &token_b, now).unwrap().is_some());

        // Bad token formats are rejected without touching the store.
        assert!(register_device(&store, "x", "not-a-token", now).is_err());
        assert!(device_by_token(&store, "not-a-token", now)
            .unwrap()
            .is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qr_codes_render_as_svg() {
        let svg = qr_svg("http://192.168.1.50:3551/companion?pair=ABC234").expect("qr svg");
        assert!(svg.contains("<svg"));
        assert!(qr_svg("").is_none() || svg.len() > 100);
    }
}
