//! Console command bridge.
//!
//! Local tools (portal, launcher, scripts) queue a console or sandbox command.
//! `ProjectR_Hook.dll` polls `/api/projectr/console/next`, calls
//! `ProjectR_GS_ApplyHostCommand` in the game process, and posts the result to
//! `/api/projectr/console/result`. All state is memory-only and loopback-facing.

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::AppState;

const MAX_COMMAND_LEN: usize = 512;
const MAX_SOURCE_LEN: usize = 40;
const MAX_MESSAGE_LEN: usize = 500;
const MAX_RECORDS: usize = 200;
const MAX_PENDING: usize = 100;
const DISPATCH_TIMEOUT_SECS: i64 = 12;
const HOOK_FRESH_SECS: i64 = 6;

/// First tokens accepted by the C++ `Sandbox` and `GameModeManager`.
const SANDBOX_COMMANDS: &[&str] = &[
    "giveweapon",
    "listassets",
    "modweapon",
    "spawnbot",
    "spawnboss",
    "hirenpc",
    "spawnsidekick",
    "givewingsuit",
    "toggleglide",
    "spawnrebootvan",
    "spawnvehicle",
    "giveselfrevive",
    "god",
    "infammo",
    "instantreload",
    "setgravity",
    "timescale",
    "skiptostorm",
    "botsfreeze",
    "cheatscript",
    "script",
    "ping",
    "squadping",
];

/// Host commands routed through `GameServerNet::OnHostCommand`.
const HOST_COMMANDS: &[&str] = &[
    "start", "end", "kick", "reboot", "spectate", "event", "storm", "gravity", "bots", "give",
];

/// First-token list for help text and validation messages.
pub fn allowed_commands() -> Vec<&'static str> {
    let mut all = HOST_COMMANDS.to_vec();
    all.extend_from_slice(SANDBOX_COMMANDS);
    all.sort_unstable();
    all.dedup();
    all
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn rfc3339(unix: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| Utc::now().to_rfc3339())
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

/// Validate one command line. Newlines and control characters are rejected so
/// one queued command is always one line.
pub fn validate_command(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("Enter a console command.".to_string());
    }
    if text.len() > MAX_COMMAND_LEN {
        return Err(format!(
            "Command is too long. Use {MAX_COMMAND_LEN} characters or fewer."
        ));
    }
    if text.chars().any(|c| c.is_control()) {
        return Err("Command must be one line with no control characters.".to_string());
    }
    let first = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('!')
        .to_ascii_lowercase();
    if first.is_empty() {
        return Err("Enter a console command.".to_string());
    }
    if !SANDBOX_COMMANDS.contains(&first.as_str()) && !HOST_COMMANDS.contains(&first.as_str()) {
        return Err(format!(
            "Unknown command '{first}'. Allowed: {}.",
            allowed_commands().join(", ")
        ));
    }
    Ok(text.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleRecord {
    pub id: String,
    pub seq: u64,
    pub command: String,
    pub source: String,
    pub status: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatched_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip, default)]
    dispatched_unix: Option<i64>,
}

#[derive(Default)]
struct Inner {
    records: Vec<ConsoleRecord>,
    next_seq: u64,
}

pub struct ConsoleBridge {
    inner: Mutex<Inner>,
    last_poll_unix: AtomicI64,
}

impl Default for ConsoleBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleBridge {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            last_poll_unix: AtomicI64::new(0),
        }
    }

    pub fn enqueue(
        &self,
        raw_command: &str,
        raw_source: Option<&str>,
    ) -> Result<ConsoleRecord, (StatusCode, String)> {
        let command = validate_command(raw_command).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        let source = raw_source
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| truncate_chars(s, MAX_SOURCE_LEN))
            .unwrap_or_else(|| "api".to_string());
        let mut inner = self.inner.lock().map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Console bridge lock failed.".to_string(),
            )
        })?;
        let pending = inner
            .records
            .iter()
            .filter(|r| r.status == "queued" || r.status == "dispatched")
            .count();
        if pending >= MAX_PENDING {
            return Err((
                StatusCode::TOO_MANY_REQUESTS,
                format!("Console queue is full ({MAX_PENDING} pending commands). Wait for the game to process them."),
            ));
        }
        if inner.records.len() >= MAX_RECORDS {
            if let Some(pos) = inner
                .records
                .iter()
                .position(|r| r.status == "done" || r.status == "error")
            {
                inner.records.remove(pos);
            } else {
                return Err((
                    StatusCode::TOO_MANY_REQUESTS,
                    "Console history is full. Wait for pending commands to finish.".to_string(),
                ));
            }
        }
        inner.next_seq += 1;
        let record = ConsoleRecord {
            id: Uuid::new_v4().to_string(),
            seq: inner.next_seq,
            command,
            source,
            status: "queued".to_string(),
            created_at: Utc::now().to_rfc3339(),
            dispatched_at: None,
            completed_at: None,
            ok: None,
            message: None,
            dispatched_unix: None,
        };
        inner.records.push(record.clone());
        Ok(record)
    }

    /// Claim the next queued command for the hook. Marks a stale dispatch as
    /// queued again so a closed game or restarted hook does not lose commands.
    pub fn next(&self) -> Option<ConsoleRecord> {
        let now = now_unix();
        self.last_poll_unix.store(now, Ordering::SeqCst);
        let mut inner = self.inner.lock().ok()?;
        let mut found: Option<usize> = None;
        for (index, record) in inner.records.iter_mut().enumerate() {
            if record.status == "dispatched" {
                let dispatched_at = record.dispatched_unix.unwrap_or(0);
                if now.saturating_sub(dispatched_at) > DISPATCH_TIMEOUT_SECS {
                    record.status = "queued".to_string();
                    record.dispatched_at = None;
                    record.dispatched_unix = None;
                }
            }
            if found.is_none() && record.status == "queued" {
                found = Some(index);
            }
        }
        let index = found?;
        let record = inner.records.get_mut(index)?;
        record.status = "dispatched".to_string();
        record.dispatched_at = Some(Utc::now().to_rfc3339());
        record.dispatched_unix = Some(now);
        Some(record.clone())
    }

    pub fn complete(
        &self,
        id: &str,
        ok: bool,
        message: Option<&str>,
    ) -> Result<ConsoleRecord, (StatusCode, String)> {
        let mut inner = self.inner.lock().map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Console bridge lock failed.".to_string(),
            )
        })?;
        let Some(record) = inner.records.iter_mut().find(|r| r.id == id) else {
            return Err((
                StatusCode::NOT_FOUND,
                format!("Console command {id} was not found."),
            ));
        };
        record.status = if ok {
            "done".to_string()
        } else {
            "error".to_string()
        };
        record.ok = Some(ok);
        record.message = Some(
            message
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(|m| truncate_chars(m, MAX_MESSAGE_LEN))
                .unwrap_or_else(|| {
                    if ok {
                        "Applied in game.".to_string()
                    } else {
                        "The game server rejected the command.".to_string()
                    }
                }),
        );
        record.completed_at = Some(Utc::now().to_rfc3339());
        record.dispatched_unix = None;
        Ok(record.clone())
    }

    pub fn hook_connected(&self) -> bool {
        let last = self.last_poll_unix.load(Ordering::SeqCst);
        last > 0 && now_unix().saturating_sub(last) <= HOOK_FRESH_SECS
    }

    pub fn last_poll_at(&self) -> Option<String> {
        let last = self.last_poll_unix.load(Ordering::SeqCst);
        (last > 0).then(|| rfc3339(last))
    }

    /// Newest records first, capped by `limit`.
    pub fn history(&self, limit: usize) -> (Vec<ConsoleRecord>, usize) {
        let limit = limit.clamp(1, MAX_RECORDS);
        let Ok(inner) = self.inner.lock() else {
            return (Vec::new(), 0);
        };
        let queued = inner
            .records
            .iter()
            .filter(|r| r.status == "queued" || r.status == "dispatched")
            .count();
        let mut records: Vec<ConsoleRecord> =
            inner.records.iter().rev().take(limit).cloned().collect();
        records.shrink_to_fit();
        (records, queued)
    }
}

fn parse_body(body: &Bytes) -> Result<serde_json::Value, (StatusCode, String)> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(body)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid JSON body: {e}")))
}

/// `POST /api/projectr/console/command` — queue a command for the hook.
/// Body: `{ "command": "spawnboss Boss_Titan", "source": "portal" }`.
pub async fn post_command(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = match parse_body(&body) {
        Ok(value) => value,
        Err((status, msg)) => return (status, Json(json!({ "error": msg }))).into_response(),
    };
    let command = payload
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let source = payload.get("source").and_then(|v| v.as_str());
    match state.console_bridge.enqueue(command, source) {
        Ok(record) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "record": record,
                "hookConnected": state.console_bridge.hook_connected(),
            })),
        )
            .into_response(),
        Err((status, msg)) => (status, Json(json!({ "error": msg }))).into_response(),
    }
}

/// `GET /api/projectr/console/next` — hook poll. Returns one claimed command,
/// or HTTP 204 when the queue is empty.
pub async fn get_next(State(state): State<Arc<AppState>>) -> Response {
    match state.console_bridge.next() {
        Some(record) => (StatusCode::OK, Json(json!({ "command": record }))).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

/// `POST /api/projectr/console/result` — hook reports a command result.
/// Body: `{ "id": "...", "ok": true, "message": "..." }`.
pub async fn post_result(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = match parse_body(&body) {
        Ok(value) => value,
        Err((status, msg)) => return (status, Json(json!({ "error": msg }))).into_response(),
    };
    let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing command id." })),
        )
            .into_response();
    }
    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let message = payload.get("message").and_then(|v| v.as_str());
    match state.console_bridge.complete(id, ok, message) {
        Ok(record) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "record": record })),
        )
            .into_response(),
        Err((status, msg)) => (status, Json(json!({ "error": msg }))).into_response(),
    }
}

/// `GET /api/projectr/console/history?limit=40` — recent commands, newest first.
pub async fn get_history(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
) -> Response {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(40);
    let all = params
        .get("all")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    if all {
        let (mut records, queued) = state.console_bridge.history(MAX_RECORDS);
        records.reverse();
        return Json(json!({
            "ok": true,
            "pending": queued,
            "hookConnected": state.console_bridge.hook_connected(),
            "lastPollAt": state.console_bridge.last_poll_at(),
            "allowed": allowed_commands(),
            "records": records,
        }))
        .into_response();
    }
    let (records, queued) = state.console_bridge.history(limit);
    Json(json!({
        "ok": true,
        "pending": queued,
        "hookConnected": state.console_bridge.hook_connected(),
        "lastPollAt": state.console_bridge.last_poll_at(),
        "allowed": allowed_commands(),
        "records": records,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_commands_and_rejects_bad_input() {
        assert_eq!(
            validate_command("  giveweapon WID_Assault_Auto_Athena_SR 1 ").unwrap(),
            "giveweapon WID_Assault_Auto_Athena_SR 1"
        );
        assert_eq!(validate_command("!god").unwrap(), "!god");
        assert_eq!(
            validate_command("cheatscript god; infammo").unwrap(),
            "cheatscript god; infammo"
        );
        assert!(validate_command("").is_err());
        assert!(validate_command("dropdatabase").is_err());
        assert!(validate_command("god\ninfammo").is_err());
        assert!(validate_command(&format!("god {}", "x".repeat(600))).is_err());
        assert!(allowed_commands().contains(&"spawnboss"));
        assert!(allowed_commands().contains(&"start"));
    }

    #[test]
    fn queue_claim_complete_lifecycle() {
        let bridge = ConsoleBridge::new();
        assert!(!bridge.hook_connected());
        let queued = bridge
            .enqueue("spawnboss Boss_Titan", Some("portal"))
            .unwrap();
        assert_eq!(queued.status, "queued");
        assert_eq!(queued.source, "portal");

        let claimed = bridge.next().expect("one queued command");
        assert_eq!(claimed.id, queued.id);
        assert_eq!(claimed.status, "dispatched");
        assert!(bridge.hook_connected());
        assert!(
            bridge.next().is_none(),
            "a claimed command is not returned twice"
        );

        let done = bridge
            .complete(&queued.id, true, Some("Spawned Boss_Titan"))
            .unwrap();
        assert_eq!(done.status, "done");
        assert_eq!(done.ok, Some(true));
        let (history, pending) = bridge.history(10);
        assert_eq!(pending, 0);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].message.as_deref(), Some("Spawned Boss_Titan"));

        let failed = bridge.enqueue("god", None).unwrap();
        let claimed = bridge.next().unwrap();
        bridge.complete(&failed.id, false, None).unwrap();
        assert_eq!(claimed.command, "god");
        let (history, _) = bridge.history(10);
        assert_eq!(history[0].status, "error");
        assert_eq!(history[0].source, "api");
    }

    #[test]
    fn rejects_unknown_completion_and_enforces_pending_cap() {
        let bridge = ConsoleBridge::new();
        assert_eq!(
            bridge.complete("missing", true, None).unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        for _ in 0..MAX_PENDING {
            bridge.enqueue("ping", None).unwrap();
        }
        let err = bridge.enqueue("ping", None).unwrap_err();
        assert_eq!(err.0, StatusCode::TOO_MANY_REQUESTS);
    }
}
