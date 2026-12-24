//! Local account registration/login for the unified desktop launcher, plus the
//! auto-updater manifest endpoint (`GET /api/projectr/updates/manifest`).
//!
//! Accounts are stored in the universe database (`accounts` KV table) with a
//! salted SHA-256 password hash. A successful login issues an opaque session
//! token that is registered in the XMPP/party access-token registry, so the
//! same token works for the launcher, XMPP WebSocket and game clients.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::discord_auth::validate_display_name;
use crate::registry::KvTable;
use crate::{api_error, AppState};

const KEY_PREFIX: &str = "account:";
const SESSION_TTL_SECS: i64 = 8 * 3600;
const MIN_PASSWORD_LEN: usize = 4;
const MAX_PASSWORD_LEN: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredAccount {
    account_id: String,
    display_name: String,
    password_salt: String,
    password_hash: String,
    created_at_unix: i64,
    last_login_unix: i64,
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

pub fn validate_account_id(raw: &str) -> Result<String, String> {
    let id = raw.trim();
    if id.len() < 3 || id.len() > 48 {
        return Err("Account id must be 3 to 48 characters.".to_string());
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return Err("Account id may only contain letters, digits, '_', '-' and '.'.".to_string());
    }
    Ok(id.to_string())
}

pub fn validate_password(password: &str) -> Result<(), String> {
    if password.len() < MIN_PASSWORD_LEN {
        return Err(format!(
            "Password must have at least {MIN_PASSWORD_LEN} characters."
        ));
    }
    if password.len() > MAX_PASSWORD_LEN {
        return Err(format!(
            "Password must have at most {MAX_PASSWORD_LEN} characters."
        ));
    }
    Ok(())
}

/// Salted SHA-256 hex digest. Local loopback accounts only; the salt is a
/// random UUID returned per account.
pub fn hash_password(salt: &str, password: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    to_hex(&hasher.finalize())
}

fn account_key(account_id: &str) -> String {
    format!("{KEY_PREFIX}{}", account_id.trim().to_ascii_lowercase())
}

fn load_account(state: &AppState, account_id: &str) -> Result<Option<StoredAccount>, String> {
    let Some(raw) = state
        .registry
        .kv_get(KvTable::Accounts, &account_key(account_id))?
    else {
        return Ok(None);
    };
    serde_json::from_str::<StoredAccount>(&raw)
        .map(Some)
        .map_err(|e| format!("Corrupt stored account: {e}"))
}

fn save_account(state: &AppState, account: &StoredAccount) -> Result<(), String> {
    let json =
        serde_json::to_string(account).map_err(|e| format!("Failed to serialize account: {e}"))?;
    state
        .registry
        .kv_put(KvTable::Accounts, &account_key(&account.account_id), &json)
}

fn issue_session(state: &AppState, account_id: &str) -> Result<(String, i64), String> {
    let token = format!("projectr_session_{}", uuid::Uuid::new_v4());
    let expires_at = Utc::now().timestamp() + SESSION_TTL_SECS;
    {
        let mut tokens = state
            .xmpp_access_tokens
            .write()
            .map_err(|_| "Session token registry is unavailable.".to_string())?;
        let now = Utc::now().timestamp();
        tokens.retain(|_, expiry| *expiry > now);
        while tokens.len() >= 5000 {
            let oldest = tokens
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(token) => {
                    tokens.remove(&token);
                }
                None => break,
            }
        }
        tokens.insert(token.clone(), expires_at);
        let mut owners = state
            .token_owners
            .write()
            .map_err(|_| "Session token registry is unavailable.".to_string())?;
        owners.retain(|tok, _| tokens.contains_key(tok));
        owners.insert(token.clone(), account_id.trim().to_string());
    }
    Ok((token, expires_at))
}

fn parse_body(body: &Bytes) -> Value {
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

fn field<'a>(payload: &'a Value, names: &[&str]) -> &'a str {
    for name in names {
        if let Some(v) = payload.get(*name).and_then(|v| v.as_str()) {
            return v;
        }
    }
    ""
}

async fn account_response(
    state: &AppState,
    account_id: &str,
    display_name: &str,
    token: String,
    expires_at: i64,
) -> Response {
    let vault = state
        .store
        .get_or_create_account(account_id, display_name)
        .ok();
    let vbucks = vault.as_ref().map(|v| v.vbucks).unwrap_or(0);
    let display = vault
        .as_ref()
        .map(|v| v.display_name.clone())
        .unwrap_or_else(|| display_name.to_string());
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "displayName": display,
            "sessionToken": token,
            "access_token": token,
            "token_type": "bearer",
            "expiresIn": SESSION_TTL_SECS,
            "expiresAtUnix": expires_at,
            "vbucks": vbucks,
        })),
    )
        .into_response()
}

/// Validate the display name for a new local account. The same rule as the
/// Discord/admin path applies: regular players get 3-32 safe ASCII characters
/// and cannot use brackets or `[EPIC]` tags (HTTP 403).
fn registration_display_name(
    account_id: &str,
    raw_display: &str,
) -> Result<String, (StatusCode, String)> {
    let raw = raw_display.trim();
    let candidate = if raw.is_empty() { account_id } else { raw };
    validate_display_name(candidate, false).map_err(|msg| {
        let status = if candidate.contains('[') || candidate.contains(']') {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::BAD_REQUEST
        };
        (status, msg)
    })
}

/// `POST /api/projectr/accounts/register` — `{accountId, displayName?, password}`.
pub async fn post_register(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = parse_body(&body);
    let account_id = match validate_account_id(field(&payload, &["accountId", "account_id"])) {
        Ok(id) => id,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg).into_response(),
    };
    let password = field(&payload, &["password"]);
    if let Err(msg) = validate_password(password) {
        return api_error(StatusCode::BAD_REQUEST, msg).into_response();
    }
    let raw_display = field(&payload, &["displayName", "display_name"]);
    let display_name = match registration_display_name(&account_id, raw_display) {
        Ok(name) => name,
        Err((status, msg)) => return api_error(status, msg).into_response(),
    };
    match load_account(&state, &account_id) {
        Ok(Some(_)) => {
            return api_error(StatusCode::CONFLICT, "Account already exists.").into_response();
        }
        Ok(None) => {}
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
    let salt = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().timestamp();
    let stored = StoredAccount {
        account_id: account_id.clone(),
        display_name: display_name.clone(),
        password_hash: hash_password(&salt, password),
        password_salt: salt,
        created_at_unix: now,
        last_login_unix: 0,
    };
    if let Err(e) = save_account(&state, &stored) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    match issue_session(&state, &account_id) {
        Ok((token, expires_at)) => {
            account_response(&state, &account_id, &display_name, token, expires_at).await
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// `POST /api/projectr/accounts/login` — `{accountId, password}`.
pub async fn post_login(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = parse_body(&body);
    let account_id = field(&payload, &["accountId", "account_id"])
        .trim()
        .to_string();
    let password = field(&payload, &["password"]);
    if account_id.is_empty() || password.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Account id and password are required.",
        )
        .into_response();
    }
    let mut stored = match load_account(&state, &account_id) {
        Ok(Some(account)) => account,
        Ok(None) => {
            return api_error(StatusCode::UNAUTHORIZED, "Account not found.").into_response()
        }
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let candidate = hash_password(&stored.password_salt, password);
    if !constant_time_eq(&candidate, &stored.password_hash) {
        return api_error(StatusCode::UNAUTHORIZED, "Invalid password.").into_response();
    }
    stored.last_login_unix = Utc::now().timestamp();
    let _ = save_account(&state, &stored);
    match issue_session(&state, &stored.account_id) {
        Ok((token, expires_at)) => {
            account_response(
                &state,
                &stored.account_id,
                &stored.display_name,
                token,
                expires_at,
            )
            .await
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// Keep the local login record's display name aligned with the SQLite vault.
pub(crate) fn sync_stored_display_name(
    state: &AppState,
    account_id: &str,
    display_name: &str,
) -> Result<(), String> {
    let Some(mut stored) = load_account(state, account_id)? else {
        return Ok(());
    };
    if stored.display_name == display_name {
        return Ok(());
    }
    stored.display_name = display_name.to_string();
    save_account(state, &stored)
}

/// `POST /api/projectr/accounts/display-name` — update the caller's custom
/// display name. Authenticate with `Authorization: Bearer <session token>` or
/// with the account id and password in the JSON body.
pub async fn post_update_display_name(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let payload = parse_body(&body);
    let raw_display = field(&payload, &["displayName", "display_name"]);
    let display_name = match validate_display_name(raw_display, false) {
        Ok(name) => name,
        Err(msg) => {
            let status = if raw_display.contains('[') || raw_display.contains(']') {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            return api_error(status, msg).into_response();
        }
    };
    let requested_account = field(&payload, &["accountId", "account_id"]).trim();
    let token_account =
        crate::bearer_token(&headers).and_then(|token| crate::token_owner(&state, token));
    let account_id = if let Some(token_account) = token_account {
        if !requested_account.is_empty() && !requested_account.eq_ignore_ascii_case(&token_account)
        {
            return api_error(
                StatusCode::FORBIDDEN,
                "Session token does not match the account.",
            )
            .into_response();
        }
        token_account
    } else {
        let account_id = match validate_account_id(requested_account) {
            Ok(id) => id,
            Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg).into_response(),
        };
        let password = field(&payload, &["password"]);
        let stored = match load_account(&state, &account_id) {
            Ok(Some(account)) => account,
            Ok(None) => {
                return api_error(StatusCode::UNAUTHORIZED, "Account not found.").into_response()
            }
            Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        };
        let candidate = hash_password(&stored.password_salt, password);
        if !constant_time_eq(&candidate, &stored.password_hash) {
            return api_error(StatusCode::UNAUTHORIZED, "Invalid password.").into_response();
        }
        account_id
    };
    let vault = match state
        .store
        .update_account_display_name(&account_id, &display_name)
    {
        Ok(vault) => vault,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    if let Err(e) = sync_stored_display_name(&state, &account_id, &vault.display_name) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    let _ = state
        .xmpp_tx
        .send(crate::xmpp::build_profile_refresh_stanza_named(
            &account_id,
            "DisplayName_Updated",
            Some(&vault.display_name),
        ));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": vault.account_id,
            "displayName": vault.display_name,
            "display_name": vault.display_name,
        })),
    )
        .into_response()
}

/// `GET /api/projectr/accounts` — admin-only account listing.
pub async fn list_accounts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    if !state
        .shield
        .is_admin(&headers, query.get("token").map(|s| s.as_str()))
    {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let mut accounts = Vec::new();
    match state.registry.kv_list_prefix(KvTable::Accounts, KEY_PREFIX) {
        Ok(entries) => {
            for (_, raw) in entries {
                if let Ok(account) = serde_json::from_str::<StoredAccount>(&raw) {
                    accounts.push(json!({
                        "accountId": account.account_id,
                        "displayName": account.display_name,
                        "createdAtUnix": account.created_at_unix,
                        "lastLoginUnix": account.last_login_unix,
                    }));
                }
            }
        }
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
    (StatusCode::OK, Json(json!({ "accounts": accounts }))).into_response()
}

/// Builds the auto-updater manifest. `version` and `url` can be overridden with
/// `PROJECTR_RELEASE_VERSION` / `PROJECTR_UPDATE_URL`; `PROJECTR_UPDATE_SHA256`
/// and `PROJECTR_UPDATE_NOTES` fill the optional fields.
pub fn build_update_manifest(version: &str, url: &str, sha256: &str, notes: &str) -> Value {
    json!({
        "version": version,
        "notes": notes,
        "url": url,
        "download_url": url,
        "sha256": sha256,
        "channel": "stable",
        "platform": "multi-platform",
        "publishedAt": Utc::now().to_rfc3339(),
    })
}

/// Default update archive name served by `GET /downloads/ProjectR-Windows-PC-Handheld.zip`.
pub const DEFAULT_UPDATE_ARCHIVE: &str = "ProjectR-Windows-PC-Handheld.zip";

/// Folder with update archives. `PROJECTR_DOWNLOADS_DIR`, else
/// `./ProjectR_Data/downloads`.
pub fn downloads_dir() -> PathBuf {
    std::env::var("PROJECTR_DOWNLOADS_DIR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ProjectR_Data").join("downloads"))
}

/// True for a flat, safe file name (no folders, no `..`, ASCII only).
pub fn is_safe_download_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// SHA-256 of a local file as lowercase hex. Returns `None` when unreadable.
pub fn file_sha256(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

type ShaCacheEntry = (PathBuf, u64, u128, String);
static LOCAL_SHA_CACHE: OnceLock<Mutex<Option<ShaCacheEntry>>> = OnceLock::new();

/// SHA-256 of a local archive, cached by path, size and modification time and
/// computed on the blocking pool so repeated launcher manifest polls never
/// stall a Tokio worker or re-read an unchanged archive.
async fn local_archive_sha256(path: &Path) -> Option<String> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    if !metadata.is_file() {
        return None;
    }
    let mtime_nanos = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let path_buf = path.to_path_buf();
    if let Ok(guard) = LOCAL_SHA_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        if let Some((cached_path, cached_len, cached_mtime, cached_sha)) = guard.as_ref() {
            if cached_path == &path_buf
                && *cached_len == metadata.len()
                && *cached_mtime == mtime_nanos
            {
                return Some(cached_sha.clone());
            }
        }
    }
    let hash_path = path_buf.clone();
    let sha256 = tokio::task::spawn_blocking(move || file_sha256(&hash_path))
        .await
        .ok()
        .flatten()?;
    if let Ok(mut guard) = LOCAL_SHA_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some((path_buf, metadata.len(), mtime_nanos, sha256.clone()));
    }
    Some(sha256)
}

/// `GET /api/projectr/updates/manifest` — auto-updater manifest for the launcher.
/// The SHA-256 is taken from `PROJECTR_UPDATE_SHA256`, or computed from the
/// local update archive when the default local URL is used.
pub async fn get_update_manifest(State(state): State<Arc<AppState>>) -> Response {
    let version = std::env::var("PROJECTR_RELEASE_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let lan_ip = crate::effective_advertised_host(&state);
    let default_url = format!(
        "http://{}:{}/downloads/{}",
        lan_ip, state.config.network.http_eos_port, DEFAULT_UPDATE_ARCHIVE
    );
    let override_url = std::env::var("PROJECTR_UPDATE_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let using_local_archive = override_url.is_none();
    let url = override_url.unwrap_or(default_url);
    let archive_path = downloads_dir().join(DEFAULT_UPDATE_ARCHIVE);
    let configured_sha = std::env::var("PROJECTR_UPDATE_SHA256")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let sha256 = match configured_sha {
        Some(sha) => sha,
        None if using_local_archive => local_archive_sha256(&archive_path)
            .await
            .unwrap_or_default(),
        None => String::new(),
    };
    let notes = std::env::var("PROJECTR_UPDATE_NOTES").unwrap_or_else(|_| {
        "Project R release with cross-play, hardware scaling and launcher updates.".to_string()
    });
    let mut manifest = build_update_manifest(&version, &url, &sha256, &notes);
    if let Some(object) = manifest.as_object_mut() {
        object.insert(
            "downloadAvailable".to_string(),
            json!(!using_local_archive || archive_path.is_file()),
        );
    }
    (StatusCode::OK, Json(manifest)).into_response()
}

/// `GET /downloads/:file` — streams update archives from [`downloads_dir`]
/// in bounded chunks instead of buffering whole archives in memory.
pub async fn get_download(UrlPath(file): UrlPath<String>) -> Response {
    if !is_safe_download_name(&file) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid download name.").into_response();
    }
    let path = downloads_dir().join(&file);
    match tokio::fs::metadata(&path).await {
        Ok(meta) if meta.is_file() => {}
        _ => return api_error(StatusCode::NOT_FOUND, "Download not found.").into_response(),
    }
    let file_handle = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Download could not be opened.",
            )
            .into_response()
        }
    };
    let content_length = file_handle.metadata().await.ok().map(|meta| meta.len());
    let lower = file.to_ascii_lowercase();
    let content_type = if lower.ends_with(".zip") {
        "application/zip"
    } else if lower.ends_with(".exe") {
        "application/vnd.microsoft.portable-executable"
    } else {
        "application/octet-stream"
    };
    let stream = futures_util::stream::unfold(Some(file_handle), |state| async move {
        let mut file = state?;
        let mut buffer = vec![0u8; 64 * 1024];
        match file.read(&mut buffer).await {
            Ok(0) => None,
            Ok(read) => {
                buffer.truncate(read);
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buffer)), Some(file)))
            }
            Err(err) => Some((Err(err), None)),
        }
    });
    let mut response = match Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, content_type)
        .body(Body::from_stream(stream))
    {
        Ok(response) => response,
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not build download response.",
            )
            .into_response()
        }
    };
    if let Some(length) = content_length {
        if let Ok(value) = axum::http::HeaderValue::from_str(&length.to_string()) {
            response
                .headers_mut()
                .insert(axum::http::header::CONTENT_LENGTH, value);
        }
    }
    if let Ok(value) =
        axum::http::HeaderValue::from_str(&format!("attachment; filename=\"{file}\""))
    {
        response
            .headers_mut()
            .insert(axum::http::header::CONTENT_DISPOSITION, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_account_ids() {
        assert_eq!(validate_account_id("  Player_One ").unwrap(), "Player_One");
        assert!(validate_account_id("ab").is_err());
        assert!(validate_account_id("bad id").is_err());
        assert!(validate_account_id("bad/id").is_err());
    }

    #[test]
    fn registration_display_name_enforces_safe_rules() {
        assert_eq!(
            registration_display_name("acct_1", "  Player   One  ").unwrap(),
            "Player One"
        );
        assert_eq!(
            registration_display_name("acct_1", "   ").unwrap(),
            "acct_1"
        );
        for blocked in ["[EPIC] carmiela", "Player[Dev]", "name]"] {
            let (status, msg) = registration_display_name("acct_1", blocked).unwrap_err();
            assert_eq!(status, StatusCode::FORBIDDEN, "{blocked}: {msg}");
            assert!(msg.contains("brackets"));
        }
        for invalid in ["ab", "bad name!", "Player\u{00e9}", "a".repeat(33).as_str()] {
            let (status, _) = registration_display_name("acct_1", invalid).unwrap_err();
            assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
        }
    }

    #[test]
    fn password_hash_is_salted_and_deterministic() {
        let a = hash_password("salt-a", "secret123");
        let b = hash_password("salt-b", "secret123");
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert_eq!(a, hash_password("salt-a", "secret123"));
        assert!(constant_time_eq(&a, &hash_password("salt-a", "secret123")));
        assert!(!constant_time_eq(&a, &b));
        assert!(validate_password("123").is_err());
        assert!(validate_password("1234").is_ok());
    }

    #[test]
    fn download_names_are_flat_and_safe() {
        assert!(is_safe_download_name("ProjectR-Windows-PC-Handheld.zip"));
        assert!(is_safe_download_name("ProjectR-Launcher.update"));
        assert!(!is_safe_download_name("../secret.zip"));
        assert!(!is_safe_download_name("dir/file.zip"));
        assert!(!is_safe_download_name("a\\b.zip"));
        assert!(!is_safe_download_name(".hidden"));
        assert!(!is_safe_download_name(""));
        assert!(!is_safe_download_name("bad name.zip"));
    }

    #[test]
    fn file_sha256_hashes_archives() {
        let dir = std::env::temp_dir().join(format!("projectr_dl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(DEFAULT_UPDATE_ARCHIVE);
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(
            file_sha256(&file).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(file_sha256(&dir.join("missing.zip")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_has_launcher_fields() {
        let m = build_update_manifest(
            "0.31.40",
            "http://127.0.0.1:3551/downloads/a.zip",
            "abc",
            "notes",
        );
        assert_eq!(m["version"], "0.31.40");
        assert_eq!(m["url"], "http://127.0.0.1:3551/downloads/a.zip");
        assert_eq!(m["download_url"], "http://127.0.0.1:3551/downloads/a.zip");
        assert_eq!(m["sha256"], "abc");
        assert_eq!(m["notes"], "notes");
    }
}
