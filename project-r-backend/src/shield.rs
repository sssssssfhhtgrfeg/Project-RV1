//! ProjectR-Shield runtime for the backend: loopback isolation status,
//! manual moderation bans, crash reports and the multi-platform bridge.
//!
//! Project R has no anti-cheat engine: there are no heartbeats, suspicion
//! scores, module scans, speed checks, or automatic bans.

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
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BanEntry {
    pub account_id: String,
    pub reason: String,
    pub banned_at_unix: i64,
}

pub struct ShieldRuntime {
    pub registry: Arc<crate::registry::RegistryStore>,
    pub admin_token: String,
    pub bans: Mutex<HashMap<String, BanEntry>>,
    pub crashes: Mutex<Vec<Value>>,
}

impl ShieldRuntime {
    pub fn new(registry: Arc<crate::registry::RegistryStore>) -> Arc<Self> {
        let admin_token = std::env::var("PROJECTR_ADMIN_TOKEN")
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

        // Restore manual moderation bans saved in redb.
        let mut bans = HashMap::new();
        if let Ok(rows) = registry.kv_list(KvTable::Bans) {
            for (_, raw) in rows {
                if let Ok(entry) = serde_json::from_str::<BanEntry>(&raw) {
                    bans.insert(entry.account_id.to_ascii_lowercase(), entry);
                }
            }
        }

        Arc::new(Self {
            registry,
            admin_token,
            bans: Mutex::new(bans),
            crashes: Mutex::new(Vec::new()),
        })
    }

    /// Manual moderation ban. This is not tied to any automatic anti-cheat.
    pub fn ban(&self, account_id: &str, reason: &str) -> BanEntry {
        let key = account_id.to_ascii_lowercase();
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
        let existed = self.bans.lock().unwrap().remove(&key).is_some();
        let _ = self.registry.kv_delete(KvTable::Bans, &key);
        existed
    }

    pub fn bans(&self) -> Vec<BanEntry> {
        let mut list: Vec<BanEntry> = self.bans.lock().unwrap().values().cloned().collect();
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
            let token = auth
                .trim()
                .strip_prefix("Bearer ")
                .or_else(|| auth.trim().strip_prefix("bearer "))
                .unwrap_or("")
                .trim();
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
