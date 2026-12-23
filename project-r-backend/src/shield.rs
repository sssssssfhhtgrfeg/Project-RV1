//! ProjectR-Shield runtime for the backend: signed session tokens, heartbeat
//! evaluation, bans, crash reports and the multi-platform bridge endpoints.

use crate::registry::KvTable;
use crate::{api_error, effective_advertised_host, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use project_r_shield::platform_bridge::{
    build_connection_plan, hosts_file_lines, normalize_target, CertAuthority, ConnectionPlan,
};
use project_r_shield::{
    AnticheatConfig, BanEntry, HeartbeatReport, IssuedToken, Platform, ShieldEngine, Verdict,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use uuid::Uuid;

const DEFAULT_LOCAL_SHIELD_SECRET: &str = "projectr_local_shield_secret_v1";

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

pub struct ShieldRuntime {
    pub engine: ShieldEngine,
    pub registry: Arc<crate::registry::RegistryStore>,
    pub token_secret: Vec<u8>,
    pub admin_token: String,
    pub heartbeats: Mutex<HashMap<String, PlayerHeartbeat>>,
    pub crashes: Mutex<Vec<Value>>,
}

impl ShieldRuntime {
    pub fn new(config: &project_r_shared::ProjectRConfig, registry: Arc<crate::registry::RegistryStore>) -> Arc<Self> {
        let ac = &config.anticheat;
        let ac_cfg = AnticheatConfig::load_or_default(std::path::Path::new(&ac.config_file));
        // The C++ game server validates the same HMAC-SHA256 tokens, so the
        // default key is the shared local constant. Operators can override it
        // with PROJECTR_SHIELD_SECRET (passed to managed servers by the
        // orchestrator).
        let token_secret = std::env::var(&ac.token_secret_env)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                let _ = registry.kv_put(KvTable::RuntimeMeta, "shield_secret", DEFAULT_LOCAL_SHIELD_SECRET);
                DEFAULT_LOCAL_SHIELD_SECRET.to_string()
            });

        let admin_token = std::env::var(&ac.admin_token_env)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                registry
                    .kv_get(KvTable::RuntimeMeta, "admin_token")
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| {
                let token = format!("pr_admin_{}", Uuid::new_v4().simple());
                let _ = registry.kv_put(KvTable::RuntimeMeta, "admin_token", &token);
                tracing::info!("[ProjectR-Backend] Generated admin dashboard token: {token}");
                token
            });

        let engine = ShieldEngine::new(ac_cfg, token_secret.as_bytes());
        let token_secret_bytes = token_secret.as_bytes().to_vec();
        // Restore bans saved in redb.
        if let Ok(rows) = registry.kv_list(KvTable::Bans) {
            for (_, raw) in rows {
                if let Ok(entry) = serde_json::from_str::<BanEntry>(&raw) {
                    engine.ban(&entry.account_id, &entry.reason);
                }
            }
        }
        Arc::new(Self {
            engine,
            registry,
            token_secret: token_secret_bytes,
            admin_token,
            heartbeats: Mutex::new(HashMap::new()),
            crashes: Mutex::new(Vec::new()),
        })
    }

    pub fn now_unix_ms() -> i64 {
        Utc::now().timestamp_millis()
    }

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
                    source: if report.source.is_empty() { "client".to_string() } else { report.source.clone() },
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
        let mut players: Vec<PlayerHeartbeat> = self.heartbeats.lock().unwrap().values().cloned().collect();
        players.sort_by(|a, b| b.last_seen_unix_ms.cmp(&a.last_seen_unix_ms));
        players
    }

    pub fn ban(&self, account_id: &str, reason: &str) -> BanEntry {
        self.engine.ban(account_id, reason);
        let entry = self
            .engine
            .bans()
            .into_iter()
            .find(|b| b.account_id.eq_ignore_ascii_case(account_id))
            .unwrap_or(BanEntry {
                account_id: account_id.to_string(),
                reason: reason.to_string(),
                banned_at_unix: Utc::now().timestamp(),
            });
        if let Ok(raw) = serde_json::to_string(&entry) {
            let _ = self.registry.kv_put(KvTable::Bans, &entry.account_id.to_ascii_lowercase(), &raw);
        }
        entry
    }

    pub fn unban(&self, account_id: &str) -> bool {
        let key = account_id.to_ascii_lowercase();
        let existed = self.engine.is_banned(account_id);
        self.engine.unban(account_id);
        let _ = self.registry.kv_delete(KvTable::Bans, &key);
        existed
    }

    pub fn bans(&self) -> Vec<BanEntry> {
        let mut list = self.engine.bans();
        list.sort_by(|a, b| b.banned_at_unix.cmp(&a.banned_at_unix));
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

    /// Validate the admin bearer token (header or `?token=` query value).
    pub fn is_admin(&self, headers: &HeaderMap, query_token: Option<&str>) -> bool {
        if let Some(t) = query_token {
            if !t.is_empty() && constant_time_eq(t.as_bytes(), self.admin_token.as_bytes()) {
                return true;
            }
        }
        if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
            let token = auth.trim().strip_prefix("Bearer ").or_else(|| auth.trim().strip_prefix("bearer ")).unwrap_or("").trim();
            if !token.is_empty() && constant_time_eq(token.as_bytes(), self.admin_token.as_bytes()) {
                return true;
            }
        }
        if let Some(t) = headers.get("x-admin-token").and_then(|v| v.to_str().ok()) {
            if !t.is_empty() && constant_time_eq(t.as_bytes(), self.admin_token.as_bytes()) {
                return true;
            }
        }
        false
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn detect_platform(headers: &HeaderMap, explicit: Option<&str>) -> Platform {
    let hint = explicit
        .filter(|s| !s.trim().is_empty())
        .or_else(|| header_str(headers, "x-projectr-platform"));
    let ua = header_str(headers, "user-agent").unwrap_or("");
    if let Some(h) = hint {
        if let Some(p) = Platform::from_id(h) {
            return p;
        }
    }
    Platform::detect(ua, hint)
}

/// `POST /api/projectr/shield/session` — issue a signed session token.
/// Body: `{ "accountId": "...", "platform": "optional id or UA" }`.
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
        .to_string();
    if state.shield.engine.is_banned(&account_id) {
        return api_error(StatusCode::FORBIDDEN, "Account is banned by ProjectR-Shield.").into_response();
    }
    let explicit = payload.get("platform").and_then(|v| v.as_str());
    let platform = detect_platform(&headers, explicit);
    let now = Utc::now().timestamp();
    let issued: IssuedToken = state.shield.engine.issue_token(&account_id, platform, now);
    // Ensure the vault exists so console/PC accounts land in redb immediately.
    let _ = state.store.get_or_create_account(&account_id, &account_id);
    (StatusCode::OK, Json(json!({
        "accountId": account_id,
        "platform": issued.platform,
        "platformName": platform.display_name(),
        "platformIcon": platform.icon(),
        "mode": issued.mode,
        "token": issued.token,
        "expiresAtUnix": issued.expires_at_unix,
        "ttlSeconds": state.shield.engine.config().token_ttl_secs,
    })))
    .into_response()
}

/// `POST /api/projectr/shield/heartbeat` — evaluate one client/console heartbeat.
pub async fn post_heartbeat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let mut report: HeartbeatReport = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, format!("Invalid heartbeat JSON: {err}")).into_response(),
    };
    if report.account_id.trim().is_empty() {
        report.account_id = "ProjectR_OfflineUser".to_string();
    }
    // Fill the platform from headers when the body does not carry one.
    if report.platform.trim().is_empty() {
        report.platform = detect_platform(&headers, None).id().to_string();
    }
    let verdict = state.shield.record_heartbeat(&report);
    (StatusCode::OK, Json(json!(verdict))).into_response()
}

/// `GET /api/projectr/shield/scores` — suspicion snapshot, heartbeats, bans.
pub async fn get_scores(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(json!({
        "suspicion": state.shield.engine.suspicion_snapshot(),
        "players": state.shield.players_snapshot(),
        "bans": state.shield.bans(),
        "kickThreshold": state.shield.engine.config().scoring.kick_threshold,
        "banThreshold": state.shield.engine.config().scoring.ban_threshold,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanRequest {
    #[serde(alias = "account_id")]
    pub account_id: String,
    #[serde(default)]
    pub reason: String,
}

/// `POST /api/projectr/shield/ban` — admin only.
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
    let reason = if req.reason.trim().is_empty() { "Banned by admin".to_string() } else { req.reason.clone() };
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
    state.shield.engine.reset_suspicion(&account_id);
    (StatusCode::OK, Json(json!({ "ok": true, "removed": removed, "accountId": account_id }))).into_response()
}

/// `POST /api/projectr/shield/crash` — game server crash reports.
pub async fn post_crash(State(state): State<Arc<AppState>>, body: Bytes) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&body) }));
    let id = state.shield.record_crash(payload);
    (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response()
}

/// `GET /api/projectr/shield/crashes` — admin only.
pub async fn get_crashes(State(state): State<Arc<AppState>>, headers: HeaderMap) -> impl IntoResponse {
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
    let lan_ip = if lan_ip.trim().is_empty() { "127.0.0.1".to_string() } else { lan_ip };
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
pub async fn bridge_plan(Path(platform): Path<String>, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match plan_for(&state, &platform) {
        Ok(plan) => (StatusCode::OK, Json(json!(plan))).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

/// `GET /api/projectr/bridge/plans`
pub async fn bridge_plans(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut plans = Vec::new();
    for target in ["windows_pc_handheld", "linux_steam_deck", "mac_apple_silicon", "xbox_dev_mode", "ps4_ps5_jb", "ios", "android"] {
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
                (header::CONTENT_TYPE, "application/x-x509-ca-cert".to_string()),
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
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
}

/// `GET /api/projectr/bridge/status`
pub async fn bridge_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (host, lan_ip) = bridge_inputs(&state);
    let b = &state.config.bridge;
    let cert_exists = std::path::Path::new(&b.cert_dir).join(project_r_shield::platform_bridge::ROOT_CA_FILE).exists();
    let bridge_enabled = b.enabled || state.bridge_active.load(std::sync::atomic::Ordering::Relaxed);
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
        "targets": ["windows_pc_handheld", "linux_steam_deck", "mac_apple_silicon", "xbox_dev_mode", "ps4_ps5_jb", "ios", "android"],
        "normalizeCheck": normalize_target("xbox").ok(),
    }))
}

/// Start the DNS + HTTP/HTTPS bridge when enabled in `[bridge]`.
pub async fn maybe_start_bridge(state: Arc<AppState>) {
    let b = &state.config.bridge;
    if !b.enabled {
        return;
    }
    let bind: std::net::IpAddr = b.bind_address.parse().unwrap_or(std::net::IpAddr::from([0, 0, 0, 0]));
    let lan_ip: std::net::IpAddr = {
        let (_, lan) = bridge_inputs(&state);
        lan.parse().unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]))
    };
    let backend: std::net::SocketAddr = format!("127.0.0.1:{}", state.config.network.http_eos_port)
        .parse()
        .expect("backend addr");
    let upstream: std::net::SocketAddr = b.upstream_dns.parse().unwrap_or_else(|_| "1.1.1.1:53".parse().unwrap());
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
            state.bridge_active.store(true, std::sync::atomic::Ordering::Relaxed);
            info!(
                "[ProjectR-Bridge] DNS {}:{} -> {}, HTTP :{}, HTTPS :{} -> {} (Root CA in {})",
                bind, b.dns_port, lan_ip, b.http_port, b.https_port, backend, handles.ca.cert_dir().display()
            );
            // Keep handles alive for the life of the process.
            std::mem::forget(handles);
        }
        Err(err) => warn!("[ProjectR-Bridge] Failed to start LAN bridge: {err}"),
    }
}
