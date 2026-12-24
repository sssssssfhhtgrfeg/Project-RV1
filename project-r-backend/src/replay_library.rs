//! Fortnite `.replay` library: SQLite metadata, disk chunk storage and the
//! HTTP Network Replay Streamer endpoints used by Career -> Replays.
//!
//! Legacy `.prdemo` JSON replay handlers remain in `replays.rs`.

use crate::db::DbPool;
use crate::{api_error, AppState};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use project_r_shared::replays::{
    replay_network_family, replay_versions_compatible, validate_account_segment,
    validate_replay_filename, validate_replay_id, ReplayRecord, DEFAULT_MAX_REPLAY_FILE_BYTES,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashMap;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::io::AsyncReadExt;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

const REPLAY_COLUMNS: &str = "replay_id, account_id, session_id, friendly_name, playlist_name, \
build_version, changelist, timestamp_utc, length_ms, file_size_bytes, player_count, \
eliminations, placement, is_corrupted, storage_path, is_complete, is_pinned";

// ---------------------------------------------------------------------------
// Config and rate limiting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ReplayStoreConfig {
    root: PathBuf,
    max_per_account: usize,
    max_bytes_per_account: u64,
    max_file_bytes: u64,
    max_replay_bytes: u64,
    rate_limit_per_minute: u32,
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl ReplayStoreConfig {
    fn from_state(state: &AppState) -> Self {
        let cfg = &state.config.replays;
        let root = env_non_empty("PROJECTR_REPLAY_DIR")
            .or_else(|| env_non_empty("PROJECTR_REPLAYS_DIR"))
            .or_else(|| env_non_empty("PROJECTR_REPLAY_ROOT"))
            .or_else(|| env_non_empty("PROJECTR_REPLAY_STORAGE_DIR"))
            .or_else(|| {
                let dir = cfg.directory.trim();
                if dir.is_empty() {
                    None
                } else {
                    Some(dir.to_string())
                }
            })
            .unwrap_or_else(|| project_r_shared::replays::DEFAULT_REPLAY_DIRECTORY.to_string());
        let max_per_account = env_non_empty("PROJECTR_REPLAY_MAX_PER_ACCOUNT")
            .or_else(|| env_non_empty("PROJECTR_REPLAY_MAX_REPLAYS"))
            .or_else(|| env_non_empty("PROJECTR_MAX_REPLAYS_PER_ACCOUNT"))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(cfg.max_per_account)
            .max(1);
        let max_bytes_per_account = env_non_empty("PROJECTR_REPLAY_MAX_BYTES_PER_ACCOUNT")
            .or_else(|| env_non_empty("PROJECTR_REPLAY_QUOTA_BYTES"))
            .or_else(|| env_non_empty("PROJECTR_MAX_REPLAY_BYTES_PER_ACCOUNT"))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(cfg.max_bytes_per_account)
            .max(1);
        let max_file_bytes = env_non_empty("PROJECTR_REPLAY_MAX_FILE_BYTES")
            .or_else(|| env_non_empty("PROJECTR_REPLAY_CHUNK_LIMIT"))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(cfg.max_file_bytes)
            .clamp(1, DEFAULT_MAX_REPLAY_FILE_BYTES);
        let max_replay_bytes = env_non_empty("PROJECTR_REPLAY_MAX_REPLAY_BYTES")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(cfg.max_replay_bytes)
            .max(1);
        let rate_limit_per_minute = env_non_empty("PROJECTR_REPLAY_RATE_LIMIT")
            .or_else(|| env_non_empty("PROJECTR_REPLAY_RATE_LIMIT_PER_MINUTE"))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(cfg.rate_limit_per_minute)
            .max(1);
        Self {
            root: PathBuf::from(root),
            max_per_account,
            max_bytes_per_account,
            max_file_bytes,
            max_replay_bytes,
            rate_limit_per_minute,
        }
    }
}

struct ReplayRateLimiter {
    buckets: Mutex<HashMap<String, (Instant, u32)>>,
}

static RATE_LIMITER: OnceLock<ReplayRateLimiter> = OnceLock::new();

fn check_rate_limit(account: &str, limit: u32) -> Result<(), Response> {
    if limit == 0 {
        return Ok(());
    }
    let limiter = RATE_LIMITER.get_or_init(|| ReplayRateLimiter {
        buckets: Mutex::new(HashMap::new()),
    });
    let mut buckets = limiter
        .buckets
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = Instant::now();
    if buckets.len() > 4096 {
        buckets.retain(|_, (start, _)| now.duration_since(*start).as_secs() < 120);
    }
    let entry = buckets
        .entry(account.to_string())
        .or_insert_with(|| (now, 0));
    if now.duration_since(entry.0).as_secs() >= 60 {
        *entry = (now, 0);
    }
    if entry.1 >= limit {
        let mut response = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": "Replay request rate limit exceeded. Retry shortly.",
                "limitPerMinute": limit,
            })),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return Err(response);
    }
    entry.1 += 1;
    Ok(())
}

// ---------------------------------------------------------------------------
// Auth, sessions and HMAC
// ---------------------------------------------------------------------------

struct AuthContext {
    account_id: String,
    admin: bool,
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn query_str(query: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for key in keys {
        for (candidate, value) in query {
            if candidate.eq_ignore_ascii_case(key) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn request_token(headers: &HeaderMap, query: &HashMap<String, String>) -> Option<String> {
    crate::bearer_token(headers)
        .map(str::to_string)
        .or_else(|| header_str(headers, "x-projectr-token").map(str::to_string))
        .or_else(|| query_str(query, &["access_token", "token"]))
}

fn authenticate(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Result<AuthContext, Response> {
    let admin_query_token = query_str(query, &["admin_token", "adminToken"]);
    let admin = state.shield.is_admin(headers, admin_query_token.as_deref());
    if let Some(token) = request_token(headers, query) {
        if let Some(owner) = crate::token_owner(state, &token) {
            validate_account_segment(&owner)
                .map_err(|err| api_error(StatusCode::BAD_REQUEST, err).into_response())?;
            return Ok(AuthContext {
                account_id: owner,
                admin,
            });
        }
    }
    if admin {
        let selected = query_str(query, &["accountId", "account_id"])
            .or_else(|| header_str(headers, "x-projectr-account-id").map(str::to_string))
            .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
        validate_account_segment(&selected)
            .map_err(|err| api_error(StatusCode::BAD_REQUEST, err).into_response())?;
        return Ok(AuthContext {
            account_id: selected,
            admin: true,
        });
    }
    Err((
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "error": "Replay authentication required. Send Authorization: Bearer <OAuth access token>.",
            "wwwAuthenticate": "Bearer realm=\"ProjectR Replays\"",
        })),
    )
        .into_response())
}

fn require_record_owner(auth: &AuthContext, record: &ReplayRecord) -> Result<(), Response> {
    if auth.admin || auth.account_id == record.account_id {
        Ok(())
    } else {
        Err(api_error(StatusCode::FORBIDDEN, "Replay belongs to another account.").into_response())
    }
}

fn hmac_secret(state: &AppState) -> Option<Vec<u8>> {
    for name in [
        "PROJECTR_REPLAY_HMAC_SECRET",
        "PROJECTR_REWARD_HMAC_SECRET",
        "PROJECTR_ADMIN_API_KEY",
    ] {
        if let Some(value) = env_non_empty(name) {
            return Some(value.into_bytes());
        }
    }
    let token = state.shield.admin_token.trim().to_string();
    if token.is_empty() {
        Some(b"projectr-replay-local-hmac".to_vec())
    } else {
        Some(token.into_bytes())
    }
}

fn sign_message(secret: &[u8], message: &str) -> Option<String> {
    let mut mac = HmacSha256::new_from_slice(secret).ok()?;
    mac.update(message.as_bytes());
    Some(hex::encode(mac.finalize().into_bytes()))
}

fn replay_upload_hmac(
    state: &AppState,
    account: &str,
    replay_id: &str,
    session_id: &str,
) -> Option<String> {
    let secret = hmac_secret(state)?;
    sign_message(&secret, &format!("{account}\n{replay_id}\n{session_id}"))
}

fn provided_hmac(headers: &HeaderMap, query: &HashMap<String, String>) -> Option<String> {
    for name in [
        "x-projectr-replay-hmac",
        "x-replay-hmac",
        "x-projectr-replay-signature",
        "x-replay-signature",
        "x-projectr-signature",
        "x-signature",
        "x-hmac",
    ] {
        if let Some(raw) = header_str(headers, name) {
            let value = raw.strip_prefix("sha256=").unwrap_or(raw).trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    query_str(query, &["hmac", "signature", "x-projectr-replay-hmac"])
}

fn verify_replay_hmac(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    account: &str,
    replay_id: &str,
    session_id: Option<&str>,
) -> Result<(), Response> {
    let Some(provided) = provided_hmac(headers, query) else {
        return Ok(());
    };
    let Some(secret) = hmac_secret(state) else {
        return Err(
            api_error(StatusCode::UNAUTHORIZED, "Replay HMAC validation failed.").into_response(),
        );
    };
    let mut candidates = vec![
        format!("{account}\n{replay_id}"),
        format!("{account}|{replay_id}"),
        replay_id.to_string(),
    ];
    if let Some(session) = session_id {
        candidates.push(format!("{account}\n{replay_id}\n{session}"));
        candidates.push(format!("{account}|{replay_id}|{session}"));
        candidates.push(format!("{replay_id}\n{session}"));
        candidates.push(session.to_string());
    }
    let matched = candidates
        .iter()
        .filter_map(|message| sign_message(&secret, message))
        .any(|expected| expected.eq_ignore_ascii_case(provided.as_str()));
    if matched {
        Ok(())
    } else {
        Err(api_error(StatusCode::UNAUTHORIZED, "Invalid replay HMAC signature.").into_response())
    }
}

fn verify_session(
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    record: &ReplayRecord,
) -> Result<(), Response> {
    let supplied = query_str(
        query,
        &["sessionId", "session_id", "session", "uploadSession"],
    )
    .or_else(|| {
        header_str(headers, "x-projectr-replay-session")
            .or_else(|| header_str(headers, "x-replay-session"))
            .map(str::to_string)
    });
    if let Some(session) = supplied {
        if session != record.session_id {
            return Err(api_error(
                StatusCode::CONFLICT,
                "Upload session does not match startUploading.",
            )
            .into_response());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Metadata parsing helpers
// ---------------------------------------------------------------------------

fn json_lookup<'a>(body: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let object = body.as_object()?;
    for key in keys {
        if let Some(value) = object.get(*key) {
            if !value.is_null() {
                return Some(value);
            }
        }
        for (candidate, value) in object {
            if candidate.eq_ignore_ascii_case(key) && !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn value_as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f.round() as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

fn value_as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn body_string(body: &Value, keys: &[&str]) -> Option<String> {
    json_lookup(body, keys).and_then(value_as_string)
}

fn body_i64(body: &Value, keys: &[&str]) -> Option<i64> {
    json_lookup(body, keys).and_then(value_as_i64)
}

fn body_bool(body: &Value, keys: &[&str]) -> Option<bool> {
    json_lookup(body, keys).and_then(value_as_bool)
}

fn meta_string(query: &HashMap<String, String>, body: &Value, keys: &[&str]) -> Option<String> {
    body_string(body, keys).or_else(|| query_str(query, keys))
}

fn meta_i64(query: &HashMap<String, String>, body: &Value, keys: &[&str]) -> Option<i64> {
    body_i64(body, keys).or_else(|| query_str(query, keys).and_then(|raw| raw.parse::<i64>().ok()))
}

fn meta_bool(query: &HashMap<String, String>, body: &Value, keys: &[&str]) -> Option<bool> {
    body_bool(body, keys).or_else(|| {
        query_str(query, keys).and_then(|raw| match raw.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        })
    })
}

fn parse_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(number) = trimmed.parse::<i64>() {
        return Some(if number > 10_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.timestamp());
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y.%m.%d-%H.%M.%S") {
        return Some(naive.and_utc().timestamp());
    }
    trimmed.parse::<f64>().ok().map(|f| {
        let n = f.round() as i64;
        if n > 10_000_000_000 {
            n / 1000
        } else {
            n
        }
    })
}

/// `time=90` (seconds) -> 90000 ms; values that already look like milliseconds
/// (for example `time=90000`) stay milliseconds.
fn time_query_to_ms(raw: &str) -> Option<i64> {
    let value = raw.trim().parse::<f64>().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    if value <= 86_400.0 {
        Some((value * 1000.0).round() as i64)
    } else {
        Some(value.round() as i64)
    }
}

fn length_ms_from_request(query: &HashMap<String, String>, body: &Value) -> Option<i64> {
    if let Some(ms) = meta_i64(
        query,
        body,
        &[
            "lengthMs",
            "length_ms",
            "demoTimeInMs",
            "durationMs",
            "duration_ms",
        ],
    ) {
        return Some(ms.max(0));
    }
    query_str(query, &["time", "mTime2", "lastChunkTime"]).and_then(|raw| time_query_to_ms(&raw))
}

fn parse_body_json(body: &Bytes) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(value) => Ok(value),
        Err(_) => {
            let text = String::from_utf8_lossy(body);
            let trimmed = text.trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                Err(api_error(StatusCode::BAD_REQUEST, "Invalid JSON body.").into_response())
            } else {
                Ok(json!({}))
            }
        }
    }
}

fn resolve_build_version(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    body: &Value,
) -> String {
    meta_string(
        query,
        body,
        &[
            "buildVersion",
            "build_version",
            "BuildVersion",
            "networkVersion",
            "version",
        ],
    )
    .or_else(|| header_str(headers, "x-projectr-build").map(str::to_string))
    .or_else(|| {
        state
            .active_build_version
            .read()
            .ok()
            .map(|version| version.clone())
    })
    .filter(|value| !value.trim().is_empty())
    .unwrap_or_else(|| state.config.project.build_version.clone())
}

// ---------------------------------------------------------------------------
// Storage paths, atomic writes and directory stats
// ---------------------------------------------------------------------------

fn replay_directory(root: &FsPath, account_id: &str, replay_id: &str) -> Result<PathBuf, String> {
    validate_account_segment(account_id)?;
    validate_replay_id(replay_id)?;
    let dir = root.join(account_id).join(replay_id);
    if dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("replay path traversal rejected".to_string());
    }
    Ok(dir)
}

async fn prepare_replay_directory(
    config: &ReplayStoreConfig,
    account_id: &str,
    replay_id: &str,
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(&config.root)
        .await
        .map_err(|err| format!("Failed to create replay root: {err}"))?;
    let root_canon = tokio::fs::canonicalize(&config.root)
        .await
        .map_err(|err| format!("Failed to resolve replay root: {err}"))?;
    let dir = replay_directory(&config.root, account_id, replay_id)?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| format!("Failed to create replay directory: {err}"))?;
    let dir_canon = tokio::fs::canonicalize(&dir)
        .await
        .map_err(|err| format!("Failed to resolve replay directory: {err}"))?;
    if !dir_canon.starts_with(&root_canon) {
        return Err("Replay path escapes the configured storage root.".to_string());
    }
    Ok(dir_canon)
}

async fn resolve_existing_replay_file(
    config: &ReplayStoreConfig,
    account_id: &str,
    replay_id: &str,
    filename: &str,
) -> Result<PathBuf, String> {
    validate_account_segment(account_id)?;
    validate_replay_id(replay_id)?;
    validate_replay_filename(filename)?;
    let root_canon = tokio::fs::canonicalize(&config.root)
        .await
        .map_err(|_| "Replay storage root is unavailable.".to_string())?;
    let dir = replay_directory(&config.root, account_id, replay_id)?;
    let dir_canon = tokio::fs::canonicalize(&dir)
        .await
        .map_err(|_| "Replay directory not found.".to_string())?;
    if !dir_canon.starts_with(&root_canon) {
        return Err("Replay path escapes the configured storage root.".to_string());
    }
    let path = dir_canon.join(filename);
    match tokio::fs::symlink_metadata(&path).await {
        Ok(meta) if meta.file_type().is_file() => Ok(path),
        Ok(_) => Err("Replay file is not a regular file.".to_string()),
        Err(_) => Err("Replay file not found.".to_string()),
    }
}

async fn atomic_write(dir: &FsPath, filename: &str, data: &[u8]) -> Result<(), String> {
    validate_replay_filename(filename)?;
    let target = dir.join(filename);
    let tmp = dir.join(format!(".tmp-{}-{}", Uuid::new_v4().simple(), filename));
    if let Err(err) = tokio::fs::write(&tmp, data).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(format!("Failed to write replay temp file: {err}"));
    }
    if let Err(err) = tokio::fs::rename(&tmp, &target).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(format!("Failed to finalize replay file: {err}"));
    }
    Ok(())
}

#[derive(Debug, Default, Clone, Copy)]
struct DirStats {
    total_bytes: u64,
    file_count: u64,
    stream_chunks: u64,
    checkpoint_chunks: u64,
    event_files: u64,
    has_header: bool,
    has_stream: bool,
}

async fn replay_dir_stats(dir: &FsPath) -> Result<DirStats, String> {
    let mut stats = DirStats::default();
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(stats),
        Err(err) => return Err(format!("Failed to read replay directory: {err}")),
    };
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("Failed to read replay directory entry: {err}"))?
    {
        let Ok(file_type) = entry.file_type().await else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".tmp-") {
            continue;
        }
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        let len = meta.len();
        stats.total_bytes = stats.total_bytes.saturating_add(len);
        stats.file_count += 1;
        if name == "replay.header" && len > 0 {
            stats.has_header = true;
        }
        if name.starts_with("stream.") && len > 0 {
            stats.stream_chunks += 1;
            stats.has_stream = true;
        }
        if name.starts_with("checkpoint.") && len > 0 {
            stats.checkpoint_chunks += 1;
            stats.has_stream = true;
        }
        if name.starts_with("event.") {
            stats.event_files += 1;
        }
    }
    Ok(stats)
}

async fn replay_num_chunks(dir: &FsPath) -> u64 {
    let stats = replay_dir_stats(dir).await.unwrap_or_default();
    if stats.stream_chunks > 0 {
        stats.stream_chunks
    } else {
        stats.file_count
    }
}

// ---------------------------------------------------------------------------
// SQLite persistence
// ---------------------------------------------------------------------------

fn map_replay_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReplayRecord> {
    Ok(ReplayRecord {
        replay_id: row.get(0)?,
        account_id: row.get(1)?,
        session_id: row.get(2)?,
        friendly_name: row.get(3)?,
        playlist_name: row.get(4)?,
        build_version: row.get(5)?,
        changelist: row.get(6)?,
        timestamp_utc: row.get(7)?,
        length_ms: row.get(8)?,
        file_size_bytes: row.get(9)?,
        player_count: row.get::<_, i64>(10)? as i32,
        eliminations: row.get::<_, i64>(11)? as i32,
        placement: row.get::<_, i64>(12)? as i32,
        is_corrupted: row.get::<_, i64>(13)? != 0,
        storage_path: row.get(14)?,
        is_complete: row.get::<_, i64>(15)? != 0,
        is_pinned: row.get::<_, i64>(16)? != 0,
    })
}

fn db_get_replay(db: &DbPool, replay_id: &str) -> Result<Option<ReplayRecord>, String> {
    db.with_read(|conn| {
        conn.query_row(
            &format!("SELECT {REPLAY_COLUMNS} FROM replays WHERE replay_id = ?1"),
            params![replay_id],
            map_replay_row,
        )
        .optional()
        .map_err(|err| format!("SQLite replay lookup failed: {err}"))
    })
}

fn db_insert_or_reset_replay(db: &DbPool, record: &ReplayRecord, now: i64) -> Result<(), String> {
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO replays (replay_id, account_id, session_id, friendly_name, playlist_name, build_version, changelist, timestamp_utc, length_ms, file_size_bytes, player_count, eliminations, placement, is_corrupted, storage_path, is_complete, is_pinned, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14, 0, 0, ?15, ?15) ON CONFLICT(replay_id) DO UPDATE SET account_id = excluded.account_id, session_id = excluded.session_id, friendly_name = excluded.friendly_name, playlist_name = excluded.playlist_name, build_version = excluded.build_version, changelist = excluded.changelist, timestamp_utc = excluded.timestamp_utc, length_ms = excluded.length_ms, file_size_bytes = excluded.file_size_bytes, player_count = excluded.player_count, eliminations = excluded.eliminations, placement = excluded.placement, is_corrupted = 0, storage_path = excluded.storage_path, is_complete = 0, updated_at = excluded.updated_at",
            params![
                record.replay_id,
                record.account_id,
                record.session_id,
                record.friendly_name,
                record.playlist_name,
                record.build_version,
                record.changelist,
                record.timestamp_utc,
                record.length_ms,
                record.file_size_bytes,
                record.player_count,
                record.eliminations,
                record.placement,
                record.storage_path,
                now,
            ],
        )
        .map_err(|err| format!("SQLite replay insert failed: {err}"))?;
        Ok(())
    })
}

fn db_update_replay_upload(db: &DbPool, record: &ReplayRecord, now: i64) -> Result<(), String> {
    db.with_tx(|tx| {
        tx.execute(
            "UPDATE replays SET friendly_name = ?2, playlist_name = ?3, build_version = ?4, changelist = ?5, timestamp_utc = ?6, length_ms = ?7, file_size_bytes = ?8, player_count = ?9, eliminations = ?10, placement = ?11, storage_path = ?12, updated_at = ?13 WHERE replay_id = ?1",
            params![
                record.replay_id,
                record.friendly_name,
                record.playlist_name,
                record.build_version,
                record.changelist,
                record.timestamp_utc,
                record.length_ms,
                record.file_size_bytes,
                record.player_count,
                record.eliminations,
                record.placement,
                record.storage_path,
                now,
            ],
        )
        .map_err(|err| format!("SQLite replay update failed: {err}"))?;
        Ok(())
    })
}

fn db_finalize_replay(db: &DbPool, record: &ReplayRecord, now: i64) -> Result<(), String> {
    db.with_tx(|tx| {
        tx.execute(
            "UPDATE replays SET friendly_name = ?2, playlist_name = ?3, build_version = ?4, changelist = ?5, timestamp_utc = ?6, length_ms = ?7, file_size_bytes = ?8, player_count = ?9, eliminations = ?10, placement = ?11, storage_path = ?12, is_corrupted = ?13, is_complete = 1, updated_at = ?14 WHERE replay_id = ?1",
            params![
                record.replay_id,
                record.friendly_name,
                record.playlist_name,
                record.build_version,
                record.changelist,
                record.timestamp_utc,
                record.length_ms,
                record.file_size_bytes,
                record.player_count,
                record.eliminations,
                record.placement,
                record.storage_path,
                i64::from(record.is_corrupted),
                now,
            ],
        )
        .map_err(|err| format!("SQLite replay finalize failed: {err}"))?;
        Ok(())
    })
}

fn db_list_account_replays(
    db: &DbPool,
    account_id: &str,
    include_corrupted: bool,
) -> Result<Vec<ReplayRecord>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {REPLAY_COLUMNS} FROM replays WHERE account_id = ?1 AND is_complete = 1 AND (is_corrupted = 0 OR ?2 = 1) ORDER BY timestamp_utc DESC, created_at DESC, rowid DESC"
            ))
            .map_err(|err| format!("SQLite replay list prepare failed: {err}"))?;
        let rows = stmt
            .query_map(params![account_id, i64::from(include_corrupted)], map_replay_row)
            .map_err(|err| format!("SQLite replay list failed: {err}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| format!("SQLite replay row failed: {err}"))?);
        }
        Ok(out)
    })
}

fn db_list_all_replays(
    db: &DbPool,
    account_id: Option<&str>,
    replay_id: Option<&str>,
    include_corrupted: bool,
    limit: usize,
) -> Result<Vec<ReplayRecord>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {REPLAY_COLUMNS} FROM replays WHERE is_complete = 1 AND (is_corrupted = 0 OR ?1 = 1) AND (?2 IS NULL OR account_id = ?2) AND (?3 IS NULL OR replay_id = ?3) ORDER BY timestamp_utc DESC, created_at DESC, rowid DESC LIMIT ?4"
            ))
            .map_err(|err| format!("SQLite replay summary prepare failed: {err}"))?;
        let rows = stmt
            .query_map(
                params![
                    i64::from(include_corrupted),
                    account_id,
                    replay_id,
                    limit as i64
                ],
                map_replay_row,
            )
            .map_err(|err| format!("SQLite replay summary query failed: {err}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| format!("SQLite replay summary row failed: {err}"))?);
        }
        Ok(out)
    })
}

fn db_account_quota_usage(db: &DbPool, account_id: &str) -> Result<(u64, u64), String> {
    db.with_read(|conn| {
        conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(file_size_bytes), 0) FROM replays WHERE account_id = ?1 AND is_complete = 1",
            params![account_id],
            |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
        )
        .map_err(|err| format!("SQLite replay quota query failed: {err}"))
    })
}

fn db_prune_candidates(db: &DbPool, account_id: &str) -> Result<Vec<ReplayRecord>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {REPLAY_COLUMNS} FROM replays WHERE account_id = ?1 AND is_complete = 1 AND is_pinned = 0 ORDER BY timestamp_utc ASC, created_at ASC, rowid ASC"
            ))
            .map_err(|err| format!("SQLite replay prune prepare failed: {err}"))?;
        let rows = stmt
            .query_map(params![account_id], map_replay_row)
            .map_err(|err| format!("SQLite replay prune query failed: {err}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| format!("SQLite replay prune row failed: {err}"))?);
        }
        Ok(out)
    })
}

fn db_delete_replay(db: &DbPool, replay_id: &str, account_id: &str) -> Result<bool, String> {
    db.with_tx(|tx| {
        let affected = tx
            .execute(
                "DELETE FROM replays WHERE replay_id = ?1 AND account_id = ?2",
                params![replay_id, account_id],
            )
            .map_err(|err| format!("SQLite replay delete failed: {err}"))?;
        Ok(affected > 0)
    })
}

fn db_patch_replay(
    db: &DbPool,
    replay_id: &str,
    friendly_name: Option<&str>,
    pinned: Option<bool>,
) -> Result<Option<ReplayRecord>, String> {
    let current = db_get_replay(db, replay_id)?;
    let Some(record) = current else {
        return Ok(None);
    };
    db.with_tx(|tx| {
        if let Some(name) = friendly_name {
            tx.execute(
                "UPDATE replays SET friendly_name = ?2, updated_at = ?3 WHERE replay_id = ?1",
                params![replay_id, name, Utc::now().timestamp()],
            )
            .map_err(|err| format!("SQLite replay rename failed: {err}"))?;
        }
        if let Some(is_pinned) = pinned {
            tx.execute(
                "UPDATE replays SET is_pinned = ?2, updated_at = ?3 WHERE replay_id = ?1",
                params![replay_id, i64::from(is_pinned), Utc::now().timestamp()],
            )
            .map_err(|err| format!("SQLite replay pin update failed: {err}"))?;
        }
        Ok(())
    })?;
    let _ = record;
    db_get_replay(db, replay_id)
}

async fn prune_account_replays(
    config: &ReplayStoreConfig,
    db: &DbPool,
    account_id: &str,
    keep_replay_id: Option<&str>,
) -> Result<Vec<String>, String> {
    validate_account_segment(account_id)?;
    let (mut count, mut bytes) = db_account_quota_usage(db, account_id)?;
    let candidates = db_prune_candidates(db, account_id)?;
    let mut to_delete: Vec<String> = Vec::new();
    for candidate in candidates {
        let over_count = count > config.max_per_account as u64;
        let over_bytes = bytes > config.max_bytes_per_account;
        if !over_count && !over_bytes {
            break;
        }
        if Some(candidate.replay_id.as_str()) == keep_replay_id {
            continue;
        }
        let size = candidate.file_size_bytes.max(0) as u64;
        to_delete.push(candidate.replay_id.clone());
        count = count.saturating_sub(1);
        bytes = bytes.saturating_sub(size);
    }
    let mut pruned = Vec::new();
    for replay_id in to_delete {
        let removed = db_delete_replay(db, &replay_id, account_id)?;
        if !removed {
            continue;
        }
        if let Ok(dir) = replay_directory(&config.root, account_id, &replay_id) {
            match tokio::fs::symlink_metadata(&dir).await {
                Ok(meta) if meta.file_type().is_dir() => {
                    if let Err(err) = tokio::fs::remove_dir_all(&dir).await {
                        tracing::warn!(
                            "[ProjectR-Backend] Could not remove pruned replay dir {}: {err}",
                            dir.display()
                        );
                    }
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&dir).await;
                }
                Err(_) => {}
            }
        }
        pruned.push(replay_id);
    }
    Ok(pruned)
}

// ---------------------------------------------------------------------------
// JSON shaping
// ---------------------------------------------------------------------------

fn i32_clamped(value: i64) -> i32 {
    value.clamp(0, 1_000_000) as i32
}

fn sanitize_friendly_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 128 {
        return Err("friendlyName must be 1..=128 characters".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("friendlyName may not contain control characters".to_string());
    }
    Ok(trimmed.to_string())
}

fn timestamp_rfc3339(unix_seconds: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix_seconds, 0)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn record_to_json(record: &ReplayRecord) -> Value {
    let timestamp = timestamp_rfc3339(record.timestamp_utc);
    let state_label = if record.is_complete && !record.is_corrupted {
        "Recorded"
    } else if record.is_complete {
        "Error"
    } else {
        "Uploading"
    };
    let mut map = serde_json::Map::new();
    macro_rules! put {
        ($key:expr, $value:expr) => {
            map.insert($key.to_string(), json!($value));
        };
    }
    put!("id", record.replay_id);
    put!("replayId", record.replay_id);
    put!("replay_id", record.replay_id);
    put!("ReplayName", record.replay_id);
    put!("SessionName", record.replay_id);
    put!("sessionId", record.session_id);
    put!("session_id", record.session_id);
    put!("accountId", record.account_id);
    put!("account_id", record.account_id);
    put!("friendlyName", record.friendly_name);
    put!("friendly_name", record.friendly_name);
    put!("FriendlyName", record.friendly_name);
    put!("playlistName", record.playlist_name);
    put!("playlist_name", record.playlist_name);
    put!("PlaylistName", record.playlist_name);
    put!("buildVersion", record.build_version);
    put!("build_version", record.build_version);
    put!("BuildVersion", record.build_version);
    put!("AppName", record.build_version);
    put!("appName", record.build_version);
    put!("app", record.build_version);
    put!("changelist", record.changelist);
    put!("Changelist", record.changelist);
    put!("CL", record.changelist);
    put!("timestampUtc", record.timestamp_utc);
    put!("timestamp_utc", record.timestamp_utc);
    put!("Timestamp", timestamp);
    put!("timestamp", timestamp);
    put!("uploadedAt", timestamp);
    put!("lengthMs", record.length_ms);
    put!("length_ms", record.length_ms);
    put!("DemoTimeInMs", record.length_ms);
    put!("demoTimeInMs", record.length_ms);
    put!("durationMs", record.length_ms);
    put!("fileSizeBytes", record.file_size_bytes);
    put!("file_size_bytes", record.file_size_bytes);
    put!("SizeInBytes", record.file_size_bytes);
    put!("sizeInBytes", record.file_size_bytes);
    put!("playerCount", record.player_count);
    put!("player_count", record.player_count);
    put!("PlayerCount", record.player_count);
    put!("botCount", (record.player_count - 1).max(0));
    put!("eliminations", record.eliminations);
    put!("Eliminations", record.eliminations);
    put!("placement", record.placement);
    put!("Placement", record.placement);
    put!("isCorrupted", record.is_corrupted);
    put!("is_corrupted", record.is_corrupted);
    put!("isComplete", record.is_complete);
    put!("is_complete", record.is_complete);
    put!("isPinned", record.is_pinned);
    put!("is_pinned", record.is_pinned);
    put!("pinned", record.is_pinned);
    put!("shouldKeep", record.is_pinned);
    put!("NumViewers", 0);
    put!("bIsLive", false);
    put!("isLive", false);
    put!("State", state_label);
    Value::Object(map)
}

fn event_marker_count(value: &Value) -> i32 {
    let mut count = 0i32;
    let mut visit = |item: &Value| {
        let Some(object) = item.as_object() else {
            return;
        };
        let marker = ["type", "event", "eventType", "event_type"]
            .iter()
            .find_map(|key| object.get(*key).and_then(value_as_string))
            .unwrap_or_default();
        let lower = marker.to_ascii_lowercase();
        if lower.contains("elim") || lower.contains("kill") || lower == "death" {
            count += 1;
        }
    };
    if let Some(array) = value.as_array() {
        for item in array {
            visit(item);
        }
    } else if let Some(events) = value.get("events").and_then(Value::as_array) {
        for item in events {
            visit(item);
        }
    } else {
        visit(value);
    }
    count
}

async fn infer_event_eliminations(dir: &FsPath) -> i32 {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return 0;
    };
    let mut total = 0i32;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("event.") {
            continue;
        }
        let Ok(file_type) = entry.file_type().await else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        if meta.len() > 2 * 1024 * 1024 {
            continue;
        }
        let Ok(data) = tokio::fs::read(entry.path()).await else {
            continue;
        };
        if let Ok(value) = serde_json::from_slice::<Value>(&data) {
            total = total.saturating_add(event_marker_count(&value));
        } else if let Ok(text) = std::str::from_utf8(&data) {
            let mut parsed = 0i32;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(line) {
                    parsed = parsed.saturating_add(event_marker_count(&value));
                }
            }
            if parsed == 0 && name == "event.elimination" {
                parsed = 1;
            }
            total = total.saturating_add(parsed);
        }
    }
    total
}

fn apply_header_metadata(record: &mut ReplayRecord, data: &[u8]) {
    if data.len() > 1024 * 1024 {
        return;
    }
    let trimmed = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    if trimmed.first() != Some(&b'{') {
        return;
    }
    let Ok(value) = serde_json::from_slice::<Value>(trimmed) else {
        return;
    };
    if let Some(playlist) = body_string(
        &value,
        &["playlistName", "playlist_name", "PlaylistName", "playlist"],
    ) {
        record.playlist_name = playlist;
    }
    if let Some(build) = body_string(
        &value,
        &[
            "buildVersion",
            "build_version",
            "BuildVersion",
            "AppName",
            "app",
        ],
    ) {
        record.build_version = build;
    }
    if let Some(changelist) = body_i64(&value, &["changelist", "Changelist", "CL", "cl"]) {
        record.changelist = changelist;
    }
    if let Some(players) = body_i64(&value, &["playerCount", "player_count", "PlayerCount"]) {
        record.player_count = i32_clamped(players);
    }
    if let Some(length) = body_i64(
        &value,
        &[
            "lengthMs",
            "length_ms",
            "DemoTimeInMs",
            "demoTimeInMs",
            "durationMs",
        ],
    ) {
        record.length_ms = length.max(0);
    }
    if let Some(eliminations) = body_i64(&value, &["eliminations", "Eliminations"]) {
        record.eliminations = i32_clamped(eliminations);
    }
    if let Some(placement) = body_i64(&value, &["placement", "Placement"]) {
        record.placement = i32_clamped(placement);
    }
    if let Some(name) = body_string(
        &value,
        &["friendlyName", "friendly_name", "FriendlyName", "name"],
    ) {
        if record.friendly_name.is_empty() || record.friendly_name == record.replay_id {
            record.friendly_name = name;
        }
    }
    if record.timestamp_utc <= 0 {
        if let Some(ts) = json_lookup(
            &value,
            &["timestampUtc", "timestamp_utc", "Timestamp", "timestamp"],
        )
        .and_then(value_as_string)
        .and_then(|raw| parse_timestamp(&raw))
        {
            record.timestamp_utc = ts;
        }
    }
}

fn default_friendly_name(replay_id: &str, playlist: &str, build: &str) -> String {
    match (playlist.trim().is_empty(), build.trim().is_empty()) {
        (false, false) => format!("{} - {}", playlist.trim(), build.trim()),
        (false, true) => playlist.trim().to_string(),
        (true, false) => build.trim().to_string(),
        (true, true) => replay_id.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Handlers: upload
// ---------------------------------------------------------------------------

pub async fn start_uploading(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    if let Err(response) =
        verify_replay_hmac(&state, &headers, &query, &auth.account_id, &replay_id, None)
    {
        return response;
    }
    let body_json = match parse_body_json(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let db = state.store.db();
    let existing = match db_get_replay(db, &replay_id) {
        Ok(record) => record,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Some(record) = &existing {
        if !auth.admin && record.account_id != auth.account_id {
            return api_error(
                StatusCode::FORBIDDEN,
                "Replay ID already belongs to another account.",
            )
            .into_response();
        }
    }
    let account_id = auth.account_id.clone();
    let playlist = meta_string(
        &query,
        &body_json,
        &["playlistName", "playlist_name", "PlaylistName", "playlist"],
    )
    .unwrap_or_default();
    let build_version = resolve_build_version(&state, &headers, &query, &body_json);
    let friendly_name = meta_string(
        &query,
        &body_json,
        &[
            "friendlyName",
            "friendly_name",
            "FriendlyName",
            "ReplayName",
            "name",
        ],
    )
    .map(|name| {
        sanitize_friendly_name(&name)
            .unwrap_or_else(|_| default_friendly_name(&replay_id, &playlist, &build_version))
    })
    .unwrap_or_else(|| default_friendly_name(&replay_id, &playlist, &build_version));
    let changelist = meta_i64(
        &query,
        &body_json,
        &["changelist", "Changelist", "CL", "cl"],
    )
    .unwrap_or(0);
    let timestamp_utc = meta_string(
        &query,
        &body_json,
        &[
            "timestamp",
            "Timestamp",
            "timestampUtc",
            "timestamp_utc",
            "createdAt",
        ],
    )
    .or_else(|| {
        meta_i64(
            &query,
            &body_json,
            &["timestamp", "Timestamp", "timestampUtc", "timestamp_utc"],
        )
        .map(|n| n.to_string())
    })
    .and_then(|raw| parse_timestamp(&raw))
    .unwrap_or_else(|| Utc::now().timestamp());
    let length_ms = length_ms_from_request(&query, &body_json).unwrap_or(0);
    let player_count = i32_clamped(
        meta_i64(
            &query,
            &body_json,
            &["playerCount", "player_count", "PlayerCount"],
        )
        .unwrap_or(0),
    );
    let eliminations =
        i32_clamped(meta_i64(&query, &body_json, &["eliminations", "Eliminations"]).unwrap_or(0));
    let placement =
        i32_clamped(meta_i64(&query, &body_json, &["placement", "Placement"]).unwrap_or(0));
    let session_id = Uuid::new_v4().to_string();
    let storage_path = format!("{account_id}/{replay_id}");
    if existing.is_some() {
        if let Ok(old_dir) = replay_directory(&config.root, &account_id, &replay_id) {
            match tokio::fs::symlink_metadata(&old_dir).await {
                Ok(meta) if meta.file_type().is_dir() => {
                    let _ = tokio::fs::remove_dir_all(&old_dir).await;
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&old_dir).await;
                }
                Err(_) => {}
            }
        }
    }
    let dir = match prepare_replay_directory(&config, &account_id, &replay_id).await {
        Ok(dir) => dir,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let dir_stats = replay_dir_stats(&dir).await.unwrap_or_default();
    let record = ReplayRecord {
        replay_id: replay_id.clone(),
        account_id: account_id.clone(),
        session_id: session_id.clone(),
        friendly_name,
        playlist_name: playlist.clone(),
        build_version: build_version.clone(),
        changelist,
        timestamp_utc,
        length_ms,
        file_size_bytes: dir_stats.total_bytes as i64,
        player_count,
        eliminations,
        placement,
        is_corrupted: false,
        is_complete: false,
        is_pinned: existing.as_ref().map(|r| r.is_pinned).unwrap_or(false),
        storage_path,
    };
    let now = Utc::now().timestamp();
    if let Err(err) = db_insert_or_reset_replay(db, &record, now) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let pruned = prune_account_replays(&config, db, &account_id, Some(&replay_id))
        .await
        .unwrap_or_default();
    let hmac = replay_upload_hmac(&state, &account_id, &replay_id, &session_id);
    let base_url = project_r_shared::replays::replay_base_url(&state.config);
    let upload_base = format!("{base_url}/{replay_id}");
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sessionId": session_id,
            "sessionID": session_id,
            "session_id": session_id,
            "replayId": replay_id,
            "replay_id": replay_id,
            "accountId": account_id,
            "friendlyName": record.friendly_name,
            "playlistName": record.playlist_name,
            "buildVersion": record.build_version,
            "changelist": record.changelist,
            "timestampUtc": record.timestamp_utc,
            "lengthMs": record.length_ms,
            "playerCount": record.player_count,
            "eliminations": record.eliminations,
            "placement": record.placement,
            "State": "Uploading",
            "state": "Uploading",
            "hmac": hmac,
            "uploadToken": hmac,
            "signature": hmac,
            "uploadBaseUrl": upload_base,
            "uploadUrl": upload_base,
            "uploadUrlTemplate": format!("{upload_base}/file/{{filename}}"),
            "fileUrlTemplate": format!("{upload_base}/file/{{filename}}"),
            "stopUploadingUrl": format!("{upload_base}/stopUploading"),
            "maxFileBytes": config.max_file_bytes,
            "maxReplayBytes": config.max_replay_bytes,
            "maxBytesPerFile": config.max_file_bytes,
            "chunkSize": 1024 * 1024,
            "prunedReplayIds": pruned,
            "friendly_name": record.friendly_name,
            "playlist_name": record.playlist_name,
            "build_version": record.build_version,
        })),
    )
        .into_response()
}

pub async fn upload_file(
    State(state): State<Arc<AppState>>,
    Path((replay_id, filename)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    if let Err(err) = validate_replay_filename(&filename) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let db = state.store.db();
    let mut record = match db_get_replay(db, &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} was not initialized with startUploading."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    if let Err(response) = verify_session(&headers, &query, &record) {
        return response;
    }
    if let Err(response) = verify_replay_hmac(
        &state,
        &headers,
        &query,
        &record.account_id,
        &replay_id,
        Some(&record.session_id),
    ) {
        return response;
    }
    if body.len() as u64 > config.max_file_bytes {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Replay file exceeds {} bytes.", config.max_file_bytes),
        )
        .into_response();
    }
    let dir = match prepare_replay_directory(&config, &record.account_id, &record.replay_id).await {
        Ok(dir) => dir,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let before = replay_dir_stats(&dir).await.unwrap_or_default();
    let existing_len = tokio::fs::metadata(dir.join(&filename))
        .await
        .map(|meta| meta.len())
        .unwrap_or(0);
    let projected = before
        .total_bytes
        .saturating_sub(existing_len)
        .saturating_add(body.len() as u64);
    if projected > config.max_replay_bytes {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Replay exceeds the {} byte per-replay limit.",
                config.max_replay_bytes
            ),
        )
        .into_response();
    }
    if let Err(err) = atomic_write(&dir, &filename, &body).await {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    if filename == "replay.header" {
        apply_header_metadata(&mut record, &body);
    }
    if let Some(ms) = length_ms_from_request(&query, &json!({})) {
        record.length_ms = ms.max(0);
    }
    if let Some(header_ms) =
        header_str(&headers, "x-replay-length-ms").and_then(|v| v.parse::<i64>().ok())
    {
        record.length_ms = header_ms.max(0);
    }
    record.file_size_bytes = replay_dir_stats(&dir)
        .await
        .map(|stats| stats.total_bytes as i64)
        .unwrap_or(record.file_size_bytes);
    if record.timestamp_utc <= 0 {
        record.timestamp_utc = Utc::now().timestamp();
    }
    if let Err(err) = db_update_replay_upload(db, &record, Utc::now().timestamp()) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "replayId": replay_id,
            "replay_id": replay_id,
            "fileName": filename,
            "filename": filename,
            "bytes": body.len(),
            "sizeBytes": body.len(),
            "fileSizeBytes": record.file_size_bytes,
            "lengthMs": record.length_ms,
            "sessionId": record.session_id,
            "playlistName": record.playlist_name,
            "buildVersion": record.build_version,
        })),
    )
        .into_response()
}

pub async fn stop_uploading(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let db = state.store.db();
    let mut record = match db_get_replay(db, &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    if let Err(response) = verify_session(&headers, &query, &record) {
        return response;
    }
    if let Err(response) = verify_replay_hmac(
        &state,
        &headers,
        &query,
        &record.account_id,
        &replay_id,
        Some(&record.session_id),
    ) {
        return response;
    }
    let body_json = match parse_body_json(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let dir = match replay_directory(&config.root, &record.account_id, &record.replay_id) {
        Ok(dir) => dir,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let stats = match replay_dir_stats(&dir).await {
        Ok(stats) => stats,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Some(ms) = length_ms_from_request(&query, &body_json) {
        record.length_ms = ms.max(0);
    }
    if let Some(name) = meta_string(
        &query,
        &body_json,
        &["friendlyName", "friendly_name", "name"],
    ) {
        if let Ok(clean) = sanitize_friendly_name(&name) {
            record.friendly_name = clean;
        }
    }
    if let Some(players) = meta_i64(
        &query,
        &body_json,
        &["playerCount", "player_count", "PlayerCount"],
    ) {
        record.player_count = i32_clamped(players);
    }
    if let Some(placement) = meta_i64(&query, &body_json, &["placement", "Placement"]) {
        record.placement = i32_clamped(placement);
    }
    if let Some(eliminations) = meta_i64(&query, &body_json, &["eliminations", "Eliminations"]) {
        record.eliminations = i32_clamped(eliminations);
    } else if record.eliminations == 0 {
        record.eliminations = infer_event_eliminations(&dir).await;
    }
    let explicit_corrupt = meta_bool(
        &query,
        &body_json,
        &["isCorrupted", "is_corrupted", "corrupted", "corrupt"],
    )
    .unwrap_or(false);
    record.file_size_bytes = stats.total_bytes as i64;
    record.is_corrupted =
        explicit_corrupt || !stats.has_header || !stats.has_stream || stats.total_bytes == 0;
    record.is_complete = true;
    if record.timestamp_utc <= 0 {
        record.timestamp_utc = Utc::now().timestamp();
    }
    if record.friendly_name.trim().is_empty() {
        record.friendly_name = default_friendly_name(
            &record.replay_id,
            &record.playlist_name,
            &record.build_version,
        );
    }
    let now = Utc::now().timestamp();
    if let Err(err) = db_finalize_replay(db, &record, now) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let pruned = prune_account_replays(&config, db, &record.account_id, Some(&record.replay_id))
        .await
        .unwrap_or_else(|err| {
            tracing::warn!("[ProjectR-Backend] Replay quota pruning failed: {err}");
            Vec::new()
        });
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "replayId": record.replay_id,
            "replay_id": record.replay_id,
            "accountId": record.account_id,
            "sessionId": record.session_id,
            "friendlyName": record.friendly_name,
            "playlistName": record.playlist_name,
            "buildVersion": record.build_version,
            "lengthMs": record.length_ms,
            "fileSizeBytes": record.file_size_bytes,
            "playerCount": record.player_count,
            "eliminations": record.eliminations,
            "placement": record.placement,
            "isCorrupted": record.is_corrupted,
            "is_corrupted": record.is_corrupted,
            "isComplete": true,
            "is_complete": true,
            "State": if record.is_corrupted { "Error" } else { "Recorded" },
            "state": if record.is_corrupted { "Error" } else { "Recorded" },
            "prunedReplayIds": pruned,
            "replay": record_to_json(&record),
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// Handlers: listing, metadata and summary
// ---------------------------------------------------------------------------

fn list_include_corrupted(query: &HashMap<String, String>) -> bool {
    query_str(
        query,
        &["includeCorrupted", "include_corrupted", "showCorrupted"],
    )
    .map(|raw| {
        matches!(
            raw.to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
    .unwrap_or(false)
}

fn list_response(
    account_id: &str,
    records: Vec<ReplayRecord>,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
) -> Response {
    let filter_version = query_str(
        query,
        &[
            "buildVersion",
            "build_version",
            "build",
            "networkVersion",
            "network_version",
        ],
    )
    .or_else(|| {
        query_str(query, &["version"])
            .filter(|value| value.contains('.') || value.to_ascii_lowercase().starts_with("ot"))
    })
    .or_else(|| header_str(headers, "x-projectr-build").map(str::to_string));
    let compatibility = query_str(
        query,
        &[
            "compatibility",
            "networkFamily",
            "network_family",
            "eraFamily",
        ],
    )
    .map(|value| value.to_ascii_lowercase());
    let filtered: Vec<ReplayRecord> = records
        .into_iter()
        .filter(|record| {
            if let Some(version) = filter_version.as_deref() {
                if !record.build_version.trim().is_empty()
                    && !replay_versions_compatible(version, &record.build_version)
                {
                    return false;
                }
            }
            if let Some(family) = compatibility.as_deref() {
                if family != "any"
                    && family != "all"
                    && replay_network_family(&record.build_version) != family
                {
                    return false;
                }
            }
            true
        })
        .collect();
    let items: Vec<Value> = filtered.iter().map(record_to_json).collect();
    let count = items.len();
    Json(json!({
        "accountId": account_id,
        "account_id": account_id,
        "replays": items,
        "replayList": items,
        "count": count,
        "total": count,
    }))
    .into_response()
}

fn list_account_for(
    state: &AppState,
    auth: &AuthContext,
    account_id: &str,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
) -> Response {
    if let Err(err) = validate_account_segment(account_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    if !auth.admin && auth.account_id != account_id {
        return api_error(
            StatusCode::FORBIDDEN,
            "Cannot list replays for another account.",
        )
        .into_response();
    }
    let config = ReplayStoreConfig::from_state(state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    match db_list_account_replays(state.store.db(), account_id, list_include_corrupted(query)) {
        Ok(records) => list_response(account_id, records, query, headers),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

pub async fn list_replays_http(
    State(state): State<Arc<AppState>>,
    Query(mut query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let account_id = if auth.admin {
        query
            .get("accountId")
            .or_else(|| query.get("account_id"))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| auth.account_id.clone())
    } else {
        auth.account_id.clone()
    };
    if !auth.admin {
        query.remove("accountId");
        query.remove("account_id");
    }
    list_account_for(&state, &auth, &account_id, &query, &headers)
}

pub async fn list_account_replays(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    // `GET /fortnite/api/game/v2/replays/:account_id` lists an account's
    // replays. When the same path is used with a replay ID (matching the
    // PATCH/DELETE path shape), return that replay's metadata instead.
    if validate_replay_id(&account_id).is_ok() {
        if let Ok(Some(record)) = db_get_replay(state.store.db(), &account_id) {
            if auth.admin || auth.account_id == record.account_id {
                return Json(record_to_json(&record)).into_response();
            }
        }
    }
    list_account_for(&state, &auth, &account_id, &query, &headers)
}

pub async fn cloudstorage_get_replay(
    State(state): State<Arc<AppState>>,
    Path((account_id, replay_id)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    if let Err(err) = validate_account_segment(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    if !auth.admin && auth.account_id != account_id {
        return api_error(
            StatusCode::FORBIDDEN,
            "Cannot inspect another account's replay.",
        )
        .into_response();
    }
    match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) if record.account_id == account_id || auth.admin => {
            Json(record_to_json(&record)).into_response()
        }
        Ok(_) => api_error(
            StatusCode::NOT_FOUND,
            format!("Replay {replay_id} not found."),
        )
        .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

pub async fn get_replay_metadata(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) => {
            if let Err(response) = require_record_owner(&auth, &record) {
                return response;
            }
            Json(record_to_json(&record)).into_response()
        }
        Ok(None) => api_error(
            StatusCode::NOT_FOUND,
            format!("Replay {replay_id} not found."),
        )
        .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

pub async fn replay_summary(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let account_id = query_str(&query, &["accountId", "account_id"]);
    let replay_id = query_str(&query, &["replayId", "replay_id"]);
    if let Some(account) = account_id.as_deref() {
        if let Err(err) = validate_account_segment(account) {
            return api_error(StatusCode::BAD_REQUEST, err).into_response();
        }
    }
    if let Some(replay) = replay_id.as_deref() {
        if let Err(err) = validate_replay_id(replay) {
            return api_error(StatusCode::BAD_REQUEST, err).into_response();
        }
    }
    let limit = query_str(&query, &["limit"])
        .and_then(|raw| raw.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 500);
    let include_corrupted = list_include_corrupted(&query);
    match db_list_all_replays(
        state.store.db(),
        account_id.as_deref(),
        replay_id.as_deref(),
        include_corrupted,
        limit,
    ) {
        Ok(records) => {
            let mut items = Vec::with_capacity(records.len());
            let mut total_bytes: i64 = 0;
            let mut total_eliminations: i64 = 0;
            let mut accounts: Vec<String> = Vec::new();
            for record in &records {
                total_bytes = total_bytes.saturating_add(record.file_size_bytes);
                total_eliminations =
                    total_eliminations.saturating_add(i64::from(record.eliminations));
                if !accounts.contains(&record.account_id) {
                    accounts.push(record.account_id.clone());
                }
                let summary = record.summary();
                items.push(json!({
                    "replayId": record.replay_id,
                    "replay_id": record.replay_id,
                    "accountId": record.account_id,
                    "friendlyName": record.friendly_name,
                    "friendly_name": record.friendly_name,
                    "playlistName": record.playlist_name,
                    "playlist_name": record.playlist_name,
                    "buildVersion": record.build_version,
                    "build_version": record.build_version,
                    "changelist": record.changelist,
                    "timestampUtc": record.timestamp_utc,
                    "Timestamp": timestamp_rfc3339(record.timestamp_utc),
                    "lengthMs": record.length_ms,
                    "fileSizeBytes": record.file_size_bytes,
                    "playerCount": record.player_count,
                    "botCount": summary.bot_count,
                    "eliminations": record.eliminations,
                    "placement": record.placement,
                    "isCorrupted": record.is_corrupted,
                    "isPinned": record.is_pinned,
                    "isComplete": record.is_complete,
                }));
            }
            let count = items.len();
            Json(json!({
                "replays": items,
                "count": count,
                "total": count,
                "totals": {
                    "replays": count,
                    "bytes": total_bytes,
                    "fileSizeBytes": total_bytes,
                    "eliminations": total_eliminations,
                    "accounts": accounts.len(),
                },
                "generatedAt": Utc::now().to_rfc3339(),
            }))
            .into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Handlers: downloading
// ---------------------------------------------------------------------------

fn content_header(headers: &mut HeaderMap, name: &'static str, value: &str) {
    if let Ok(parsed) = HeaderValue::from_str(value) {
        headers.insert(name, parsed);
    }
}

async fn serve_replay_file(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    replay_id: &str,
    filename: &str,
) -> Response {
    if let Err(err) = validate_replay_id(replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    if let Err(err) = validate_replay_filename(filename) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(state, headers, query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let record = match db_get_replay(state.store.db(), replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    if let Err(response) = verify_replay_hmac(
        state,
        headers,
        query,
        &record.account_id,
        replay_id,
        Some(&record.session_id),
    ) {
        return response;
    }
    let path = match resolve_existing_replay_file(
        &config,
        &record.account_id,
        &record.replay_id,
        filename,
    )
    .await
    {
        Ok(path) => path,
        Err(err) => return api_error(StatusCode::NOT_FOUND, err).into_response(),
    };
    let meta = match tokio::fs::metadata(&path).await {
        Ok(meta) => meta,
        Err(_) => {
            return api_error(StatusCode::NOT_FOUND, "Replay file not found.").into_response()
        }
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(err) => {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response()
        }
    };
    let dir = path.parent().unwrap_or_else(|| FsPath::new("."));
    let num_chunks = replay_num_chunks(dir).await;
    let state_label = if record.is_corrupted {
        "Error"
    } else {
        "Recorded"
    };
    let stream = futures_util::stream::unfold(
        (file, vec![0u8; 64 * 1024]),
        |(mut file, mut buf)| async move {
            match file.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    let chunk = Bytes::copy_from_slice(&buf[..n]);
                    Some((Ok::<Bytes, std::io::Error>(chunk), (file, buf)))
                }
                Err(err) => Some((Err(err), (file, buf))),
            }
        },
    );
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = StatusCode::OK;
    let out_headers = response.headers_mut();
    out_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    content_header(out_headers, "Content-Length", &meta.len().to_string());
    content_header(out_headers, "NumChunks", &num_chunks.to_string());
    content_header(out_headers, "Time", &record.length_ms.to_string());
    content_header(out_headers, "State", state_label);
    content_header(out_headers, "MTime1", &meta.len().to_string());
    content_header(out_headers, "MTime2", &meta.len().to_string());
    content_header(out_headers, "X-Replay-Id", &record.replay_id);
    content_header(
        out_headers,
        "X-Replay-Timestamp",
        &record.timestamp_utc.to_string(),
    );
    response
}

pub async fn download_file(
    State(state): State<Arc<AppState>>,
    Path((replay_id, filename)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    serve_replay_file(&state, &headers, &query, &replay_id, &filename).await
}

pub async fn get_event_file(
    State(state): State<Arc<AppState>>,
    Path((replay_id, event_name)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let filename = if event_name.starts_with("event.") {
        event_name
    } else {
        format!("event.{event_name}")
    };
    serve_replay_file(&state, &headers, &query, &replay_id, &filename).await
}

pub async fn list_event_groups(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    let record = match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    let dir = match replay_directory(&config.root, &record.account_id, &record.replay_id) {
        Ok(dir) => dir,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let mut events = Vec::new();
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("event.") {
                continue;
            }
            let size = entry.metadata().await.map(|meta| meta.len()).unwrap_or(0);
            events.push(json!({"name": name, "sizeBytes": size}));
            let group = query_str(&query, &["group"]).unwrap_or_else(|| "default".to_string());
            groups.entry(group).or_default().push(name);
        }
    }
    events.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Json(json!({
        "replayId": replay_id,
        "eventCount": events.len(),
        "events": events,
        "groups": groups,
        "State": if record.is_corrupted { "Error" } else { "Recorded" },
    }))
    .into_response()
}

pub async fn start_downloading(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let record = match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    if !record.is_complete {
        return api_error(
            StatusCode::CONFLICT,
            "Replay upload has not been finalized.",
        )
        .into_response();
    }
    let dir = match replay_directory(&config.root, &record.account_id, &record.replay_id) {
        Ok(dir) => dir,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let num_chunks = replay_num_chunks(&dir).await;
    let viewer_id = Uuid::new_v4().to_string();
    let state_label = if record.is_corrupted {
        "Error"
    } else {
        "Recorded"
    };
    let mut item = record_to_json(&record);
    if let Some(object) = item.as_object_mut() {
        object.insert("State".to_string(), json!(state_label));
        object.insert("state".to_string(), json!(state_label));
        object.insert("NumChunks".to_string(), json!(num_chunks));
        object.insert("numChunks".to_string(), json!(num_chunks));
        object.insert("Time".to_string(), json!(record.length_ms));
        object.insert("time".to_string(), json!(record.length_ms));
        object.insert("ViewerId".to_string(), json!(viewer_id));
        object.insert("viewerId".to_string(), json!(viewer_id));
        object.insert("ViewerName".to_string(), json!(auth.account_id));
        object.insert("viewerName".to_string(), json!(auth.account_id));
    }
    Json(item).into_response()
}

// ---------------------------------------------------------------------------
// Handlers: rename / pin / delete
// ---------------------------------------------------------------------------

pub async fn patch_replay_entry(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let body_json = match parse_body_json(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let friendly_raw = meta_string(
        &query,
        &body_json,
        &["friendlyName", "friendly_name", "FriendlyName", "name"],
    );
    let friendly_name = match friendly_raw {
        Some(raw) => match sanitize_friendly_name(&raw) {
            Ok(clean) => Some(clean),
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
        },
        None => None,
    };
    let pinned = meta_bool(
        &query,
        &body_json,
        &["isPinned", "is_pinned", "pinned", "shouldKeep"],
    );
    if friendly_name.is_none() && pinned.is_none() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Provide friendlyName and/or isPinned.",
        )
        .into_response();
    }
    let record = match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    match db_patch_replay(
        state.store.db(),
        &replay_id,
        friendly_name.as_deref(),
        pinned,
    ) {
        Ok(Some(updated)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "replayId": updated.replay_id,
                "friendlyName": updated.friendly_name,
                "isPinned": updated.is_pinned,
                "replay": record_to_json(&updated),
            })),
        )
            .into_response(),
        Ok(None) => api_error(
            StatusCode::NOT_FOUND,
            format!("Replay {replay_id} not found."),
        )
        .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

pub async fn delete_replay_entry(
    State(state): State<Arc<AppState>>,
    Path(replay_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = validate_replay_id(&replay_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let auth = match authenticate(&state, &headers, &query) {
        Ok(auth) => auth,
        Err(response) => return response,
    };
    let config = ReplayStoreConfig::from_state(&state);
    if let Err(response) = check_rate_limit(&auth.account_id, config.rate_limit_per_minute) {
        return response;
    }
    let record = match db_get_replay(state.store.db(), &replay_id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("Replay {replay_id} not found."),
            )
            .into_response()
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    if let Err(response) = require_record_owner(&auth, &record) {
        return response;
    }
    let deleted = match db_delete_replay(state.store.db(), &record.replay_id, &record.account_id) {
        Ok(deleted) => deleted,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let mut disk_deleted = false;
    if let Ok(dir) = replay_directory(&config.root, &record.account_id, &record.replay_id) {
        match tokio::fs::symlink_metadata(&dir).await {
            Ok(meta) if meta.file_type().is_dir() => match tokio::fs::remove_dir_all(&dir).await {
                Ok(()) => disk_deleted = true,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    tracing::warn!(
                        "[ProjectR-Backend] Failed to delete replay dir {}: {err}",
                        dir.display()
                    );
                }
            },
            Ok(_) => {
                disk_deleted = tokio::fs::remove_file(&dir).await.is_ok();
            }
            Err(_) => {}
        }
    }
    Json(json!({
        "ok": true,
        "deleted": deleted,
        "replayId": record.replay_id,
        "accountId": record.account_id,
        "diskDeleted": disk_deleted,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<crate::RouterState> {
    let upload_routes = Router::new()
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/startUploading",
            post(start_uploading),
        )
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/file/:filename",
            post(upload_file).get(download_file),
        )
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/stopUploading",
            post(stop_uploading),
        )
        .layer(DefaultBodyLimit::max(
            DEFAULT_MAX_REPLAY_FILE_BYTES as usize,
        ));
    let legacy_upload_routes = Router::new()
        .route("/replay/:replay_id/startUploading", post(start_uploading))
        .route(
            "/replay/:replay_id/file/:filename",
            post(upload_file).get(download_file),
        )
        .route("/replay/:replay_id/stopUploading", post(stop_uploading))
        .layer(DefaultBodyLimit::max(
            DEFAULT_MAX_REPLAY_FILE_BYTES as usize,
        ));
    Router::new()
        .route("/fortnite/api/game/v2/replays", get(list_replays_http))
        // Axum requires one parameter name per path position. The GET handler
        // treats this segment as `:account_id` for Career -> Replays listing;
        // PATCH/DELETE treat the same segment as `:replay_id`.
        .route(
            "/fortnite/api/game/v2/replays/:replay_id",
            get(list_account_replays)
                .patch(patch_replay_entry)
                .delete(delete_replay_entry),
        )
        .route(
            "/fortnite/api/game/v2/replays/id/:replay_id",
            get(get_replay_metadata),
        )
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/startDownloading",
            get(start_downloading),
        )
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/event",
            get(list_event_groups),
        )
        .route(
            "/fortnite/api/game/v2/replays/:replay_id/event/:event_name",
            get(get_event_file),
        )
        .route("/fortnite/api/v2/replays", get(list_replays_http))
        .route(
            "/fortnite/api/v2/replays/:replay_id",
            get(list_account_replays),
        )
        .route(
            "/fortnite/api/cloudstorage/user/:account_id/replays",
            get(list_account_replays),
        )
        .route(
            "/fortnite/api/cloudstorage/user/:account_id/replays/:replay_id",
            get(cloudstorage_get_replay),
        )
        .route("/api/projectr/replays/summary", get(replay_summary))
        .route("/api/projectr/mcp/replays", get(replay_summary))
        .route("/api/projectr/mcp/replays/summary", get(replay_summary))
        .route("/replay", get(list_replays_http))
        .route("/replay/:replay_id", get(list_account_replays))
        .route("/replay/id/:replay_id", get(get_replay_metadata))
        .route(
            "/replay/:replay_id/startDownloading",
            get(start_downloading),
        )
        .route("/replay/:replay_id/event", get(list_event_groups))
        .route("/replay/:replay_id/event/:event_name", get(get_event_file))
        .merge(upload_routes)
        .merge(legacy_upload_routes)
}

#[cfg(test)]
mod replay_library_tests {
    use super::*;
    use std::io::Read;
    use std::time::Duration;

    struct EnvRestore(Vec<(String, Option<String>)>);

    impl Drop for EnvRestore {
        fn drop(&mut self) {
            for (key, value) in self.0.drain(..) {
                match value {
                    Some(v) => std::env::set_var(&key, v),
                    None => std::env::remove_var(&key),
                }
            }
        }
    }

    fn set_env(vars: &[(&str, Option<&str>)]) -> EnvRestore {
        let mut saved = Vec::new();
        for (key, value) in vars {
            saved.push(((*key).to_string(), std::env::var(key).ok()));
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
        EnvRestore(saved)
    }

    fn test_state(root: &FsPath) -> Arc<AppState> {
        let db_dir = root.join("db");
        let db_file = db_dir.join("projectr.db");
        let replay_dir = root.join("replays");
        let mut config = project_r_shared::ProjectRConfig::default();
        config.storage.database_dir = db_dir.to_string_lossy().to_string();
        config.storage.database_file = db_file.to_string_lossy().to_string();
        config.replays.directory = replay_dir.to_string_lossy().to_string();
        config.replays.max_per_account = 2;
        config.replays.max_bytes_per_account = 1024 * 1024 * 1024;
        config.replays.max_file_bytes = 1024 * 1024;
        config.replays.max_replay_bytes = 8 * 1024 * 1024;
        config.replays.rate_limit_per_minute = 10_000;
        let store = crate::db::VaultStore::open(&config).expect("open test vault");
        let registry = crate::registry::RegistryStore::open(&config.storage.database_dir)
            .expect("open test registry");
        let social = crate::social::SocialService::new();
        let shield = crate::shield::ShieldRuntime::new(registry.clone());
        let orchestrator = crate::orchestrator::Orchestrator::new(&config);
        let (xmpp_tx, _) = tokio::sync::broadcast::channel::<String>(16);
        let target_device = config.platform.target_device;
        Arc::new(AppState {
            config,
            store,
            xmpp_tx,
            xmpp_hub: crate::xmpp::presence::XmppHub::new(),
            xmpp_access_tokens: Arc::new(std::sync::RwLock::new(HashMap::new())),
            token_owners: Arc::new(std::sync::RwLock::new(HashMap::new())),
            active_build_version: Arc::new(std::sync::RwLock::new("44.10".to_string())),
            remote_launcher: Arc::new(std::sync::RwLock::new(crate::LauncherRemoteState {
                pending_action: None,
                build_version: "44.10".to_string(),
                playlist_id: "Playlist_DefaultSolo".to_string(),
                bot_count: 99,
                inject_gameserver: true,
                session_active: false,
                last_requested_by: None,
                updated_at: Utc::now(),
            })),
            target_device: Arc::new(std::sync::RwLock::new(target_device)),
            lan_host_ip: Arc::new(std::sync::RwLock::new("127.0.0.1".to_string())),
            registry,
            social,
            shield,
            orchestrator,
            bridge_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            companion: crate::companion::CompanionRuntime::new(),
            auto_update: Arc::new(std::sync::RwLock::new(Arc::new(
                project_r_shared::auto_update::AutoUpdateManifest::default(),
            ))),
            catalog_cache: Arc::new(std::sync::RwLock::new(None)),
            console_bridge: Arc::new(crate::console_bridge::ConsoleBridge::new()),
            storefront_lock: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    async fn http(
        method: &'static str,
        url: String,
        token: Option<String>,
        extra_headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    ) -> (u16, Vec<u8>) {
        tokio::task::spawn_blocking(move || {
            let mut req = match method {
                "GET" => ureq::get(&url),
                "POST" => ureq::post(&url),
                "PATCH" => ureq::request("PATCH", &url),
                "DELETE" => ureq::delete(&url),
                other => panic!("unsupported test method {other}"),
            };
            if let Some(token) = token.as_deref() {
                req = req.set("Authorization", &format!("Bearer {token}"));
            }
            if !body.is_empty() {
                req = req.set("Content-Type", "application/json");
            }
            for (name, value) in &extra_headers {
                req = req.set(name, value);
            }
            let result = if method == "GET" {
                req.timeout(Duration::from_secs(10)).call()
            } else {
                req.timeout(Duration::from_secs(10)).send_bytes(&body)
            };
            let (status, mut reader): (u16, Box<dyn Read + Send + Sync + 'static>) = match result {
                Ok(resp) => (resp.status(), resp.into_reader()),
                Err(ureq::Error::Status(code, resp)) => (code, resp.into_reader()),
                Err(err) => panic!("HTTP test request failed: {err}"),
            };
            let mut out = Vec::new();
            let _ = reader.read_to_end(&mut out);
            (status, out)
        })
        .await
        .expect("join HTTP test request")
    }

    fn json_body(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).unwrap_or_else(|err| {
            panic!(
                "invalid JSON response: {err}: {}",
                String::from_utf8_lossy(bytes)
            )
        })
    }

    async fn upload_replay(
        base: &str,
        token: &str,
        replay_id: &str,
        timestamp: i64,
        eliminations: i32,
    ) -> (u16, Vec<u8>) {
        let start = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/startUploading"),
            Some(token.to_string()),
            Vec::new(),
            serde_json::to_vec(&json!({
                "friendlyName": format!("Replay {replay_id}"),
                "playlistName": "Playlist_DefaultSolo",
                "buildVersion": "44.10",
                "changelist": 424242,
                "timestampUtc": timestamp,
                "playerCount": 100,
            }))
            .unwrap(),
        )
        .await;
        if start.0 != 200 {
            return start;
        }
        for (filename, data) in [
            ("replay.header", b"REPLAY-HEADER-BYTES".as_slice()),
            ("checkpoint.0", b"CHECKPOINT-DATA".as_slice()),
            ("stream.0", b"STREAM-CHUNK-ZERO".as_slice()),
        ] {
            let res = http(
                "POST",
                format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/{filename}"),
                Some(token.to_string()),
                Vec::new(),
                data.to_vec(),
            )
            .await;
            if res.0 != 200 {
                return res;
            }
        }
        http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/stopUploading"),
            Some(token.to_string()),
            Vec::new(),
            serde_json::to_vec(&json!({
                "lengthMs": 64_000,
                "placement": 1,
                "eliminations": eliminations,
                "playerCount": 100,
            }))
            .unwrap(),
        )
        .await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn replay_lifecycle_traversal_hmac_and_quota() {
        let root =
            std::env::temp_dir().join(format!("projectr-replay-test-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).expect("create temp test root");
        let replay_root = root.join("replays");
        let replay_root_str = replay_root.to_string_lossy().to_string();
        let _env = set_env(&[
            ("PROJECTR_REPLAY_DIR", Some(replay_root_str.as_str())),
            ("PROJECTR_REPLAYS_DIR", None),
            ("PROJECTR_REPLAY_MAX_PER_ACCOUNT", Some("2")),
            ("PROJECTR_REPLAY_MAX_BYTES_PER_ACCOUNT", Some("1073741824")),
            ("PROJECTR_REPLAY_MAX_FILE_BYTES", Some("1048576")),
            ("PROJECTR_REPLAY_MAX_REPLAY_BYTES", Some("8388608")),
            ("PROJECTR_REPLAY_RATE_LIMIT", Some("10000")),
        ]);
        let state = test_state(&root);
        let (token, _, _) = crate::issue_access_token(&state, "acct_replay").expect("issue token");
        let (other_token, _, _) =
            crate::issue_access_token(&state, "acct_other").expect("issue token");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let addr = listener.local_addr().expect("test address");
        let base = format!("http://{addr}");
        // Build the complete HTTP router so route merges with the legacy
        // `.prdemo` endpoints and every other backend route are validated.
        let app = crate::build_http_router(state.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // Auth and traversal rejection.
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays"),
            None,
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 401);
        for bad_id in ["bad_id", "bad.id", "bad..id", "bad%5Cid", "bad%2Fid"] {
            let (status, _) = http(
                "POST",
                format!("{base}/fortnite/api/game/v2/replays/{bad_id}/startUploading"),
                Some(token.clone()),
                Vec::new(),
                b"{}".to_vec(),
            )
            .await;
            assert!(
                status == 400 || status == 404,
                "bad replay id {bad_id} returned {status}"
            );
        }
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/.hidden"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 400);

        // Hostile HMAC on startUploading is rejected.
        let replay_id = "3f1e2d4c-5b6a-4788-9a0b-1c2d3e4f5a6b";
        let (status, _) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/startUploading"),
            Some(token.clone()),
            vec![("X-ProjectR-Replay-HMAC", "deadbeef".to_string())],
            b"{}".to_vec(),
        )
        .await;
        assert_eq!(status, 401);

        // startUploading with metadata.
        let start_body = serde_json::to_vec(&json!({
            "friendlyName": "Career Launch Replay",
            "playlistName": "Playlist_LateGame",
            "buildVersion": "44.10",
            "changelist": 12345,
            "timestampUtc": 1_700_000_000i64,
            "playerCount": 100,
        }))
        .unwrap();
        let (status, body) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/startUploading"),
            Some(token.clone()),
            Vec::new(),
            start_body,
        )
        .await;
        assert_eq!(
            status,
            200,
            "startUploading: {}",
            String::from_utf8_lossy(&body)
        );
        let start_json = json_body(&body);
        let session_id = start_json["sessionId"]
            .as_str()
            .expect("sessionId")
            .to_string();
        let upload_hmac = start_json["hmac"].as_str().expect("hmac").to_string();
        assert!(start_json["uploadUrlTemplate"].as_str().is_some());

        // Filename traversal and bad HMAC rejection.
        for bad_file in [
            "stream..hidden",
            "other.bin",
            "stream.a%2Fb",
            "replay.header%2F..",
        ] {
            let (status, _) = http(
                "POST",
                format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/{bad_file}"),
                Some(token.clone()),
                Vec::new(),
                b"x".to_vec(),
            )
            .await;
            assert!(
                status == 400 || status == 404,
                "bad filename {bad_file} returned {status}"
            );
        }
        let (status, _) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/replay.header"),
            Some(token.clone()),
            vec![("X-ProjectR-Replay-HMAC", "deadbeef".to_string())],
            b"HEADER".to_vec(),
        )
        .await;
        assert_eq!(status, 401);

        let header_bytes = b"REPLAY-HEADER-BYTES".to_vec();
        let checkpoint_bytes = b"CHECKPOINT-DATA".to_vec();
        let stream0_bytes = b"STREAM-CHUNK-ZERO".to_vec();
        let stream1_bytes = b"STREAM-CHUNK-ONE".to_vec();
        let event_bytes = br#"{"type":"elimination","killer":"Player","victim":"Bot_1"}"#.to_vec();
        for (filename, data) in [
            ("replay.header", header_bytes.clone()),
            ("checkpoint.0", checkpoint_bytes.clone()),
            ("stream.0", stream0_bytes.clone()),
            ("stream.1", stream1_bytes.clone()),
            ("event.elimination", event_bytes.clone()),
        ] {
            let extra = if filename == "stream.1" {
                vec![
                    ("X-ProjectR-Replay-HMAC", upload_hmac.clone()),
                    ("X-ProjectR-Replay-Session", session_id.clone()),
                ]
            } else {
                Vec::new()
            };
            let (status, body) = http(
                "POST",
                format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/{filename}"),
                Some(token.clone()),
                extra,
                data,
            )
            .await;
            assert_eq!(
                status,
                200,
                "upload {filename}: {}",
                String::from_utf8_lossy(&body)
            );
        }
        let (status, _) = http(
            "POST",
            format!(
                "{base}/fortnite/api/game/v2/replays/{replay_id}/file/stream.0?sessionId=wrong"
            ),
            Some(token.clone()),
            Vec::new(),
            b"x".to_vec(),
        )
        .await;
        assert_eq!(status, 409);

        // stopUploading finalizes the record.
        let expected_size = header_bytes.len()
            + checkpoint_bytes.len()
            + stream0_bytes.len()
            + stream1_bytes.len()
            + event_bytes.len();
        let (status, body) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/stopUploading"),
            Some(token.clone()),
            Vec::new(),
            serde_json::to_vec(&json!({
                "lengthMs": 123456,
                "placement": 3,
                "eliminations": 7,
                "playerCount": 100,
            }))
            .unwrap(),
        )
        .await;
        assert_eq!(
            status,
            200,
            "stopUploading: {}",
            String::from_utf8_lossy(&body)
        );
        let stop_json = json_body(&body);
        assert_eq!(stop_json["isCorrupted"], json!(false));
        assert_eq!(stop_json["isComplete"], json!(true));
        assert_eq!(
            stop_json["fileSizeBytes"].as_i64(),
            Some(expected_size as i64)
        );
        assert_eq!(stop_json["eliminations"].as_i64(), Some(7));
        assert_eq!(stop_json["placement"].as_i64(), Some(3));

        // Listing and build compatibility filtering.
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/acct_replay"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200);
        let list_json = json_body(&body);
        let replays = list_json["replays"].as_array().expect("replays array");
        assert_eq!(replays.len(), 1);
        let item = &replays[0];
        assert_eq!(item["replayId"], json!(replay_id));
        assert_eq!(item["FriendlyName"], json!("Career Launch Replay"));
        assert_eq!(item["PlaylistName"], json!("Playlist_LateGame"));
        assert_eq!(item["BuildVersion"], json!("44.10"));
        assert_eq!(item["SizeInBytes"].as_i64(), Some(expected_size as i64));
        assert_eq!(item["DemoTimeInMs"].as_i64(), Some(123456));
        assert_eq!(item["PlayerCount"].as_i64(), Some(100));
        assert_eq!(item["botCount"].as_i64(), Some(99));
        assert_eq!(item["shouldKeep"], json!(false));
        for (query, expect_visible) in [
            ("buildVersion=44.10", true),
            ("buildVersion=12.41", false),
            ("buildVersion=OT1", false),
            ("compatibility=ue5", true),
            ("compatibility=ue4", false),
        ] {
            let (status, body) = http(
                "GET",
                format!("{base}/fortnite/api/game/v2/replays?{query}"),
                Some(token.clone()),
                Vec::new(),
                Vec::new(),
            )
            .await;
            assert_eq!(status, 200);
            let parsed = json_body(&body);
            let count = parsed["replays"].as_array().map(Vec::len).unwrap_or(0);
            assert_eq!(count == 1, expect_visible, "query {query} returned {count}");
        }
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays"),
            Some(token.clone()),
            vec![("X-ProjectR-Build", "12.41".to_string())],
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            json_body(&body)["replays"].as_array().map(Vec::len),
            Some(0)
        );

        // Account isolation.
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/acct_replay"),
            Some(other_token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 403);

        // startDownloading metadata and chunk downloads.
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/startDownloading"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(
            status,
            200,
            "startDownloading: {}",
            String::from_utf8_lossy(&body)
        );
        let dl = json_body(&body);
        assert_eq!(dl["State"], json!("Recorded"));
        assert_eq!(dl["NumChunks"].as_i64(), Some(2));
        assert_eq!(dl["Time"].as_i64(), Some(123456));
        assert!(dl["ViewerId"].as_str().is_some_and(|v| !v.is_empty()));
        for (filename, expected) in [
            ("replay.header", &header_bytes),
            ("checkpoint.0", &checkpoint_bytes),
            ("stream.0", &stream0_bytes),
            ("stream.1", &stream1_bytes),
            ("event.elimination", &event_bytes),
        ] {
            let (status, bytes) = http(
                "GET",
                format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/{filename}"),
                Some(token.clone()),
                Vec::new(),
                Vec::new(),
            )
            .await;
            assert_eq!(status, 200, "download {filename}");
            assert_eq!(&bytes, expected, "downloaded bytes for {filename}");
        }
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/file/stream.99"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}/startDownloading"),
            Some(other_token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 403);

        // PATCH rename + pin, and summary endpoint.
        let (status, body) = http(
            "PATCH",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}"),
            Some(token.clone()),
            Vec::new(),
            br#"{"friendlyName":"Renamed Replay","isPinned":true}"#.to_vec(),
        )
        .await;
        assert_eq!(status, 200, "patch: {}", String::from_utf8_lossy(&body));
        let patched = json_body(&body);
        assert_eq!(patched["friendlyName"], json!("Renamed Replay"));
        assert_eq!(patched["isPinned"], json!(true));
        let (status, _) = http(
            "PATCH",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}"),
            Some(token.clone()),
            Vec::new(),
            br#"{"friendlyName":""}"#.to_vec(),
        )
        .await;
        assert_eq!(status, 400);
        let (status, body) = http(
            "GET",
            format!("{base}/api/projectr/replays/summary?accountId=acct_replay"),
            None,
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "summary: {}", String::from_utf8_lossy(&body));
        let summary = json_body(&body);
        let summary_replays = summary["replays"].as_array().expect("summary replays");
        assert_eq!(summary_replays.len(), 1);
        assert_eq!(summary_replays[0]["friendlyName"], json!("Renamed Replay"));
        assert_eq!(
            summary_replays[0]["playlistName"],
            json!("Playlist_LateGame")
        );
        assert_eq!(summary_replays[0]["botCount"].as_i64(), Some(99));
        assert_eq!(summary_replays[0]["placement"].as_i64(), Some(3));
        assert_eq!(summary_replays[0]["eliminations"].as_i64(), Some(7));
        assert!(summary_replays[0].get("storagePath").is_none());

        // Remove the lifecycle replay so the quota scenario starts clean.
        let (status, _) = http(
            "PATCH",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}"),
            Some(token.clone()),
            Vec::new(),
            br#"{"isPinned":false}"#.to_vec(),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = http(
            "DELETE",
            format!("{base}/fortnite/api/game/v2/replays/{replay_id}"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(
            status,
            200,
            "lifecycle delete: {}",
            String::from_utf8_lossy(&body)
        );
        assert!(json_body(&body)["deleted"].as_bool().unwrap_or(false));
        assert!(!replay_root.join("acct_replay").join(replay_id).exists());

        // Quota pruning keeps pinned + newest, removes oldest unpinned.
        let (status, body) = upload_replay(&base, &token, "quota-1", 1_000, 1).await;
        assert_eq!(status, 200, "quota-1: {}", String::from_utf8_lossy(&body));
        let (status, body) = upload_replay(&base, &token, "quota-2", 2_000, 2).await;
        assert_eq!(status, 200, "quota-2: {}", String::from_utf8_lossy(&body));
        // Three completed replays now exist; pin the oldest before triggering pruning.
        // First pin quota-1 (currently 3 replays over quota 2? quota-2 upload pruned nothing
        // because the lifecycle replay is pinned, so quota-1/quota-2 + pinned = 3).
        let (status, _) = http(
            "PATCH",
            format!("{base}/fortnite/api/game/v2/replays/quota-1"),
            Some(token.clone()),
            Vec::new(),
            br#"{"isPinned":true}"#.to_vec(),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = upload_replay(&base, &token, "quota-3", 3_000, 3).await;
        assert_eq!(status, 200, "quota-3: {}", String::from_utf8_lossy(&body));
        let stop = json_body(&body);
        let pruned = stop["prunedReplayIds"].as_array().expect("pruned ids");
        assert!(
            pruned.iter().any(|v| v == "quota-2"),
            "expected quota-2 to be pruned, got {pruned:?}"
        );
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/quota-1/file/replay.header"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "pinned quota-1 must survive pruning");
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/quota-2/file/replay.header"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 404, "quota-2 row+directory must be deleted");
        assert!(!replay_root.join("acct_replay").join("quota-2").exists());
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/acct_replay"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200);
        let list = json_body(&body);
        let ids: Vec<&str> = list["replays"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["replayId"].as_str())
            .collect();
        assert!(ids.contains(&"quota-1"));
        assert!(ids.contains(&"quota-3"));
        assert!(!ids.contains(&"quota-2"));
        assert!(ids.len() <= 2, "quota count exceeded: {ids:?}");

        // Event-based elimination inference + corrupted marking (raise quota so
        // these extra records are retained for the listing assertions).
        std::env::set_var("PROJECTR_REPLAY_MAX_PER_ACCOUNT", "10");
        let infer_id = "event-infer-replay";
        let (status, _) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{infer_id}/startUploading"),
            Some(token.clone()),
            Vec::new(),
            serde_json::to_vec(&json!({"playlistName":"Playlist_DefaultSolo","buildVersion":"12.41","timestampUtc": 50})).unwrap(),
        )
        .await;
        assert_eq!(status, 200);
        for (filename, data) in [
            ("replay.header", b"H".as_slice()),
            ("stream.0", b"S".as_slice()),
            (
                "event.0",
                br#"[{"type":"elimination"},{"event":"player_eliminated"}]"#.as_slice(),
            ),
        ] {
            let (status, _) = http(
                "POST",
                format!("{base}/fortnite/api/game/v2/replays/{infer_id}/file/{filename}"),
                Some(token.clone()),
                Vec::new(),
                data.to_vec(),
            )
            .await;
            assert_eq!(status, 200);
        }
        let (status, body) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{infer_id}/stopUploading"),
            Some(token.clone()),
            Vec::new(),
            b"{}".to_vec(),
        )
        .await;
        assert_eq!(status, 200);
        let inferred = json_body(&body);
        assert_eq!(inferred["isCorrupted"], json!(false));
        assert_eq!(inferred["eliminations"].as_i64(), Some(2));
        let bad_id = "corrupt-replay";
        let (status, _) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{bad_id}/startUploading"),
            Some(token.clone()),
            Vec::new(),
            serde_json::to_vec(&json!({"buildVersion":"44.10","timestampUtc": 60})).unwrap(),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{bad_id}/file/replay.header"),
            Some(token.clone()),
            Vec::new(),
            b"HEADER-ONLY".to_vec(),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = http(
            "POST",
            format!("{base}/fortnite/api/game/v2/replays/{bad_id}/stopUploading"),
            Some(token.clone()),
            Vec::new(),
            b"{}".to_vec(),
        )
        .await;
        assert_eq!(status, 200);
        let corrupt = json_body(&body);
        assert_eq!(corrupt["isCorrupted"], json!(true));
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/acct_replay"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200);
        let default_ids: Vec<String> = json_body(&body)["replays"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["replayId"].as_str().map(str::to_string))
            .collect();
        assert!(!default_ids.contains(&bad_id.to_string()));
        let (status, body) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/acct_replay?includeCorrupted=true"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200);
        let all_ids: Vec<String> = json_body(&body)["replays"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["replayId"].as_str().map(str::to_string))
            .collect();
        assert!(all_ids.contains(&bad_id.to_string()));

        // DELETE removes SQLite row and disk directory; other accounts cannot delete.
        let (status, _) = http(
            "DELETE",
            format!("{base}/fortnite/api/game/v2/replays/quota-3"),
            Some(other_token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 403);
        let (status, body) = http(
            "DELETE",
            format!("{base}/fortnite/api/game/v2/replays/quota-3"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "delete: {}", String::from_utf8_lossy(&body));
        assert_eq!(json_body(&body)["deleted"], json!(true));
        assert!(!replay_root.join("acct_replay").join("quota-3").exists());
        let (status, _) = http(
            "GET",
            format!("{base}/fortnite/api/game/v2/replays/quota-3/file/replay.header"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = http(
            "DELETE",
            format!("{base}/fortnite/api/game/v2/replays/quota-3"),
            Some(token.clone()),
            Vec::new(),
            Vec::new(),
        )
        .await;
        assert_eq!(status, 404);

        server.abort();
        let _ = std::fs::remove_dir_all(&root);
    }
}
