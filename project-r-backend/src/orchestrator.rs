//! Multi-match headless server orchestrator.
//!
//! Spawns one headless `FortniteClient-Win64-Shipping.exe -nullrhi -nosound`
//! style process per active match / `customKey` on a dynamic UDP port
//! (`7777+`), health-checks each child, restarts a crashed child once, and
//! terminates it when the match ends.

use crate::AppState;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::{OrchestratorSection, PerformanceSection, ProjectRConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::net::UdpSocket;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use tracing::{info, warn};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    pub key: String,
    pub match_id: String,
    pub playlist: String,
    pub udp_port: u16,
    pub pid: Option<u32>,
    pub status: String,
    pub started_at: String,
    pub last_health_at: String,
    pub last_check: String,
    pub restarts: u32,
    pub log_file: String,
    pub error: Option<String>,
    pub command: String,
}

struct ManagedServer {
    key: String,
    match_id: String,
    playlist: String,
    udp_port: u16,
    child: Option<Child>,
    status: String,
    started_at: String,
    last_health_at: String,
    last_check: String,
    restarts: u32,
    log_file: String,
    error: Option<String>,
    command: String,
    extra_args: Vec<String>,
    extra_env: Vec<(String, String)>,
    released: bool,
}

impl ManagedServer {
    fn view(&self) -> ServerView {
        ServerView {
            key: self.key.clone(),
            match_id: self.match_id.clone(),
            playlist: self.playlist.clone(),
            udp_port: self.udp_port,
            pid: self.child.as_ref().map(|c| c.id()),
            status: self.status.clone(),
            started_at: self.started_at.clone(),
            last_health_at: self.last_health_at.clone(),
            last_check: self.last_check.clone(),
            restarts: self.restarts,
            log_file: self.log_file.clone(),
            error: self.error.clone(),
            command: self.command.clone(),
        }
    }
}

pub struct Orchestrator {
    config: OrchestratorSection,
    perf: Mutex<PerformanceSection>,
    default_profile: String,
    http_port: u16,
    servers: Mutex<HashMap<String, ManagedServer>>,
    #[allow(dead_code)]
    max_port_probe: AtomicU64,
    last_event: Mutex<Option<String>>,
}

#[derive(Debug, Clone, PartialEq)]
struct EffectivePerf {
    profile: String,
    tick_rate: u32,
    cull_distance: f64,
    ai_hz: f64,
}

impl EffectivePerf {
    fn from_section(perf: &PerformanceSection) -> Self {
        let profile = perf.profile.trim().to_ascii_lowercase();
        let (tick_rate, cull_distance, ai_hz) = match profile.as_str() {
            "vm" | "virtual_machine" => (45, 200000.0, 12.0),
            "low_end_handheld" | "handheld" => (
                perf.handheld_tick_rate,
                perf.cull_distance_handheld,
                perf.ai_hz_handheld,
            ),
            "legacy_console" => (
                perf.legacy_console_tick_rate,
                perf.cull_distance_legacy_console,
                perf.ai_hz_legacy_console,
            ),
            "current_console" => (
                perf.current_console_tick_rate,
                perf.cull_distance_current_console,
                perf.ai_hz_current_console,
            ),
            "high_end" => (
                perf.high_end_tick_rate,
                perf.cull_distance_high_end,
                perf.ai_hz_high_end,
            ),
            _ => (
                perf.desktop_tick_rate,
                perf.cull_distance_desktop,
                perf.ai_hz_desktop,
            ),
        };
        Self {
            profile,
            tick_rate,
            cull_distance,
            ai_hz,
        }
    }
}

pub fn port_is_free(port: u16) -> bool {
    UdpSocket::bind(("0.0.0.0", port)).is_ok()
}

fn port_is_bound(port: u16) -> bool {
    !port_is_free(port)
}

impl Orchestrator {
    pub fn new(config: &ProjectRConfig) -> Arc<Self> {
        let mut perf = config.performance.clone();
        // A host/launcher PROJECTR_PERF_PROFILE (for example `vm`) overrides
        // the default `auto` profile so spawned headless servers inherit it.
        if perf.profile.trim().is_empty() || perf.profile.eq_ignore_ascii_case("auto") {
            if let Ok(env_profile) = std::env::var("PROJECTR_PERF_PROFILE") {
                let p = env_profile.trim().to_ascii_lowercase();
                if !p.is_empty() && p != "auto" {
                    perf.profile = p;
                }
            }
        }
        let default_profile = perf.profile.clone();
        Arc::new(Self {
            config: config.orchestrator.clone(),
            perf: Mutex::new(perf),
            default_profile,
            http_port: config.network.http_eos_port,
            servers: Mutex::new(HashMap::new()),
            max_port_probe: AtomicU64::new(0),
            last_event: Mutex::new(None),
        })
    }

    pub fn config(&self) -> &OrchestratorSection {
        &self.config
    }

    /// Set an explicit headless performance profile, or clear it to return to
    /// the startup profile. Called when the launcher changes the target device.
    pub fn set_profile_override(&self, profile: Option<&str>) {
        if let Ok(mut perf) = self.perf.lock() {
            perf.profile = match profile {
                Some(p) if !p.trim().is_empty() => p.trim().to_ascii_lowercase(),
                _ => self.default_profile.clone(),
            };
        }
    }

    /// Snapshot the performance section once so a child server and its status
    /// cannot mix profiles from a concurrent `set_profile_override` call.
    fn perf_snapshot(&self) -> EffectivePerf {
        let perf = self.perf.lock().unwrap_or_else(|e| e.into_inner());
        EffectivePerf::from_section(&perf)
    }

    fn alloc_port(&self, preferred: u16) -> Option<u16> {
        let base = if preferred >= self.config.base_udp_port {
            preferred
        } else {
            self.config.base_udp_port
        };
        let busy: Vec<u16> = self
            .servers
            .lock()
            .unwrap()
            .values()
            .map(|s| s.udp_port)
            .collect();
        for offset in 0..200u16 {
            let port = base.saturating_add(offset);
            if busy.contains(&port) {
                continue;
            }
            if port_is_free(port) {
                return Some(port);
            }
        }
        None
    }

    fn build_command(
        &self,
        key: &str,
        match_id: &str,
        playlist: &str,
        port: u16,
        extra_args: &[String],
    ) -> Vec<String> {
        let mut args: Vec<String> = self.config.headless_args.clone();
        args.push("-ProjectRServer".to_string());
        args.push(format!("-Port={port}"));
        args.push(format!("-CustomKey={key}"));
        args.push(format!("-MatchId={match_id}"));
        args.push(format!("-Playlist={playlist}"));
        args.extend(extra_args.iter().cloned());
        args
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_child(
        &self,
        key: &str,
        match_id: &str,
        playlist: &str,
        port: u16,
        log_path: &std::path::Path,
        extra_args: &[String],
        extra_env: &[(String, String)],
    ) -> Result<Child, String> {
        let args = self.build_command(key, match_id, playlist, port, extra_args);
        let stdout = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .map_err(|e| format!("open log {}: {e}", log_path.display()))?;
        let stderr = stdout
            .try_clone()
            .map_err(|e| format!("clone log handle: {e}"))?;
        let perf = self.perf_snapshot();
        let mut cmd = Command::new(&self.config.headless_executable);
        cmd.args(&args)
            .env("PROJECTR_UDP_PORT", port.to_string())
            .env("PROJECTR_CUSTOM_KEY", key)
            .env("PROJECTR_MATCH_ID", match_id)
            .env("PROJECTR_PLAYLIST", playlist)
            .env(
                "PROJECTR_BACKEND_URL",
                format!("http://127.0.0.1:{}", self.http_port),
            )
            .env("PROJECTR_PERF_PROFILE", &perf.profile)
            .env("PROJECTR_TICK_RATE", perf.tick_rate.to_string())
            .env(
                "PROJECTR_CULL_DISTANCE",
                format!("{:.0}", perf.cull_distance),
            )
            .env("PROJECTR_AI_HZ", format!("{:.0}", perf.ai_hz))
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        // Forward the admin token only when configured by the host.
        if let Ok(token) = std::env::var("PROJECTR_ADMIN_TOKEN") {
            cmd.env("PROJECTR_ADMIN_TOKEN", token);
        }
        for (key, value) in extra_env {
            cmd.env(key, value);
        }
        cmd.spawn()
            .map_err(|e| format!("spawn {}: {e}", self.config.headless_executable))
    }

    /// Spawn (or return the existing) headless server for one match key.
    pub fn spawn_for_match(
        &self,
        key: &str,
        match_id: &str,
        playlist: &str,
        preferred_port: u16,
    ) -> ServerView {
        self.spawn_for_match_with_plan(key, match_id, playlist, preferred_port, &[], &[])
    }

    /// Spawn (or return the existing) headless server for one match key with
    /// active-chapter build/DLL arguments and environment.
    pub fn spawn_for_match_with_plan(
        &self,
        key: &str,
        match_id: &str,
        playlist: &str,
        preferred_port: u16,
        extra_args: &[String],
        extra_env: &[(String, String)],
    ) -> ServerView {
        let normalized = key.trim().to_ascii_uppercase();
        if !self.config.enabled {
            return ServerView {
                key: normalized,
                match_id: match_id.to_string(),
                playlist: playlist.to_string(),
                udp_port: preferred_port,
                pid: None,
                status: "disabled".to_string(),
                started_at: Utc::now().to_rfc3339(),
                last_health_at: String::new(),
                last_check: "orchestrator disabled in config".to_string(),
                restarts: 0,
                log_file: String::new(),
                error: None,
                command: String::new(),
            };
        }
        if let Some(existing) = self.servers.lock().unwrap().get(&normalized) {
            if existing.status == "running" || existing.status == "starting" {
                if existing.extra_args == extra_args && existing.extra_env == extra_env {
                    let mut view = existing.view();
                    if view.udp_port == 0 {
                        view.udp_port = preferred_port;
                    }
                    return view;
                }
                // Active chapter/build changed: replace the old-chapter server.
                self.release(&normalized);
            }
        }
        let active = self
            .servers
            .lock()
            .unwrap()
            .values()
            .filter(|s| s.status == "running" || s.status == "starting")
            .count();
        if active >= self.config.max_instances.max(1) {
            let mutex = self.servers.lock().unwrap();
            if let Some(existing) = mutex.get(&normalized) {
                return existing.view();
            }
            drop(mutex);
            let now = Utc::now().to_rfc3339();
            return ServerView {
                key: normalized,
                match_id: match_id.to_string(),
                playlist: playlist.to_string(),
                udp_port: 0,
                pid: None,
                status: "rejected".to_string(),
                started_at: now.clone(),
                last_health_at: now,
                last_check: format!("max_instances ({}) reached", self.config.max_instances),
                restarts: 0,
                log_file: String::new(),
                error: Some("Server capacity reached.".to_string()),
                command: String::new(),
            };
        }
        let Some(port) = self.alloc_port(preferred_port) else {
            let now = Utc::now().to_rfc3339();
            return ServerView {
                key: normalized,
                match_id: match_id.to_string(),
                playlist: playlist.to_string(),
                udp_port: 0,
                pid: None,
                status: "failed".to_string(),
                started_at: now.clone(),
                last_health_at: now,
                last_check: "no free UDP port".to_string(),
                restarts: 0,
                log_file: String::new(),
                error: Some("No free UDP port in range.".to_string()),
                command: String::new(),
            };
        };
        let _ = fs::create_dir_all(&self.config.log_dir);
        let log_file = format!(
            "{}/match_{}.log",
            self.config.log_dir.trim_end_matches('/'),
            normalized
        );
        let cmd_display = format!(
            "{} {}",
            self.config.headless_executable,
            self.build_command(&normalized, match_id, playlist, port, extra_args)
                .join(" ")
        );
        let now = Utc::now().to_rfc3339();
        let (child, status, error) = match self.spawn_child(
            &normalized,
            match_id,
            playlist,
            port,
            std::path::Path::new(&log_file),
            extra_args,
            extra_env,
        ) {
            Ok(child) => (Some(child), "running".to_string(), None),
            Err(err) => {
                warn!("[ProjectR-Orchestrator] {err}");
                (None, "failed".to_string(), Some(err))
            }
        };
        let server = ManagedServer {
            key: normalized.clone(),
            match_id: match_id.to_string(),
            playlist: playlist.to_string(),
            udp_port: port,
            child,
            status,
            started_at: now.clone(),
            last_health_at: now,
            last_check: if error.is_none() {
                "spawned; awaiting first health check".to_string()
            } else {
                "spawn failed".to_string()
            },
            restarts: 0,
            log_file,
            error,
            command: cmd_display,
            extra_args: extra_args.to_vec(),
            extra_env: extra_env.to_vec(),
            released: false,
        };
        let view = server.view();
        self.servers.lock().unwrap().insert(normalized, server);
        *self.last_event.lock().unwrap() = Some(format!(
            "spawn {} on UDP {} at {}",
            view.key, view.udp_port, view.started_at
        ));
        if view.status == "running" {
            info!(
                "[ProjectR-Orchestrator] Spawned {} on UDP {} (pid {:?})",
                view.key, view.udp_port, view.pid
            );
        }
        view
    }

    /// Health-check all managed children; restart a crashed child once.
    pub fn health_tick(&self) -> Vec<ServerView> {
        let mut guard = self.servers.lock().unwrap();
        let keys: Vec<String> = guard.keys().cloned().collect();
        for key in keys {
            let Some(server) = guard.get_mut(&key) else {
                continue;
            };
            if server.released {
                continue;
            }
            let now = Utc::now().to_rfc3339();
            let mut exited: Option<String> = None;
            if let Some(child) = server.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => exited = Some(format!("process exited ({status})")),
                    Ok(None) => {
                        server.status = "running".to_string();
                        server.last_health_at = now.clone();
                        server.last_check = if port_is_bound(server.udp_port) {
                            format!("process alive; UDP {} bound", server.udp_port)
                        } else {
                            format!("process alive; UDP {} not bound yet", server.udp_port)
                        };
                    }
                    Err(err) => exited = Some(format!("wait failed: {err}")),
                }
            } else if server.status == "failed" {
                // Spawn failed earlier: retry on each health tick (up to 2 restarts).
                exited = Some(
                    server
                        .error
                        .clone()
                        .unwrap_or_else(|| "spawn failed".to_string()),
                );
            }
            if let Some(reason) = exited {
                server.child = None;
                if server.restarts < 2 {
                    server.restarts += 1;
                    let _ = fs::create_dir_all(&self.config.log_dir);
                    match self.spawn_child(
                        &server.key,
                        &server.match_id,
                        &server.playlist,
                        server.udp_port,
                        std::path::Path::new(&server.log_file),
                        &server.extra_args,
                        &server.extra_env,
                    ) {
                        Ok(child) => {
                            server.child = Some(child);
                            server.status = "running".to_string();
                            server.error = None;
                            server.last_health_at = now;
                            server.last_check = format!("restarted after: {reason}");
                            info!(
                                "[ProjectR-Orchestrator] Restarted {} on UDP {}",
                                server.key, server.udp_port
                            );
                        }
                        Err(err) => {
                            server.status = "failed".to_string();
                            server.error = Some(err.clone());
                            server.last_check = format!("restart failed: {err}");
                        }
                    }
                } else {
                    server.status = "exited".to_string();
                    server.error = Some(reason.clone());
                    server.last_health_at = now;
                    server.last_check = reason;
                }
            }
        }
        guard.values().map(ManagedServer::view).collect()
    }

    /// Terminate and remove the headless server for a finished/ended match.
    pub fn release(&self, key: &str) -> Option<ServerView> {
        let normalized = key.trim().to_ascii_uppercase();
        let mut guard = self.servers.lock().unwrap();
        let mut server = guard.remove(&normalized)?;
        server.released = true;
        if let Some(mut child) = server.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        server.status = "stopped".to_string();
        server.last_health_at = Utc::now().to_rfc3339();
        server.last_check = "terminated: match finished".to_string();
        *self.last_event.lock().unwrap() = Some(format!(
            "released {} at {}",
            normalized, server.last_health_at
        ));
        info!("[ProjectR-Orchestrator] Terminated headless server for {normalized}");
        Some(server.view())
    }

    /// Terminate all servers (used on shutdown).
    #[allow(dead_code)]
    pub fn release_all(&self) -> usize {
        let keys: Vec<String> = self.servers.lock().unwrap().keys().cloned().collect();
        let mut count = 0;
        for key in keys {
            if self.release(&key).is_some() {
                count += 1;
            }
        }
        count
    }

    pub fn list(&self) -> Vec<ServerView> {
        let mut servers: Vec<ServerView> = self
            .servers
            .lock()
            .unwrap()
            .values()
            .map(ManagedServer::view)
            .collect();
        servers.sort_by(|a, b| a.key.cmp(&b.key));
        servers
    }

    pub fn status(&self) -> Value {
        let servers = self.list();
        let running = servers.iter().filter(|s| s.status == "running").count();
        let perf = self.perf_snapshot();
        json!({
            "enabled": self.config.enabled,
            "headlessExecutable": self.config.headless_executable,
            "baseUdpPort": self.config.base_udp_port,
            "maxInstances": self.config.max_instances,
            "running": running,
            "total": servers.len(),
            "servers": servers,
            "lastEvent": self.last_event.lock().unwrap().clone(),
            "performance": {
                "profile": perf.profile,
                "tickRate": perf.tick_rate,
                "cullDistance": perf.cull_distance,
                "aiHz": perf.ai_hz,
            },
        })
    }
}

fn admin_ok(state: &AppState, headers: &HeaderMap) -> bool {
    state.shield.is_admin(headers, None)
}

/// `GET /api/projectr/orchestrator/status`
pub async fn orchestrator_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.orchestrator.status())
}

/// `GET /api/projectr/orchestrator/servers`
pub async fn list_servers(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(json!({ "servers": state.orchestrator.list() }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnRequest {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub match_id: String,
    #[serde(default)]
    pub playlist_id: String,
    #[serde(default)]
    pub udp_port: u16,
}

/// `POST /api/projectr/orchestrator/spawn` — admin only.
pub async fn spawn_server(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<SpawnRequest>,
) -> impl IntoResponse {
    if !admin_ok(&state, &headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Admin bearer token required." })),
        )
            .into_response();
    }
    let key = if req.key.trim().is_empty() {
        format!("ADMIN{}", Utc::now().timestamp())
    } else {
        req.key.trim().to_ascii_uppercase()
    };
    let match_id = if req.match_id.trim().is_empty() {
        format!("pr-match-{key}")
    } else {
        req.match_id.clone()
    };
    let playlist = if req.playlist_id.trim().is_empty() {
        "Playlist_DefaultSolo".to_string()
    } else {
        req.playlist_id.clone()
    };
    let view = state
        .orchestrator
        .spawn_for_match(&key, &match_id, &playlist, req.udp_port);
    (StatusCode::OK, Json(json!(view))).into_response()
}

/// `DELETE /api/projectr/orchestrator/servers/:key` — admin only.
pub async fn delete_server(
    Path(key): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !admin_ok(&state, &headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Admin bearer token required." })),
        )
            .into_response();
    }
    match state.orchestrator.release(&key) {
        Some(view) => (StatusCode::OK, Json(json!({ "ok": true, "server": view }))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("No managed server for key {key}.") })),
        )
            .into_response(),
    }
}

/// Background health loop; call once from `main`.
pub fn spawn_health_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    let interval_secs = state.orchestrator.config().health_interval_secs.max(1);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let _ = state.orchestrator.health_tick();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shell command that keeps running until it is killed (works on Windows and Unix).
    fn sleeper_command() -> (&'static str, Vec<String>) {
        #[cfg(windows)]
        {
            ("cmd", vec!["/C".into(), "ping -n 60 127.0.0.1 >nul".into()])
        }
        #[cfg(not(windows))]
        {
            ("/bin/sh", vec!["-c".into(), "sleep 30".into()])
        }
    }

    /// Shell command that exits with code 3 right away (works on Windows and Unix).
    fn failing_command() -> (&'static str, Vec<String>) {
        #[cfg(windows)]
        {
            ("cmd", vec!["/C".into(), "exit 3".into()])
        }
        #[cfg(not(windows))]
        {
            ("/bin/sh", vec!["-c".into(), "exit 3".into()])
        }
    }

    fn test_orchestrator(executable: &str, args: Vec<String>) -> Arc<Orchestrator> {
        let mut cfg = ProjectRConfig::default();
        cfg.orchestrator.enabled = true;
        cfg.orchestrator.headless_executable = executable.to_string();
        cfg.orchestrator.headless_args = args;
        cfg.orchestrator.base_udp_port = 17777;
        cfg.orchestrator.max_instances = 2;
        // Unique per test: tests run in parallel and each removes its own log
        // directory, so a shared path can make a sibling test's restart fail.
        cfg.orchestrator.log_dir = std::env::temp_dir()
            .join(format!(
                "projectr_orch_test_{}_{}",
                std::process::id(),
                uuid::Uuid::new_v4()
            ))
            .display()
            .to_string();
        Orchestrator::new(&cfg)
    }

    #[test]
    fn perf_snapshot_keeps_profile_and_rates_consistent() {
        let orch = test_orchestrator("unused", vec![]);
        orch.set_profile_override(Some("vm"));
        let snap = orch.perf_snapshot();
        assert_eq!(snap.profile, "vm");
        assert_eq!(snap.tick_rate, 45);
        assert_eq!(snap.cull_distance, 200000.0);
        assert_eq!(snap.ai_hz, 12.0);
        let status = orch.status();
        assert_eq!(status["performance"]["profile"], "vm");
        assert_eq!(status["performance"]["tickRate"], 45);
        assert_eq!(status["performance"]["cullDistance"], 200000.0);
        assert_eq!(status["performance"]["aiHz"], 12.0);

        orch.set_profile_override(Some("low_end_handheld"));
        let handheld = orch.perf_snapshot();
        assert_eq!(handheld.profile, "low_end_handheld");
        assert_eq!(
            handheld.tick_rate,
            orch.perf.lock().unwrap().handheld_tick_rate
        );
        let _ = fs::remove_dir_all(&orch.config.log_dir);
    }

    #[test]
    fn spawn_tracks_health_and_release_terminates_process() {
        let (exe, args) = sleeper_command();
        let orch = test_orchestrator(exe, args);
        let view = orch.spawn_for_match("scrims1", "pr-match-1", "Playlist_DefaultSolo", 17777);
        assert_eq!(view.status, "running", "{:?}", view.error);
        assert!(view.pid.is_some());
        assert!(view.udp_port >= 17777);
        // Second call for the same customKey returns the same tracked server.
        let same2 = orch.spawn_for_match("scrims1", "pr-match-1", "Playlist_DefaultSolo", 17777);
        assert_eq!(same2.pid, view.pid);
        assert_eq!(same2.udp_port, view.udp_port);
        let ticked = orch.health_tick();
        let server = ticked.iter().find(|s| s.key == "SCRIMS1").unwrap();
        assert_eq!(server.status, "running");
        assert!(server.last_check.contains("alive"));
        // Distinct custom key gets a distinct UDP port.
        let second = orch.spawn_for_match("BOXFIGHT", "pr-match-2", "Playlist_DefaultSolo", 17777);
        assert_eq!(second.status, "running");
        assert_ne!(second.udp_port, view.udp_port);
        // Capacity limit (max_instances = 2).
        let third = orch.spawn_for_match("THIRD", "pr-match-3", "Playlist_DefaultSolo", 17777);
        assert_eq!(third.status, "rejected");
        // Release kills the process and frees capacity.
        let stopped = orch.release("scrims1").expect("server released");
        assert_eq!(stopped.status, "stopped");
        assert!(orch.list().iter().all(|s| s.key != "SCRIMS1"));
        let fourth = orch.spawn_for_match("FOURTH", "pr-match-4", "Playlist_DefaultSolo", 17777);
        assert_eq!(fourth.status, "running");
        assert_eq!(orch.release_all(), 2);
        let _ = fs::remove_dir_all(&orch.config.log_dir);
    }

    #[test]
    fn missing_executable_is_reported_and_retried() {
        let orch = test_orchestrator("/nonexistent/projectr-headless", vec![]);
        let view = orch.spawn_for_match("MISSING", "m", "Playlist_DefaultSolo", 17800);
        assert_eq!(view.status, "failed");
        assert!(view.error.unwrap().contains("spawn"));
        // health_tick retries twice, then marks exited.
        for i in 0..3 {
            let list = orch.health_tick();
            let s = list.iter().find(|s| s.key == "MISSING").unwrap();
            if i < 2 {
                assert_eq!(s.status, "failed");
                assert_eq!(s.restarts as usize, i + 1);
            } else {
                assert_eq!(s.status, "exited");
                assert_eq!(s.restarts, 2);
            }
        }
        let _ = fs::remove_dir_all(&orch.config.log_dir);
    }

    #[test]
    fn crashed_child_is_restarted_once_then_marked_exited() {
        // A process that exits immediately after spawn.
        let (exe, args) = failing_command();
        let orch = test_orchestrator(exe, args);
        let view = orch.spawn_for_match("CRASHY", "m", "Playlist_DefaultSolo", 17900);
        assert_eq!(view.status, "running");
        let mut saw_restart_running = false;
        let mut final_status = String::new();
        let mut final_restarts = 0u32;
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let s = orch
                .health_tick()
                .into_iter()
                .find(|s| s.key == "CRASHY")
                .unwrap();
            if s.restarts >= 1 && s.status == "running" {
                saw_restart_running = true;
            }
            final_restarts = s.restarts;
            final_status = s.status.clone();
            if s.status == "exited" {
                break;
            }
        }
        assert!(
            saw_restart_running,
            "a crashed child must be restarted and report running"
        );
        assert_eq!(final_restarts, 2, "restarts stop after two attempts");
        assert_eq!(final_status, "exited");
        // Further ticks keep it exited and never respawn beyond the retry budget.
        let after = orch
            .health_tick()
            .into_iter()
            .find(|s| s.key == "CRASHY")
            .unwrap();
        assert_eq!(after.status, "exited");
        assert_eq!(after.restarts, 2);
        let _ = fs::remove_dir_all(&orch.config.log_dir);
    }
}
