//! ProjectR-Shield runtime for the backend: cross-platform signed session
//! tokens, heartbeat evaluation, manual moderation bans, crash reports and the
//! multi-platform bridge.
//!
//! The anti-cheat engine checks cheat signals only. It never blocks a platform,
//! OS, hardware type, virtual machine or translation layer.

use crate::registry::KvTable;
use crate::{api_error, effective_advertised_host, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use project_r_shield::anticheat::Platform;
use project_r_shield::platform_bridge::{
    build_connection_plan, hosts_file_lines, normalize_target, CertAuthority, ConnectionPlan,
};
use project_r_shield::{AnticheatConfig, HeartbeatReport, IssuedToken, ShieldEngine, Verdict};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHeartbeat {
    pub account_id: String,
    pub platform: String,
    pub platform_icon: String,
    pub mode: String,
    pub playlist: String,
    pub build_version: String,
    pub source: String,
    pub allowed: bool,
    pub action: String,
    pub suspicion: i32,
    pub flags: Vec<String>,
    pub last_seen_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BanEntry {
    pub account_id: String,
    pub reason: String,
    pub banned_at_unix: i64,
}

pub struct ShieldRuntime {
    pub engine: ShieldEngine,
    pub registry: Arc<crate::registry::RegistryStore>,
    pub admin_token: String,
    pub bans: Mutex<HashMap<String, BanEntry>>,
    pub heartbeats: Mutex<HashMap<String, PlayerHeartbeat>>,
    pub crashes: Mutex<Vec<Value>>,
}

impl ShieldRuntime {
    pub fn new(registry: Arc<crate::registry::RegistryStore>) -> Arc<Self> {
        let config_path = std::env::var("PROJECTR_ANTICHEAT_CONFIG")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "projectr_anticheat.toml".to_string());
        let ac_cfg = AnticheatConfig::load_or_default(std::path::Path::new(&config_path));

        // The C++ game server validates the same HMAC-SHA256 tokens. Operators
        // can set PROJECTR_SHIELD_SECRET (passed to managed servers by the
        // orchestrator). Otherwise a random per-install secret is generated once
        // and stored in redb. There is no hardcoded default secret.
        let token_secret = std::env::var("PROJECTR_SHIELD_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                registry
                    .kv_get(KvTable::RuntimeMeta, "shield_secret")
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| {
                let secret = format!("pr_shield_{}", Uuid::new_v4().simple());
                let _ = registry.kv_put(KvTable::RuntimeMeta, "shield_secret", &secret);
                secret
            });

        let stored_admin_token = registry
            .kv_get(KvTable::RuntimeMeta, "admin_token")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let env_admin_token = std::env::var("PROJECTR_ADMIN_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("PROJECTR_ADMIN_API_KEY")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
        // A pinned key in SQLite stays in place across temporary env overrides
        // and key rotation. Only a generated first-start token is persisted, so
        // the portal and admin site share it after restarts.
        let admin_token = match (env_admin_token, stored_admin_token) {
            (Some(env), _) => env,
            (None, Some(stored)) => stored,
            (None, None) => {
                let token = format!("pr_admin_{}", Uuid::new_v4().simple());
                tracing::info!("[ProjectR-Backend] Generated admin dashboard token: {token}");
                let _ = registry.kv_put(KvTable::RuntimeMeta, "admin_token", &token);
                token
            }
        };

        // Export the resolved secret to child processes (headless game servers)
        // so they validate the same session tokens. A host-provided env value is
        // kept as-is.
        if std::env::var("PROJECTR_SHIELD_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_none()
        {
            std::env::set_var("PROJECTR_SHIELD_SECRET", &token_secret);
        }

        let engine = ShieldEngine::new(ac_cfg, token_secret.as_bytes());

        // Restore manual moderation bans saved in redb.
        let mut bans = HashMap::new();
        if let Ok(rows) = registry.kv_list(KvTable::Bans) {
            for (_, raw) in rows {
                if let Ok(entry) = serde_json::from_str::<BanEntry>(&raw) {
                    engine.ban(&entry.account_id, &entry.reason);
                    bans.insert(entry.account_id.to_ascii_lowercase(), entry);
                }
            }
        }

        Arc::new(Self {
            engine,
            registry,
            admin_token,
            bans: Mutex::new(bans),
            heartbeats: Mutex::new(HashMap::new()),
            crashes: Mutex::new(Vec::new()),
        })
    }

    pub fn now_unix_ms() -> i64 {
        Utc::now().timestamp_millis()
    }

    pub fn anticheat_enabled(&self) -> bool {
        self.engine.config().effective_enabled()
    }

    /// Evaluate one heartbeat and update the player snapshot. An automatic ban
    /// verdict is persisted like a moderation ban. When automatic anti-cheat is
    /// disabled, the engine returns allow and no automatic ban happens.
    pub fn record_heartbeat(&self, report: &HeartbeatReport) -> Verdict {
        let now_ms = Self::now_unix_ms();
        let verdict = self.engine.evaluate(report, now_ms);
        {
            let mut guard = self.heartbeats.lock().unwrap();
            guard.insert(
                report.account_id.clone(),
                PlayerHeartbeat {
                    account_id: report.account_id.clone(),
                    platform: verdict.platform.clone(),
                    platform_icon: verdict.platform_icon.clone(),
                    mode: verdict.mode.clone(),
                    playlist: report.mode.clone(),
                    build_version: report.build_version.clone(),
                    source: if report.source.is_empty() {
                        "client".to_string()
                    } else {
                        report.source.clone()
                    },
                    allowed: verdict.allowed,
                    action: verdict.action.clone(),
                    suspicion: verdict.suspicion,
                    flags: verdict.flags.iter().map(|f| f.code.clone()).collect(),
                    last_seen_unix_ms: now_ms,
                },
            );
            if guard.len() > 2048 {
                let cutoff = now_ms - 15 * 60 * 1000;
                guard.retain(|_, hb| hb.last_seen_unix_ms >= cutoff);
            }
        }
        if verdict.action == "ban" && !self.engine.is_banned(&report.account_id) {
            let detail = verdict
                .flags
                .iter()
                .map(|f| f.code.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            self.ban(&report.account_id, &format!("Automatic ban: {detail}"));
        }
        verdict
    }

    pub fn players_snapshot(&self) -> Vec<PlayerHeartbeat> {
        let mut players: Vec<PlayerHeartbeat> =
            self.heartbeats.lock().unwrap().values().cloned().collect();
        players.sort_by_key(|a| std::cmp::Reverse(a.last_seen_unix_ms));
        players
    }

    /// Manual moderation ban or automatic ban. Both are persisted in redb.
    pub fn ban(&self, account_id: &str, reason: &str) -> BanEntry {
        let key = account_id.to_ascii_lowercase();
        self.engine.ban(account_id, reason);
        let entry = BanEntry {
            account_id: account_id.to_string(),
            reason: reason.to_string(),
            banned_at_unix: Utc::now().timestamp(),
        };
        self.bans.lock().unwrap().insert(key.clone(), entry.clone());
        if let Ok(raw) = serde_json::to_string(&entry) {
            let _ = self.registry.kv_put(KvTable::Bans, &key, &raw);
        }
        entry
    }

    pub fn unban(&self, account_id: &str) -> bool {
        let key = account_id.to_ascii_lowercase();
        self.engine.unban(account_id);
        self.engine.reset_suspicion(account_id);
        let existed = self.bans.lock().unwrap().remove(&key).is_some();
        let _ = self.registry.kv_delete(KvTable::Bans, &key);
        existed
    }

    pub fn is_banned(&self, account_id: &str) -> bool {
        self.engine.is_banned(account_id)
    }

    pub fn bans(&self) -> Vec<BanEntry> {
        let mut list: Vec<BanEntry> = self.bans.lock().unwrap().values().cloned().collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.banned_at_unix));
        list
    }

    pub fn record_crash(&self, mut payload: Value) -> String {
        let id = Uuid::new_v4().to_string();
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("id".to_string(), json!(id));
            obj.insert("receivedAt".to_string(), json!(Utc::now().to_rfc3339()));
        }
        let mut guard = self.crashes.lock().unwrap();
        guard.insert(0, payload);
        guard.truncate(100);
        id
    }

    pub fn crashes(&self) -> Vec<Value> {
        self.crashes.lock().unwrap().clone()
    }

    /// Validate admin credentials: bearer/header/query raw admin API key,
    /// `PROJECTR_ADMIN_API_KEY` from `.env`, or a short-lived admin JWT.
    pub fn is_admin(&self, headers: &HeaderMap, query_token: Option<&str>) -> bool {
        crate::security::is_admin_for_runtime(self, headers, query_token)
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn detect_platform(headers: &HeaderMap, explicit: Option<&str>) -> Platform {
    let hint = explicit
        .filter(|s| !s.trim().is_empty())
        .or_else(|| header_str(headers, "x-projectr-platform"));
    if let Some(h) = hint {
        if let Some(p) = Platform::from_id(h) {
            return p;
        }
    }
    let ua = header_str(headers, "user-agent").unwrap_or("");
    match Platform::detect(ua, hint) {
        Platform::Other => Platform::from_id(ua).unwrap_or(Platform::Other),
        p => p,
    }
}

fn valid_account_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `POST /api/projectr/shield/session` — issue a signed session token.
/// Body: `{ "accountId": "...", "platform": "optional id or UA" }`.
///
/// The caller must prove ownership of `accountId` with either the admin bearer
/// token (local operator/relay) or a live account session/OAuth token issued
/// for that same account. Anonymous callers cannot mint tokens for any account.
pub async fn post_session(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let account_id = payload
        .get("accountId")
        .or_else(|| payload.get("account_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser")
        .trim()
        .to_string();
    if !valid_account_id(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    if !state.shield.is_admin(&headers, None) {
        let Some(token) = crate::bearer_token(&headers) else {
            return api_error(
                StatusCode::UNAUTHORIZED,
                "Account session token or admin bearer token required.",
            )
            .into_response();
        };
        match crate::token_owner(&state, token) {
            Some(owner) if owner.eq_ignore_ascii_case(&account_id) => {}
            Some(_) => {
                return api_error(
                    StatusCode::FORBIDDEN,
                    "Bearer token is not bound to this accountId.",
                )
                .into_response();
            }
            None => {
                return api_error(
                    StatusCode::UNAUTHORIZED,
                    "Invalid or expired account session token.",
                )
                .into_response();
            }
        }
    }
    if state.shield.is_banned(&account_id) {
        return api_error(
            StatusCode::FORBIDDEN,
            "Account is banned by ProjectR-Shield.",
        )
        .into_response();
    }
    let explicit = payload.get("platform").and_then(|v| v.as_str());
    let platform = detect_platform(&headers, explicit);
    let now = Utc::now().timestamp();
    let issued: IssuedToken = state.shield.engine.issue_token(&account_id, platform, now);
    let _ = state.store.get_or_create_account(&account_id, &account_id);
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "platform": issued.platform,
            "platformName": platform.display_name(),
            "platformIcon": platform.icon(),
            "mode": issued.mode,
            "token": issued.token,
            "expiresAtUnix": issued.expires_at_unix,
            "ttlSeconds": state.shield.engine.config().token_ttl_secs,
            "anticheatEnabled": state.shield.anticheat_enabled(),
        })),
    )
        .into_response()
}

/// `POST /api/projectr/shield/heartbeat` — evaluate one client/console heartbeat
/// from any platform or hardware type. Only cheat signals can flag it.
pub async fn post_heartbeat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if body.len() > 256 * 1024 {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Heartbeat payload is too large.",
        )
        .into_response();
    }
    let mut report: HeartbeatReport = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid heartbeat JSON: {err}"),
            )
            .into_response()
        }
    };
    report.account_id = report.account_id.trim().to_string();
    if report.account_id.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "accountId is required.").into_response();
    }
    if !valid_account_id(&report.account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    if report.platform.trim().is_empty() {
        report.platform = detect_platform(&headers, None).id().to_string();
    }
    // A heartbeat can score and auto-ban an account, so the signed session
    // token must verify for this exact account and platform before anything is
    // recorded. Invalid or missing tokens are rejected without touching state.
    let platform = Platform::detect(
        &report.platform,
        Platform::from_id(&report.platform).map(|_| report.platform.as_str()),
    );
    let now_unix = Utc::now().timestamp();
    if report.session_token.trim().is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": "Signed session token required.",
                "allowed": false,
                "action": "reject",
                "tokenOk": false
            })),
        )
            .into_response();
    }
    if let Err(why) = state.shield.engine.verify_token(
        &report.session_token,
        &report.account_id,
        platform,
        now_unix,
        false,
    ) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": why,
                "allowed": false,
                "action": "reject",
                "tokenOk": false
            })),
        )
            .into_response();
    }
    let verdict = state.shield.record_heartbeat(&report);
    (StatusCode::OK, Json(json!(verdict))).into_response()
}

/// `GET /api/projectr/shield/scores` — admin-only suspicion snapshot,
/// heartbeats and bans.
pub async fn get_scores(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    Json(json!({
        "enabled": state.shield.anticheat_enabled(),
        "suspicion": state.shield.engine.suspicion_snapshot(),
        "players": state.shield.players_snapshot(),
        "bans": state.shield.bans(),
        "kickThreshold": state.shield.engine.config().scoring.kick_threshold,
        "banThreshold": state.shield.engine.config().scoring.ban_threshold,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Manual moderation bans and crash reports
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanRequest {
    #[serde(alias = "account_id")]
    pub account_id: String,
    #[serde(default)]
    pub reason: String,
}

/// `POST /api/projectr/shield/ban` — admin-only manual moderation ban.
pub async fn post_ban(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<BanRequest>,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    if req.account_id.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "accountId is required.").into_response();
    }
    let reason = if req.reason.trim().is_empty() {
        "Banned by admin".to_string()
    } else {
        req.reason.clone()
    };
    let entry = state.shield.ban(req.account_id.trim(), &reason);
    (StatusCode::OK, Json(json!({ "ok": true, "ban": entry }))).into_response()
}

/// `DELETE /api/projectr/shield/ban/:account_id` — admin only.
pub async fn delete_ban(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let removed = state.shield.unban(&account_id);
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "removed": removed, "accountId": account_id })),
    )
        .into_response()
}

/// `POST /api/projectr/shield/crash` — game server crash reports.
pub async fn post_crash(State(state): State<Arc<AppState>>, body: Bytes) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&body) }));
    let id = state.shield.record_crash(payload);
    (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response()
}

/// `GET /api/projectr/shield/crashes` — admin only.
pub async fn get_crashes(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    Json(json!({ "crashes": state.shield.crashes() })).into_response()
}

// ---------------------------------------------------------------------------
// Bridge endpoints
// ---------------------------------------------------------------------------

fn bridge_inputs(state: &AppState) -> (String, String) {
    let host = effective_advertised_host(state);
    let lan_ip = state
        .lan_host_ip
        .read()
        .ok()
        .map(|g| g.clone())
        .filter(|ip| !ip.trim().is_empty())
        .unwrap_or_else(|| state.config.bridge.lan_ip.clone());
    let lan_ip = if lan_ip.trim().is_empty() {
        "127.0.0.1".to_string()
    } else {
        lan_ip
    };
    (host, lan_ip)
}

fn plan_for(state: &AppState, platform: &str) -> Result<ConnectionPlan, String> {
    let (host, lan_ip) = bridge_inputs(state);
    build_connection_plan(
        platform,
        &host,
        state.config.network.http_eos_port,
        state.config.network.xmpp_ws_port,
        state.config.network.admin_api_port,
        state.config.network.gameserver_udp_port,
        &lan_ip,
    )
}

/// `GET /api/projectr/bridge/plan/:platform`
pub async fn bridge_plan(
    Path(platform): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match plan_for(&state, &platform) {
        Ok(plan) => (StatusCode::OK, Json(json!(plan))).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

/// `GET /api/projectr/bridge/plans`
pub async fn bridge_plans(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut plans = Vec::new();
    for target in [
        "windows_pc_handheld",
        "virtual_machine",
        "linux_steam_deck",
        "mac_apple_silicon",
        "xbox_dev_mode",
        "ps4_ps5_jb",
        "ios",
        "android",
    ] {
        if let Ok(plan) = plan_for(&state, target) {
            plans.push(plan);
        }
    }
    Json(json!({ "plans": plans }))
}

/// `GET /api/projectr/bridge/rootca.crt`
pub async fn bridge_root_ca(State(state): State<Arc<AppState>>) -> Response {
    let cert_dir = std::path::Path::new(&state.config.bridge.cert_dir);
    match CertAuthority::load_or_create(cert_dir) {
        Ok(ca) => (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    "application/x-x509-ca-cert".to_string(),
                ),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"ProjectR_RootCA.crt\"".to_string(),
                ),
            ],
            ca.root_ca_pem().to_string(),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `GET /api/projectr/bridge/hosts`
pub async fn bridge_hosts(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (_, lan_ip) = bridge_inputs(&state);
    let mut body = format!("# ProjectR hosts entries for {lan_ip}\n");
    for line in hosts_file_lines(&lan_ip) {
        body.push_str(&line);
        body.push('\n');
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

/// `GET /api/projectr/bridge/status`
pub async fn bridge_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (host, lan_ip) = bridge_inputs(&state);
    let b = &state.config.bridge;
    let cert_exists = std::path::Path::new(&b.cert_dir)
        .join(project_r_shield::platform_bridge::ROOT_CA_FILE)
        .exists();
    let bridge_enabled = b.enabled
        || state
            .bridge_active
            .load(std::sync::atomic::Ordering::Relaxed);
    Json(json!({
        "enabled": bridge_enabled,
        "runtimeActive": state.bridge_active.load(std::sync::atomic::Ordering::Relaxed),
        "bindAddress": b.bind_address,
        "lanIp": lan_ip,
        "advertisedHost": host,
        "dnsPort": b.dns_port,
        "httpPort": b.http_port,
        "httpsPort": b.https_port,
        "upstreamDns": b.upstream_dns,
        "certDir": b.cert_dir,
        "rootCaPresent": cert_exists,
        "rootCaUrl": "/api/projectr/bridge/rootca.crt",
        "targets": [
            "windows_pc_handheld",
            "virtual_machine",
            "linux_steam_deck",
            "mac_apple_silicon",
            "xbox_dev_mode",
            "ps4_ps5_jb",
            "ios",
            "android"
        ],
        "normalizeCheck": normalize_target("xbox").ok(),
        "normalizeVmCheck": normalize_target("virtual_machine").ok(),
    }))
}

/// Start the DNS + HTTP/HTTPS bridge when enabled in `[bridge]`.
pub async fn maybe_start_bridge(state: Arc<AppState>) {
    let b = &state.config.bridge;
    if !b.enabled {
        return;
    }
    let bind: std::net::IpAddr = b
        .bind_address
        .parse()
        .unwrap_or(std::net::IpAddr::from([0, 0, 0, 0]));
    let lan_ip: std::net::IpAddr = {
        let (_, lan) = bridge_inputs(&state);
        lan.parse()
            .unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]))
    };
    let backend: std::net::SocketAddr = format!("127.0.0.1:{}", state.config.network.http_eos_port)
        .parse()
        .expect("backend addr");
    let upstream: std::net::SocketAddr = b
        .upstream_dns
        .parse()
        .unwrap_or_else(|_| "1.1.1.1:53".parse().unwrap());
    match project_r_shield::platform_bridge::start_bridge(
        lan_ip,
        std::net::SocketAddr::new(bind, b.dns_port),
        std::net::SocketAddr::new(bind, b.http_port),
        std::net::SocketAddr::new(bind, b.https_port),
        backend,
        upstream,
        &b.cert_dir,
    )
    .await
    {
        Ok(handles) => {
            state
                .bridge_active
                .store(true, std::sync::atomic::Ordering::Relaxed);
            info!(
                "[ProjectR-Bridge] DNS {}:{} -> {}, HTTP :{}, HTTPS :{} -> {} (Root CA in {})",
                bind,
                b.dns_port,
                lan_ip,
                b.http_port,
                b.https_port,
                backend,
                handles.ca.cert_dir().display()
            );
            // Keep handles alive for the life of the process.
            std::mem::forget(handles);
        }
        Err(err) => warn!("[ProjectR-Bridge] Failed to start LAN bridge: {err}"),
    }
}
