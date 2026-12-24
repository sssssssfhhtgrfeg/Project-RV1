#![allow(dead_code)]

//! Active-chapter game server manager.
//!
//! The community only runs ONE chapter finale at a time. This module resolves
//! the live build + matching `ProjectR_GS_vXX_YY.dll`, gates client/matchmaking
//! requests against the live build, and spawns/monitors at most one active
//! chapter game server process. A season advance stops the old process; the
//! next request spawns the new chapter's DLL.

use crate::db::DbPool;
use crate::season_timeline::{
    chapter_timing, effective_build_version, effective_dll_name, gate_client_build,
    load_server_state, CommunityServerState,
};
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use project_r_shared::ProjectRConfig;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveLaunchPlan {
    pub chapter_code: String,
    pub chapter: u32,
    pub build_version: String,
    pub gameserver_dll: String,
    pub dll_path: String,
    pub executable: String,
    pub playlist: String,
    pub udp_port: u16,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub chapter_started_at: String,
    pub chapter_ends_at: String,
    pub days_remaining: i64,
    pub next_chapter_build: String,
    pub countdown_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveProcessRecord {
    pub chapter_code: String,
    pub chapter: u32,
    pub build_version: String,
    pub gameserver_dll: String,
    pub dll_path: String,
    pub executable: String,
    pub playlist: String,
    pub udp_port: u16,
    pub pid: u32,
    pub started_at: String,
}

struct ManagedActiveProcess {
    child: Child,
    record: ActiveProcessRecord,
}

fn active_process_slot() -> &'static Mutex<Option<ManagedActiveProcess>> {
    static SLOT: OnceLock<Mutex<Option<ManagedActiveProcess>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Directories searched for the active chapter's game server DLL.
pub fn dll_search_dirs(config: &ProjectRConfig) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = std::env::var("PROJECTR_GS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            dirs.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            dirs.push(parent.join("gameserver"));
            dirs.push(parent.join("bin"));
        }
    }
    if let Some(parent) = Path::new(&config.launcher.gameserver_dll).parent() {
        if !parent.as_os_str().is_empty() {
            dirs.push(parent.to_path_buf());
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    dirs.push(cwd.clone());
    dirs.push(cwd.join("dist"));
    dirs.push(cwd.join("bin"));
    dirs.push(cwd.join("gameserver"));
    dirs.push(cwd.join("project-r-gameserver"));
    dirs.push(cwd.join("project-r-gameserver/x64/Release"));
    dirs.push(cwd.join("project-r-gameserver/x64/Debug"));
    dirs.push(cwd.join("target/release"));
    dirs.push(cwd.join("target/debug"));
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Resolve the DLL path for the active chapter, preferring a real file in the
/// search directories and falling back to `<cwd>/<dll_name>` for diagnostics.
pub fn resolve_dll_path(config: &ProjectRConfig, dll_name: &str) -> PathBuf {
    let clean = Path::new(dll_name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("ProjectR_GS_v10_40.dll");
    for dir in dll_search_dirs(config) {
        let candidate = dir.join(clean);
        if candidate.is_file() {
            return candidate;
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(clean)
}

/// Build the launch plan for the currently active chapter finale.
pub fn resolve_active_plan(
    db: &DbPool,
    config: &ProjectRConfig,
    udp_port: u16,
    playlist: &str,
) -> Result<(CommunityServerState, ActiveLaunchPlan), String> {
    let state = load_server_state(db)?;
    let timing = chapter_timing(&state);
    let build_version = effective_build_version(&state);
    let dll_name = effective_dll_name(&state);
    let dll_path = resolve_dll_path(config, &dll_name);
    let executable = config.launcher.game_executable.clone();
    let port = if udp_port == 0 {
        config.network.gameserver_udp_port
    } else {
        udp_port
    };
    let mut args: Vec<String> = config.orchestrator.headless_args.clone();
    args.push("-ProjectRServer".to_string());
    args.push(format!("-Port={port}"));
    args.push(format!("-Playlist={playlist}"));
    args.push(format!("-ProjectRBuild={build_version}"));
    args.push(format!("-ProjectRGsDll={dll_name}"));
    let env = vec![
        ("PROJECTR_ACTIVE_BUILD".to_string(), build_version.clone()),
        (
            "PROJECTR_ACTIVE_CHAPTER".to_string(),
            state.active_chapter_code.clone(),
        ),
        (
            "PROJECTR_GS_DLL".to_string(),
            dll_path.to_string_lossy().to_string(),
        ),
        ("PROJECTR_GS_DLL_NAME".to_string(), dll_name.clone()),
        (
            "PROJECTR_GAMESERVER_DLL".to_string(),
            dll_path.to_string_lossy().to_string(),
        ),
        ("PROJECTR_PLAYLIST".to_string(), playlist.to_string()),
        ("PROJECTR_UDP_PORT".to_string(), port.to_string()),
        (
            "PROJECTR_CHAPTER_STARTED_AT".to_string(),
            timing.chapter_started_at.clone(),
        ),
        (
            "PROJECTR_CHAPTER_ENDS_AT".to_string(),
            timing.chapter_ends_at.clone(),
        ),
        (
            "PROJECTR_NEXT_CHAPTER_BUILD".to_string(),
            timing.next_chapter_build.clone(),
        ),
        (
            "PROJECTR_DAYS_REMAINING".to_string(),
            timing.days_remaining.to_string(),
        ),
    ];
    let plan = ActiveLaunchPlan {
        chapter_code: state.active_chapter_code.clone(),
        chapter: state.active_chapter,
        build_version,
        gameserver_dll: dll_name,
        dll_path: dll_path.to_string_lossy().to_string(),
        executable,
        playlist: playlist.to_string(),
        udp_port: port,
        args,
        env,
        chapter_started_at: timing.chapter_started_at,
        chapter_ends_at: timing.chapter_ends_at,
        days_remaining: timing.days_remaining,
        next_chapter_build: timing.next_chapter_build,
        countdown_label: timing.countdown_label,
    };
    Ok((state, plan))
}

/// Return the active launch plan as JSON.
pub fn plan_json(db: &DbPool, config: &ProjectRConfig, playlist: &str) -> Result<Value, String> {
    let (state, plan) =
        resolve_active_plan(db, config, config.network.gameserver_udp_port, playlist)?;
    Ok(json!({
        "ok": true,
        "activeOnly": true,
        "state": state,
        "plan": plan,
        "dllExists": Path::new(&plan.dll_path).is_file(),
        "chapterStartedAt": plan.chapter_started_at,
        "chapterEndsAt": plan.chapter_ends_at,
        "daysRemaining": plan.days_remaining,
        "days_remaining": plan.days_remaining,
        "nextChapterBuild": plan.next_chapter_build,
        "next_chapter_build": plan.next_chapter_build,
        "countdownLabel": plan.countdown_label,
    }))
}

/// Gate a login/matchmaking build against the active chapter and return the
/// live plan when accepted.
pub fn gate_and_plan(
    db: &DbPool,
    config: &ProjectRConfig,
    requested_build: Option<&str>,
    playlist: &str,
) -> Result<ActiveLaunchPlan, crate::season_timeline::BuildGateError> {
    let (_, live_build) = gate_client_build(db, requested_build)?;
    let (_, mut plan) =
        resolve_active_plan(db, config, config.network.gameserver_udp_port, playlist).map_err(
            |err| crate::season_timeline::BuildGateError {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                code: "GS_PLAN_UNAVAILABLE",
                message: format!("Active game server plan is unavailable: {err}"),
                active_chapter_code: "CH1".to_string(),
                live_build_version: "10.40".to_string(),
                gameserver_dll: "ProjectR_GS_v10_40.dll".to_string(),
            },
        )?;
    // CH7+ accepts future builds on the open-ended finale; keep the plan's DLL
    // and live build label authoritative while exposing the accepted build.
    if plan.build_version != live_build && !live_build.trim().is_empty() {
        plan.build_version = live_build;
    }
    Ok(plan)
}

/// Snapshot the currently spawned active chapter process, pruning exited ones.
pub fn active_process() -> Option<ActiveProcessRecord> {
    let mut guard = active_process_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let exited = guard
        .as_mut()
        .and_then(|managed| managed.child.try_wait().ok().flatten())
        .is_some();
    if exited {
        *guard = None;
        return None;
    }
    guard.as_ref().map(|managed| managed.record.clone())
}

/// Stop the active chapter process (used by season advance and shutdown).
pub fn stop_active_game_server() -> Option<ActiveProcessRecord> {
    let mut guard = active_process_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut managed = guard.take()?;
    let _ = managed.child.kill();
    let _ = managed.child.wait();
    Some(managed.record)
}

/// Stop the running process when the chapter/build no longer matches the live
/// `server_state`. Returns the stopped process record when one was stopped.
pub fn stop_active_if_mismatch(db: &DbPool) -> Result<Option<ActiveProcessRecord>, String> {
    let state = load_server_state(db)?;
    let build = effective_build_version(&state);
    let dll = effective_dll_name(&state);
    let mut guard = active_process_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mismatch = guard
        .as_ref()
        .map(|managed| {
            managed.record.chapter_code != state.active_chapter_code
                || managed.record.build_version != build
                || managed.record.gameserver_dll != dll
        })
        .unwrap_or(false);
    if !mismatch {
        let exited = guard
            .as_mut()
            .and_then(|managed| managed.child.try_wait().ok().flatten())
            .is_some();
        if exited {
            *guard = None;
        }
        return Ok(None);
    }
    let Some(mut managed) = guard.take() else {
        return Ok(None);
    };
    let _ = managed.child.kill();
    let _ = managed.child.wait();
    Ok(Some(managed.record))
}

/// Spawn the active chapter's game server process. Only the active chapter is
/// accepted; there is never more than one managed active process.
pub fn spawn_active_game_server(
    db: &DbPool,
    config: &ProjectRConfig,
    udp_port: u16,
    playlist: &str,
) -> Result<ActiveProcessRecord, String> {
    let (state, plan) = resolve_active_plan(db, config, udp_port, playlist)?;
    let mut guard = active_process_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(managed) = guard.as_mut() {
        let exited = managed.child.try_wait().ok().flatten().is_some();
        if !exited {
            if managed.record.chapter_code == plan.chapter_code
                && managed.record.build_version == plan.build_version
                && managed.record.gameserver_dll == plan.gameserver_dll
            {
                return Ok(managed.record.clone());
            }
            return Err(format!(
                "Active game server {} (v{}) is already running; advance the season or stop it before starting v{} ({}).",
                managed.record.chapter_code,
                managed.record.build_version,
                plan.build_version,
                plan.gameserver_dll
            ));
        }
        *guard = None;
    }
    let mut command = Command::new(&plan.executable);
    command
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, value) in &plan.env {
        command.env(key, value);
    }
    let child = command.spawn().map_err(|err| {
        format!(
            "spawn active {} server {}: {err}",
            plan.chapter_code, plan.executable
        )
    })?;
    let record = ActiveProcessRecord {
        chapter_code: plan.chapter_code,
        chapter: state.active_chapter,
        build_version: plan.build_version,
        gameserver_dll: plan.gameserver_dll,
        dll_path: plan.dll_path,
        executable: plan.executable,
        playlist: plan.playlist,
        udp_port: plan.udp_port,
        pid: child.id(),
        started_at: Utc::now().to_rfc3339(),
    };
    *guard = Some(ManagedActiveProcess {
        child,
        record: record.clone(),
    });
    Ok(record)
}

/// Spawn (or reuse) the orchestrator server for a match using ONLY the active
/// chapter finale build + DLL overrides.
pub fn spawn_active_for_match(
    state: &AppState,
    key: &str,
    match_id: &str,
    playlist: &str,
    preferred_port: u16,
) -> Result<crate::orchestrator::ServerView, String> {
    let (_, plan) = resolve_active_plan(state.store.db(), &state.config, preferred_port, playlist)?;
    let extra_args = vec![
        format!("-ProjectRBuild={}", plan.build_version),
        format!("-ProjectRGsDll={}", plan.gameserver_dll),
    ];
    let extra_env: Vec<(String, String)> = plan
        .env
        .iter()
        .filter(|(key, _)| {
            key.starts_with("PROJECTR_ACTIVE_")
                || key.starts_with("PROJECTR_GS_")
                || key == "PROJECTR_GAMESERVER_DLL"
        })
        .cloned()
        .collect();
    Ok(state.orchestrator.spawn_for_match_with_plan(
        key,
        match_id,
        playlist,
        preferred_port,
        &extra_args,
        &extra_env,
    ))
}

// ---------------------------------------------------------------------------
// HTTP routes
// ---------------------------------------------------------------------------

/// `GET /api/projectr/gs/active` — live active chapter plan + process.
pub async fn http_active(
    State(state): State<std::sync::Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let playlist = query
        .get("playlist")
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Playlist_DefaultSolo");
    match plan_json(state.store.db(), &state.config, playlist) {
        Ok(mut body) => {
            body["process"] = json!(active_process());
            (StatusCode::OK, Json(body)).into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `POST /api/projectr/gs/check-build` — gate a requested build.
pub async fn http_check_build(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let value: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    let requested = value
        .get("buildVersion")
        .or_else(|| value.get("build_version"))
        .or_else(|| value.get("build"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            headers
                .get("x-projectr-build")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        });
    let playlist = value
        .get("playlist")
        .or_else(|| value.get("playlistId"))
        .and_then(Value::as_str)
        .unwrap_or("Playlist_DefaultSolo");
    match gate_and_plan(
        state.store.db(),
        &state.config,
        requested.as_deref(),
        playlist,
    ) {
        Ok(plan) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accepted": true,
                "humanOnly": false,
                "plan": plan,
            })),
        )
            .into_response(),
        Err(gate) => (gate.status, Json(gate.json())).into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpawnActiveRequest {
    #[serde(default)]
    udp_port: u16,
    #[serde(default)]
    playlist: Option<String>,
    #[serde(default, alias = "build_version")]
    build_version: Option<String>,
}

/// `POST /api/projectr/gs/spawn-active` — admin-only active chapter spawn.
pub async fn http_spawn_active(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = admin_gate(&state, &headers) {
        return resp;
    }
    let req: SpawnActiveRequest = if body.is_empty() {
        SpawnActiveRequest {
            udp_port: 0,
            playlist: None,
            build_version: None,
        }
    } else {
        match serde_json::from_slice(&body) {
            Ok(req) => req,
            Err(err) => {
                return api_error(StatusCode::BAD_REQUEST, format!("Invalid body: {err}"))
                    .into_response()
            }
        }
    };
    if let Some(requested) = req.build_version.as_deref() {
        if let Err(gate) = gate_client_build(state.store.db(), Some(requested)) {
            return (gate.status, Json(gate.json())).into_response();
        }
    }
    let playlist = req.playlist.as_deref().unwrap_or("Playlist_DefaultSolo");
    match spawn_active_game_server(state.store.db(), &state.config, req.udp_port, playlist) {
        Ok(record) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "activeOnly": true, "process": record })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::CONFLICT, err).into_response(),
    }
}

pub async fn http_stop_active(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = admin_gate(&state, &headers) {
        return resp;
    }
    let stopped = stop_active_game_server();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "stopped": stopped })),
    )
        .into_response()
}

fn admin_gate(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    match crate::security::admin_access_for_runtime(&state.shield, headers, None) {
        Ok(()) => Ok(()),
        Err(status) => Err(api_error(
            status,
            if status == StatusCode::FORBIDDEN {
                "Forbidden: admin or dev role required."
            } else {
                "Admin authentication required."
            },
        )
        .into_response()),
    }
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/gs/active", get(http_active))
        .route("/api/projectr/gs/plan", get(http_active))
        .route("/api/projectr/gs/check-build", post(http_check_build))
        .route("/api/projectr/gs/spawn-active", post(http_spawn_active))
        .route("/api/projectr/gs/stop-active", post(http_stop_active))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::VaultStore;
    use crate::season_timeline::set_optional_toggle;

    fn temp_setup() -> (
        std::sync::Arc<VaultStore>,
        ProjectRConfig,
        std::path::PathBuf,
    ) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_gsmgr_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        config.launcher.game_executable = "ProjectR-GameServer-Test".to_string();
        let store = VaultStore::open(&config).expect("open store");
        (store, config, dir)
    }

    #[test]
    fn active_plan_only_uses_live_chapter_build_and_dll() {
        let (store, config, dir) = temp_setup();
        let db = store.db();
        let (state, plan) =
            resolve_active_plan(db, &config, 17777, "Playlist_DefaultSolo").unwrap();
        assert_eq!(state.active_chapter_code, "CH1");
        assert_eq!(plan.chapter_code, "CH1");
        assert_eq!(plan.build_version, "10.40");
        assert_eq!(plan.gameserver_dll, "ProjectR_GS_v10_40.dll");
        assert!(plan.dll_path.ends_with("ProjectR_GS_v10_40.dll"));
        assert!(plan.args.iter().any(|a| a == "-ProjectRBuild=10.40"));
        assert!(plan
            .args
            .iter()
            .any(|a| a == "-ProjectRGsDll=ProjectR_GS_v10_40.dll"));
        assert!(plan
            .env
            .iter()
            .any(|(k, v)| k == "PROJECTR_ACTIVE_BUILD" && v == "10.40"));
        assert!(plan
            .env
            .iter()
            .any(|(k, v)| k == "PROJECTR_GS_DLL_NAME" && v == "ProjectR_GS_v10_40.dll"));

        // Mismatched client build is rejected with the live chapter message.
        let gate = gate_and_plan(db, &config, Some("18.40"), "Playlist_DefaultSolo").unwrap_err();
        assert_eq!(gate.status, StatusCode::FORBIDDEN);
        assert!(gate.message.contains("v10.40"));
        assert!(gate.message.contains("ProjectR_GS_v10_40.dll"));

        // Optional CH4 OG toggle switches the plan to v27.11 + its DLL.
        set_optional_toggle(db, true, Some("CH4")).unwrap();
        let (_, ch4_plan) =
            resolve_active_plan(db, &config, 17777, "Playlist_DefaultSolo").unwrap();
        assert_eq!(ch4_plan.chapter_code, "CH4");
        assert_eq!(ch4_plan.build_version, "27.11");
        assert_eq!(ch4_plan.gameserver_dll, "ProjectR_GS_v27_11.dll");
        assert!(gate_and_plan(db, &config, Some("27.11"), "Playlist_DefaultSolo").is_ok());
        assert!(gate_and_plan(db, &config, Some("26.30"), "Playlist_DefaultSolo").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stop_if_mismatch_is_safe_without_running_process() {
        let (store, _config, dir) = temp_setup();
        let db = store.db();
        assert!(active_process().is_none());
        assert!(stop_active_if_mismatch(db).unwrap().is_none());
        set_optional_toggle(db, true, Some("CH5")).unwrap();
        assert!(stop_active_if_mismatch(db).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
