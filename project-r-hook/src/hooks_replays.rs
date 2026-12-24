//! Client-side replay routing and recording policy.
//!
//! The client hook must never block `StartRecordingReplay` /
//! `StopRecordingReplay` in Offline or Online progression, and HTTP network
//! replay streamer URLs must go to the local Project R backend when replay
//! recording is enabled by `config/eras.toml` (`record_replays = true`),
//! launcher settings, or `PROJECTR_RECORD_REPLAYS=1`.

use project_r_shared::eras::EraCapabilities;
use project_r_shared::ProjectRConfig;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CStr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

pub const DEFAULT_REPLAY_PATH: &str = "/fortnite/api/game/v2/replays";
pub const REPLAY_BASE_URL_ENV: &str = "PROJECTR_REPLAY_BASE_URL";

/// Console variables that Unreal reads for replay recording. They are exposed
/// for the game-server reflection bridge; the hook never patches engine memory
/// blindly for these.
pub const RECORDING_CONSOLE_COMMANDS: [&str; 3] = [
    "demo.ClientRecordAsyncEndOfFrame 1",
    "bEnableReplays 1",
    "demo.RecordHz 30",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayHookConfig {
    pub enabled: bool,
    pub record_replays: bool,
    pub base_url: String,
    pub build_version: String,
    pub era: String,
    pub progression_mode: String,
    pub allow_offline_recording: bool,
    pub allow_online_recording: bool,
    pub allow_anticheat_bypass: bool,
}

impl Default for ReplayHookConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            record_replays: true,
            base_url: "http://127.0.0.1:3551/fortnite/api/game/v2/replays".to_string(),
            build_version: "44.10".to_string(),
            era: "modern_kicks".to_string(),
            progression_mode: "unlock_all".to_string(),
            allow_offline_recording: true,
            allow_online_recording: true,
            allow_anticheat_bypass: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayRecordingState {
    pub recording: bool,
    pub last_replay_name: String,
    pub last_friendly_name: String,
    pub start_count: u64,
    pub stop_count: u64,
}

static CONFIG_CELL: OnceLock<RwLock<ReplayHookConfig>> = OnceLock::new();
static RECORDING_STATE: OnceLock<Mutex<ReplayRecordingState>> = OnceLock::new();
static PREPARED: AtomicBool = AtomicBool::new(false);

fn config_cell() -> &'static RwLock<ReplayHookConfig> {
    CONFIG_CELL.get_or_init(|| RwLock::new(resolve_config()))
}

fn state_cell() -> &'static Mutex<ReplayRecordingState> {
    RECORDING_STATE.get_or_init(|| Mutex::new(ReplayRecordingState::default()))
}

fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        let port = crate::hooks_network::backend_http_port();
        format!("http://127.0.0.1:{port}{DEFAULT_REPLAY_PATH}")
    } else {
        trimmed.to_string()
    }
}

/// Resolve the effective replay policy from `ProjectR.toml`, `eras.toml`,
/// launcher settings and environment overrides.
pub fn resolve_config() -> ReplayHookConfig {
    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let capabilities = EraCapabilities::for_version(&cfg.project.build_version);
    let enabled = project_r_shared::replays::recording_enabled(&cfg);
    let base_url = normalize_base_url(&project_r_shared::replays::replay_base_url(&cfg));
    ReplayHookConfig {
        enabled,
        record_replays: enabled,
        base_url,
        build_version: capabilities.version,
        era: capabilities.era,
        progression_mode: format!("{:?}", cfg.project.progression_mode),
        // Recording is independent of Offline/Online progression and never
        // waits for MCP profile flags.
        allow_offline_recording: true,
        allow_online_recording: true,
        allow_anticheat_bypass: false,
    }
}

/// Cached policy used by network hooks and console filters. Never performs
/// blocking file I/O on the packet path after the first call.
pub fn current_config() -> ReplayHookConfig {
    match config_cell().read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

pub fn refresh_config() -> ReplayHookConfig {
    // Pick up edits to config/eras.toml (record_replays) without a restart.
    let _ = project_r_shared::eras::reload_eras_config(None);
    let resolved = resolve_config();
    match config_cell().write() {
        Ok(mut guard) => *guard = resolved.clone(),
        Err(poisoned) => *poisoned.into_inner() = resolved.clone(),
    }
    if resolved.enabled {
        let _ = prepare_subsystem();
    } else {
        PREPARED.store(false, Ordering::Relaxed);
    }
    resolved
}

pub fn recording_enabled() -> bool {
    current_config().enabled
}

pub fn replay_base_url() -> String {
    current_config().base_url
}

/// Host and port parsed from the configured replay base URL. Used by the
/// WinHTTP connect hook for replay service hosts.
pub fn base_connection_target() -> (String, u16) {
    let base = replay_base_url();
    let rest = base
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(base.as_str());
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("127.0.0.1:3551");
    let default_port = if base.starts_with("https://") {
        443
    } else {
        80
    };
    match authority.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() && !host.is_empty() => (
            host.trim_matches(['[', ']']).to_string(),
            port.parse::<u16>().unwrap_or(default_port),
        ),
        _ => (authority.trim_matches(['[', ']']).to_string(), default_port),
    }
}

fn path_of(url: &str) -> &str {
    let rest = match url.split_once("://") {
        Some((_, rest)) => match rest.find(['/', '?', '#']) {
            Some(index) => &rest[index..],
            None => "",
        },
        None => url,
    };
    match rest.find(['?', '#']) {
        Some(index) => &rest[..index],
        None => rest,
    }
}

fn has_segment(path_lower: &str, segment: &str) -> bool {
    path_lower
        .split('/')
        .any(|piece| piece.eq_ignore_ascii_case(segment))
}

fn canonical_remainder(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    let marker = DEFAULT_REPLAY_PATH;
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(marker) {
        let index = search_from + rel;
        let end = index + marker.len();
        let boundary = lower[end..].is_empty() || lower[end..].starts_with('/');
        if boundary {
            return Some(path[end..].to_string());
        }
        search_from = end;
    }
    // Legacy HTTP network replay streamer: /replay/...
    let bytes = path.as_bytes();
    let mut start = 0usize;
    while start <= bytes.len() {
        let end = path[start..]
            .find('/')
            .map(|rel| start + rel)
            .unwrap_or(path.len());
        let piece = &path[start..end];
        if piece.eq_ignore_ascii_case("replay") {
            return Some(path[end..].to_string());
        }
        if end >= path.len() {
            break;
        }
        start = end + 1;
    }
    None
}

/// True when a URL targets the Fortnite HTTP replay streamer (modern
/// `/fortnite/api/game/v2/replays...` or legacy `/replay...`).
pub fn is_replay_endpoint(url: &str) -> bool {
    let path = path_of(url.trim());
    if path.is_empty() {
        return false;
    }
    let normalized = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let lower = normalized.to_ascii_lowercase();
    if canonical_remainder(&normalized).is_some() && lower.contains("/replay") {
        return lower.contains(DEFAULT_REPLAY_PATH) || has_segment(&lower, "replay");
    }
    has_segment(&lower, "replay")
}

fn base_path(base: &str) -> &str {
    path_of(base)
}

/// Route a replay streamer URL to the local backend. Non-replay URLs and all
/// URLs while recording is disabled are returned unchanged.
pub fn route_replay_url(url: &str, base: &str, enabled: bool) -> String {
    if !enabled || url.trim().is_empty() {
        return url.to_string();
    }
    let trimmed = url.trim();
    let (before_suffix, suffix) = match trimmed.find(['?', '#']) {
        Some(index) => (&trimmed[..index], &trimmed[index..]),
        None => (trimmed, ""),
    };
    let raw_path = path_of(before_suffix);
    if raw_path.is_empty() {
        return url.to_string();
    }
    let normalized_path = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        format!("/{raw_path}")
    };
    let Some(remainder) = canonical_remainder(&normalized_path) else {
        return url.to_string();
    };
    let base_trimmed = base.trim().trim_end_matches('/');
    if base_trimmed.is_empty() {
        return url.to_string();
    }
    let base_path_lower = base_path(base_trimmed).to_ascii_lowercase();
    let marker_lower = DEFAULT_REPLAY_PATH;
    if base_path_lower.is_empty() {
        format!("{base_trimmed}{DEFAULT_REPLAY_PATH}{remainder}{suffix}")
    } else if base_path_lower == marker_lower || base_path_lower.ends_with(marker_lower) {
        format!("{base_trimmed}{remainder}{suffix}")
    } else {
        let tail = if remainder.is_empty() {
            String::new()
        } else if remainder.starts_with('/') {
            remainder
        } else {
            format!("/{remainder}")
        };
        format!("{base_trimmed}{tail}{suffix}")
    }
}

/// Network-hook helper: rewrites only replay endpoints while recording is
/// enabled, otherwise returns `None` so normal Epic host redirect logic runs.
pub fn rewrite_for_hook(url: &str) -> Option<String> {
    if !recording_enabled() || !is_replay_endpoint(url) {
        return None;
    }
    let base = replay_base_url();
    let routed = route_replay_url(url, &base, true);
    if routed != url {
        Some(routed)
    } else {
        None
    }
}

/// Pure helper for tests and WinHTTP path rewriting.
pub fn rewrite_for_hook_with(url: &str, base: &str, enabled: bool) -> Option<String> {
    if !enabled || !is_replay_endpoint(url) {
        return None;
    }
    let routed = route_replay_url(url, base, true);
    if routed != url {
        Some(routed)
    } else {
        None
    }
}

/// True for engine replay functions and CVars that must never be filtered by
/// anti-cheat, console, or missing MCP profile checks.
pub fn is_allowed_replay_function(name: &str) -> bool {
    const ALLOWED: [&str; 22] = [
        "startrecordingreplay",
        "stoprecordingreplay",
        "startrecordingreplaycommand",
        "stoprecordingreplaycommand",
        "recordreplay",
        "recordreplayasync",
        "recordupendingreplay",
        "stoprecording",
        "startrecording",
        "addevent",
        "flushcheckpoint",
        "flushdormancy",
        "stopdemo",
        "demoplay",
        "demoscrub",
        "demorec",
        "replay",
        "demo",
        "demo.clientrecordasyncendofframe",
        "demo.recordhz",
        "benablereplays",
        "clientrecordasyncendofframe",
    ];
    name.split_whitespace().any(|raw_token| {
        let token = raw_token
            .trim_start_matches('!')
            .trim_matches('"')
            .to_ascii_lowercase();
        if token.is_empty() {
            return false;
        }
        let leaf = token
            .rsplit([':', '.', '/', '\\'])
            .next()
            .unwrap_or(token.as_str());
        ALLOWED.iter().any(|item| token == *item || leaf == *item)
    })
}

/// Engine console commands for replay recording; applied through the game
/// server's reflection bridge when available.
pub fn replay_console_commands() -> &'static [&'static str] {
    &RECORDING_CONSOLE_COMMANDS
}

fn state_snapshot() -> ReplayRecordingState {
    match state_cell().lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

pub fn config_json() -> String {
    let cfg = current_config();
    let state = state_snapshot();
    serde_json::json!({
        "enabled": cfg.enabled,
        "recordReplays": cfg.record_replays,
        "baseUrl": cfg.base_url,
        "buildVersion": cfg.build_version,
        "era": cfg.era,
        "progressionMode": cfg.progression_mode,
        "allowOfflineRecording": cfg.allow_offline_recording,
        "allowOnlineRecording": cfg.allow_online_recording,
        "startBlocked": false,
        "stopBlocked": false,
        "prepared": PREPARED.load(Ordering::Relaxed),
        "recording": state.recording,
        "lastReplayName": state.last_replay_name,
        "lastFriendlyName": state.last_friendly_name,
        "startCount": state.start_count,
        "stopCount": state.stop_count,
        "consoleCommands": RECORDING_CONSOLE_COMMANDS,
    })
    .to_string()
}

/// Apply the client-side replay policy. Safe to call repeatedly.
pub fn install() -> usize {
    let cfg = refresh_config();
    usize::from(cfg.enabled && PREPARED.load(Ordering::Relaxed))
}

/// Call the optional `ProjectR_GS_PrepareReplayRecording` export. On
/// non-Windows hosts this is a safe no-op.
pub fn prepare_subsystem() -> bool {
    let prepared = win::prepare_gs_replay();
    PREPARED.store(prepared, Ordering::Relaxed);
    prepared
}

pub fn shutdown() {
    let was_recording = state_snapshot().recording;
    if was_recording {
        win::stop_gs_replay();
    }
    if let Ok(mut guard) = state_cell().lock() {
        guard.recording = false;
    }
    PREPARED.store(false, Ordering::Relaxed);
}

/// Record an engine `UGameInstance::StartRecordingReplay` call. Never blocks
/// for progression mode, anti-cheat, or missing MCP profile flags; only the
/// explicit RecordReplays setting can disable recording.
pub fn notify_start_recording(name: &str, friendly: &str) -> bool {
    let cfg = refresh_config();
    if !cfg.enabled {
        return false;
    }
    let replay_name = if name.trim().is_empty() {
        "ProjectR_Replay".to_string()
    } else {
        name.trim().to_string()
    };
    if let Ok(mut guard) = state_cell().lock() {
        guard.recording = true;
        guard.last_replay_name = replay_name;
        guard.last_friendly_name = friendly.trim().to_string();
        guard.start_count = guard.start_count.saturating_add(1);
    }
    // Ask the game server to resolve/start its reflected recording entry
    // points if ProjectR_GS.dll is present. Failure here must not block the
    // client engine from starting its own DemoNetDriver recording.
    let _ = win::start_gs_replay();
    true
}

/// Record an engine `UGameInstance::StopRecordingReplay` call and flush the
/// server-side replay recorder when present.
pub fn notify_stop_recording() -> bool {
    if let Ok(mut guard) = state_cell().lock() {
        guard.recording = false;
        guard.stop_count = guard.stop_count.saturating_add(1);
    }
    let _ = win::stop_gs_replay();
    true
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI helper checks for null before dereferencing.
pub fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: FFI callers pass a NUL-terminated string or null.
    let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy();
    Some(text.into_owned())
}

#[cfg(windows)]
pub mod win {
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    type BoolFn0 = unsafe extern "C" fn() -> bool;

    fn call_gs_bool(export: &[u8]) -> Option<bool> {
        unsafe {
            let module = GetModuleHandleA(PCSTR(b"ProjectR_GS.dll\0".as_ptr())).ok()?;
            let addr = GetProcAddress(module, PCSTR(export.as_ptr()))?;
            let func: BoolFn0 = std::mem::transmute(addr);
            Some(func())
        }
    }

    pub fn prepare_gs_replay() -> bool {
        call_gs_bool(b"ProjectR_GS_PrepareReplayRecording\0").unwrap_or(false)
    }

    pub fn start_gs_replay() -> bool {
        call_gs_bool(b"ProjectR_GS_StartReplayRecording\0").unwrap_or(false)
    }

    pub fn stop_gs_replay() -> bool {
        call_gs_bool(b"ProjectR_GS_StopReplayRecording\0").unwrap_or(false)
    }
}

#[cfg(not(windows))]
pub mod win {
    pub fn prepare_gs_replay() -> bool {
        false
    }

    pub fn start_gs_replay() -> bool {
        false
    }

    pub fn stop_gs_replay() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_and_routes_replay_endpoints() {
        let base = "http://127.0.0.1:3551/fortnite/api/game/v2/replays";
        assert!(is_replay_endpoint(
            "https://fortnite-public-service-prod.example/fortnite/api/game/v2/replays/abc/file/replay.header"
        ));
        assert!(is_replay_endpoint(
            "/replay/session-1/startDownloading?numChunks=2"
        ));
        assert!(is_replay_endpoint("replay/session-1/file/stream.0"));
        assert!(!is_replay_endpoint("https://example.com/api/storefront"));
        assert!(!is_replay_endpoint(
            "https://example.com/api/projectr/replays/summary"
        ));

        assert_eq!(
            route_replay_url(
                "https://ol.epicgames.com/fortnite/api/game/v2/replays/r1/file/replay.header?x=1",
                base,
                true
            ),
            "http://127.0.0.1:3551/fortnite/api/game/v2/replays/r1/file/replay.header?x=1"
        );
        assert_eq!(
            route_replay_url(
                "https://replay.example.net/replay/r1/startUploading",
                base,
                true
            ),
            "http://127.0.0.1:3551/fortnite/api/game/v2/replays/r1/startUploading"
        );
        assert_eq!(
            route_replay_url("/replay/r1/file/stream.0?time=1250", base, true),
            "http://127.0.0.1:3551/fortnite/api/game/v2/replays/r1/file/stream.0?time=1250"
        );
        assert_eq!(
            route_replay_url(
                "https://host/fortnite/api/game/v2/replays?version=1",
                "http://127.0.0.1:4001",
                true
            ),
            "http://127.0.0.1:4001/fortnite/api/game/v2/replays?version=1"
        );
        assert_eq!(
            route_replay_url("/replay/r1/stopUploading", base, false),
            "/replay/r1/stopUploading"
        );
        assert_eq!(
            route_replay_url("https://example.com/api/storefront", base, true),
            "https://example.com/api/storefront"
        );
        assert_eq!(
            rewrite_for_hook_with("/replay/r1/stopUploading", base, false),
            None
        );
    }

    #[test]
    fn allows_replay_functions_and_cvars() {
        for name in [
            "StartRecordingReplay",
            "StopRecordingReplay",
            "!StartRecordingReplay",
            "Function /Script/Engine.GameInstance:StartRecordingReplay",
            "UGameInstance::StopRecordingReplay",
            "AddEvent",
            "FlushCheckpoint",
            "demo.ClientRecordAsyncEndOfFrame",
            "bEnableReplays 1",
            "demorec test",
            "replay scrub",
        ] {
            assert!(is_allowed_replay_function(name), "expected allowed: {name}");
        }
        for blocked in ["", "god", "GiveItem", "cheatscript", "shot"] {
            assert!(
                !is_allowed_replay_function(blocked),
                "unexpected: {blocked}"
            );
        }
    }

    #[test]
    fn config_json_is_valid_and_never_blocks_progression() {
        let json = config_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid config JSON");
        assert_eq!(parsed["startBlocked"], false);
        assert_eq!(parsed["stopBlocked"], false);
        assert_eq!(parsed["allowOfflineRecording"], true);
        assert_eq!(parsed["allowOnlineRecording"], true);
        assert!(parsed["baseUrl"].as_str().is_some());
        assert_eq!(
            parsed["consoleCommands"].as_array().map(|a| a.len()),
            Some(RECORDING_CONSOLE_COMMANDS.len())
        );
    }

    #[test]
    fn default_config_routes_to_local_backend() {
        let cfg = ReplayHookConfig::default();
        assert!(cfg.enabled);
        assert!(cfg.base_url.contains("/fortnite/api/game/v2/replays"));
        assert!(route_replay_url("/replay/a", &cfg.base_url, cfg.enabled)
            .starts_with("http://127.0.0.1:"));
    }
}
