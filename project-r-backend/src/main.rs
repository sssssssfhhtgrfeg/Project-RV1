mod accounts;
mod admin;
mod admin_packs;
mod arena;
mod arena_rewards;
mod auto_update;
mod backport_scanner;
mod campaign;
mod catalog;
mod companion;
mod console_bridge;
mod cosmetic_locks;
mod cosmetics_sync;
mod creative;
mod db;
mod discord_auth;
#[allow(dead_code)]
mod era_catalog;
mod events;
mod fncs;
mod fortforge;
mod gs_manager;
mod matches;
mod mcp;
#[allow(dead_code)]
mod middleware;
mod orchestrator;
mod passes;
mod permanent_shop;
mod portal_profile;
mod progression;
mod registry;
mod replay_library;
mod replays;
mod routes;
mod season_timeline;
mod security;
mod shield;
mod shop;
mod shop_ai;
#[allow(dead_code)]
mod shop_engine;
mod social;
mod stateful;
#[allow(dead_code)]
mod timeline;
mod tournaments;
mod winterfest;
mod xmpp;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::middleware as axum_middleware;
use axum::response::IntoResponse;
use axum::routing::{any, delete, get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use db::VaultStore;
use project_r_shared::auto_update::AutoUpdateManifest;
use project_r_shared::universe::PassKind;
use project_r_shared::{
    generate_device_engine_ini, is_private_lan_ipv4, season_num_from_version,
    supported_season_presets, AccountVault, AdminLockerCommand, AdminModeToggleRequest,
    AdminSeasonRequest, LauncherRemoteRequest, LauncherRemoteState, LockerV4Loadout,
    LockerV4SlotEntry, MatchRewardRequest, McpItem, McpProfileId, ProjectRConfig,
    PurchaseCatalogRequest, RefundMtxRequest, ShieldIntegrityReport, ShieldStatus,
    ShieldTelemetryEvent, StorageMode, TargetDevicePlatform, VariantSelection,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path as StdPath;
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tracing::{error, info};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    config: ProjectRConfig,
    store: Arc<VaultStore>,
    xmpp_tx: broadcast::Sender<String>,
    xmpp_hub: Arc<xmpp::presence::XmppHub>,
    xmpp_access_tokens: Arc<RwLock<HashMap<String, i64>>>,
    /// Account ID bound to each issued session/OAuth token. Used to prove
    /// account ownership before issuing a signed shield session token.
    token_owners: Arc<RwLock<HashMap<String, String>>>,
    active_build_version: Arc<RwLock<String>>,
    remote_launcher: Arc<RwLock<LauncherRemoteState>>,
    target_device: Arc<RwLock<TargetDevicePlatform>>,
    lan_host_ip: Arc<RwLock<String>>,
    registry: Arc<registry::RegistryStore>,
    social: Arc<social::SocialService>,
    shield: Arc<shield::ShieldRuntime>,
    orchestrator: Arc<orchestrator::Orchestrator>,
    bridge_active: Arc<std::sync::atomic::AtomicBool>,
    companion: Arc<companion::CompanionRuntime>,
    auto_update: Arc<RwLock<Arc<AutoUpdateManifest>>>,
    catalog_cache: Arc<RwLock<Option<(String, axum::body::Bytes)>>>,
    console_bridge: Arc<console_bridge::ConsoleBridge>,
    /// Serializes storefront refresh, custom-shop writes, and manual rotates so
    /// a stale auto refresh cannot overwrite a just-saved custom shop.
    storefront_lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone)]
struct RouterState(Arc<AppState>);

impl axum::extract::FromRef<RouterState> for Arc<AppState> {
    fn from_ref(state: &RouterState) -> Self {
        state.0.clone()
    }
}

impl axum::extract::FromRef<RouterState> for Arc<xmpp::presence::XmppHub> {
    fn from_ref(state: &RouterState) -> Self {
        state.0.xmpp_hub.clone()
    }
}

/// Explicitly advertised client build (header or Release-version UA), or
/// `None` when the caller did not advertise a build.
fn explicit_client_build(headers: &HeaderMap) -> Option<String> {
    if let Some(hdr) = headers
        .get("x-projectr-build")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return Some(hdr.to_string());
    }
    headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .and_then(project_r_shared::era::parse_build_version)
        .map(|parsed| parsed.version_string())
}

fn extract_client_version(headers: &HeaderMap, state: &AppState) -> String {
    if let Some(hdr) = headers
        .get("x-projectr-build")
        .and_then(|v| v.to_str().ok())
    {
        if project_r_shared::accept_build_version(hdr.trim()) {
            return hdr.trim().to_string();
        }
    }
    if let Some(ua) = headers.get("user-agent").and_then(|v| v.to_str().ok()) {
        let ua_lower = ua.to_ascii_lowercase();
        if ua_lower.contains("cert") && ua_lower.contains("-cl-") {
            return "Cert".to_string();
        }
        if let Some(idx) = ua.find("Release-") {
            let rest = &ua[idx + "Release-".len()..];
            let ver: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !ver.is_empty() && project_r_shared::accept_build_version(&ver) {
                return ver;
            }
        }
    }
    state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone())
}

fn issue_access_token(state: &AppState, account_id: &str) -> Result<(String, i64, String), String> {
    // Offline-issued tokens carry an explicit prefix so the online storage
    // boundary can reject them with 403 OFFLINE_MODE_TOKEN_REJECTED even if a
    // token registry is ever shared.
    let prefix = match state.config.storage.effective_mode(&state.config.project) {
        project_r_shared::StorageMode::OfflineLocal => timeline::clock::OFFLINE_TOKEN_PREFIX,
        project_r_shared::StorageMode::OnlineMultiplayer => "projectr_token_",
    };
    let token = format!("{prefix}{}", Uuid::new_v4());
    let expires_at = Utc::now() + chrono::Duration::hours(8);
    let expires_at_unix = expires_at.timestamp();
    {
        let mut tokens = state
            .xmpp_access_tokens
            .write()
            .map_err(|_| "XMPP access-token registry is unavailable".to_string())?;
        let now = Utc::now().timestamp();
        tokens.retain(|_, expiry| *expiry > now);
        while tokens.len() >= 5000 {
            let oldest_token = tokens
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(token, _)| token.clone());
            if let Some(oldest_token) = oldest_token {
                tokens.remove(&oldest_token);
            } else {
                break;
            }
        }
        tokens.insert(token.clone(), expires_at_unix);
        if let Ok(mut owners) = state.token_owners.write() {
            owners.retain(|tok, _| tokens.contains_key(tok));
            owners.insert(token.clone(), account_id.trim().to_string());
        }
    }
    Ok((token, expires_at_unix, expires_at.to_rfc3339()))
}

fn access_token_expiry(state: &AppState, token: &str) -> Option<i64> {
    state
        .xmpp_access_tokens
        .read()
        .ok()?
        .get(token)
        .copied()
        .filter(|expires_at| *expires_at > Utc::now().timestamp())
}

/// Extract a bearer token from `Authorization: Bearer <token>`.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(char::is_whitespace)?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token)
}

/// Return the lowercase account ID bound to a live session/OAuth token or a
/// signed Discord session JWT.
pub(crate) fn token_owner(state: &AppState, token: &str) -> Option<String> {
    if let Some(claims) = security::verify_session_jwt(state, token) {
        return Some(claims.sub);
    }
    access_token_expiry(state, token)?;
    state.token_owners.read().ok()?.get(token).cloned()
}

fn token_display_name(state: &AppState, account_id: &str) -> String {
    let raw = state
        .store
        .discord_get_by_account_id(account_id)
        .ok()
        .flatten()
        .map(|link| link.display_name)
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            state
                .store
                .get_account(account_id)
                .ok()
                .flatten()
                .map(|vault| vault.display_name)
        })
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "ProjectRUser".to_string());
    crate::discord_auth::sanitize_display_name(&raw, "ProjectRUser")
}

fn api_error(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(json!({ "error": msg.into() })))
}

/// EOS / Caldera compatibility stubs. The hook redirects Epic Online
/// Services and Caldera hosts here; clients need a valid JSON 200 response so
/// login and telemetry do not stall.
async fn eos_caldera_stub() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "stub": true,
            "service": "projectr-eos-caldera"
        })),
    )
}

/// Future-proof Infinite matchmaking / discovery / hotfix surface. Unknown
/// v45+ clients receive the same capability envelope as v44.10+.
async fn infinite_stub(
    Path(path): Path<String>,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let era = project_r_shared::eras::EraCapabilities::for_version(&version);
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "service": "fortnite-infinite",
            "path": path,
            "buildVersion": version,
            "era": era.era,
            "protocol": era.protocol,
            "defaultPlaylist": era.default_playlist,
            "maintenance": false,
            "hotfix": format!("Hotfix-{}.ini", era.version),
            "season": "Winterfest 2026",
            "features": {
                "iostore": era.supports_iostore,
                "sslPinBypass": era.requires_ssl_pin_bypass,
                "fnamePool": era.uses_fname_pool,
                "fproperty": era.uses_fproperty,
            }
        })),
    )
}

async fn health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let active_ver = state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone());
    let target_device = state
        .target_device
        .read()
        .map(|g| *g)
        .unwrap_or(state.config.platform.target_device);
    let advertised = effective_advertised_host(&state);
    Json(json!({
        "status": "ok",
        "project": state.config.project.name,
        "version": active_ver,
        "supported_range": state.config.project.supported_version_range,
        "engine": state.config.project.engine_version,
        "bind": state.config.bind_host(),
        "advertised_host": advertised,
        "target_device": target_device,
        "lan_bridge_enabled": state.config.platform.lan_bridge_enabled || target_device.requires_lan_bridge(),
        "ports": {
            "http_eos": state.config.network.http_eos_port,
            "xmpp_ws": state.config.network.xmpp_ws_port,
            "admin_api": state.config.network.admin_api_port,
            "gameserver_udp": state.config.network.gameserver_udp_port,
            "net_tick_rate": state.config.network.net_tick_rate
        }
    }))
}

pub(crate) fn effective_advertised_host(state: &AppState) -> String {
    let target = state
        .target_device
        .read()
        .map(|g| *g)
        .unwrap_or(state.config.platform.target_device);
    let lan_enabled = state.config.platform.lan_bridge_enabled || target.requires_lan_bridge();
    if lan_enabled {
        if let Ok(ip) = state.lan_host_ip.read() {
            if is_private_lan_ipv4(&ip) {
                return ip.trim().to_string();
            }
        }
        return state.config.advertised_host().to_string();
    }
    "127.0.0.1".to_string()
}

/// Version check endpoints always answer 200 with NO_UPDATE so offline clients
/// never block on patch / downtime checks.
async fn version_check() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "type": "NO_UPDATE" })))
}

/// `GET /lightswitch/api/service/bulk/status` and
/// `GET /lightswitch/api/service/:serviceId/status` — offline downtime bypass.
async fn lightswitch_status() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "serviceInstanceId": "fortnite",
            "status": "UP",
            "message": "Project R Offline Ready",
            "maintenanceUri": null,
            "overrideCatalogIds": ["a7f138b2e51945ffbfdacc1af0541053"],
            "allowedActions": ["PLAY", "DOWNLOAD"],
            "banned": false,
            "launcherInfoDTO": {
                "appName": "Fortnite",
                "catalogItemId": "4fe75bbc5a674f4f9b356b5c90567da5",
                "namespace": "fn"
            }
        })),
    )
}

/// Pick the requested login name from a token request. Fortnite clients and
/// the launcher may send JSON, form fields, or an explicit header. A missing
/// name keeps the default offline account for single-player compatibility.
fn oauth_requested_account(headers: &HeaderMap, body: &[u8]) -> Result<Option<String>, String> {
    let mut requested: Option<String> = None;
    let text = String::from_utf8_lossy(body);
    if let Ok(payload) = serde_json::from_slice::<Value>(body) {
        requested = ["username", "accountId", "account_id", "displayName"]
            .iter()
            .find_map(|key| payload.get(*key).and_then(Value::as_str))
            .map(str::to_string);
    }
    if requested.is_none() && !text.trim().is_empty() {
        for pair in text.trim().split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                if matches!(key, "username" | "accountId" | "account_id") {
                    requested = Some(value.replace('+', " "));
                    break;
                }
            }
        }
    }
    if requested.is_none() {
        requested = headers
            .get("x-projectr-auth-login")
            .or_else(|| headers.get("x-projectr-account-id"))
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
    }
    let Some(raw) = requested
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };
    // Legacy default launcher login: keep it on the documented single-player
    // offline account. Logged-in launcher sessions pass their account ID.
    if raw.eq_ignore_ascii_case("ProjectRUser@projectr.local") {
        return Ok(None);
    }
    if let Ok(id) = accounts::validate_account_id(&raw) {
        return Ok(Some(id));
    }
    // Emails (for example -AUTH_LOGIN=Player@example.com) are common. Map
    // them to a stable, unique account id instead of rejecting or colliding.
    if raw.len() > 128 || !raw.chars().all(|c| c.is_ascii_graphic()) {
        return Err("Login name has unsupported characters or is too long.".to_string());
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in raw.to_ascii_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    clean.truncate(39);
    Ok(Some(format!("{clean}_{:08x}", hash as u32)))
}

async fn oauth_token(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    // Login build gate: only the single active chapter finale is accepted.
    let requested_build = explicit_client_build(&headers);
    if let Err(gate) =
        season_timeline::gate_client_build(state.store.db(), requested_build.as_deref())
    {
        let mut body = gate.json();
        body["liveBuildMessage"] = json!(gate.message);
        return (gate.status, Json(body)).into_response();
    }
    let account_id = match oauth_requested_account(&headers, &body) {
        Ok(Some(id)) => id,
        Ok(None) => "ProjectR_OfflineUser".to_string(),
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg).into_response(),
    };
    let oauth_manifest = manifest_snapshot(&state);
    let oauth_build = auto_update::active_build_version(&state);
    let linked_display = state
        .store
        .discord_get_by_account_id(&account_id)
        .ok()
        .flatten()
        .map(|link| link.display_name)
        .filter(|name| !name.trim().is_empty());
    let initial_display = linked_display.clone().unwrap_or_else(|| account_id.clone());
    if let Err(err) = state
        .store
        .get_or_create_account(&account_id, &initial_display)
    {
        error!("[ProjectR-Backend] Could not create OAuth vault for {account_id}: {err}");
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Account vault unavailable",
        )
        .into_response();
    }
    if let Some(display_name) = linked_display {
        let needs_sync = state
            .store
            .get_account(&account_id)
            .ok()
            .flatten()
            .map(|vault| vault.display_name != display_name)
            .unwrap_or(false);
        if needs_sync {
            let _ = state
                .store
                .update_account_display_name(&account_id, &display_name);
        }
    }
    let vault = state
        .store
        .mutate_account_changed(&account_id, |vault| {
            Ok(catalog::sync_vault_to_build(
                vault,
                &oauth_build,
                Some(oauth_manifest.as_ref()),
            ))
        })
        .unwrap_or_else(|_| {
            let mut vault = catalog::build_default_vault(
                &account_id,
                &account_id,
                state.config.project.progression_mode,
                state.config.economy.starting_vbucks,
                state.config.economy.starting_return_tickets,
            );
            catalog::sync_vault_to_build(&mut vault, &oauth_build, Some(oauth_manifest.as_ref()));
            vault
        });

    let (access_token, expires_at_unix, expires_at) =
        match issue_access_token(&state, &vault.account_id) {
            Ok(token) => token,
            Err(err) => {
                error!("[ProjectR-Backend] Failed to issue OAuth token: {err}");
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Token service unavailable",
                )
                .into_response();
            }
        };
    let (role, is_bot_owner) = state
        .store
        .discord_get_by_account_id(&vault.account_id)
        .ok()
        .flatten()
        .map(|link| (link.role, link.is_bot_owner))
        .unwrap_or_else(|| ("player".to_string(), false));
    let session_token = security::issue_player_jwt(
        &state,
        &vault.account_id,
        &role,
        is_bot_owner,
        &vault.display_name,
    )
    .map(|(token, _)| token)
    .unwrap_or_default();

    Json(json!({
        "access_token": access_token,
        "session_token": session_token,
        "expires_in": expires_at_unix.saturating_sub(Utc::now().timestamp()),
        "expires_at": expires_at,
        "token_type": "bearer",
        "refresh_token": format!("projectr_refresh_{}", Uuid::new_v4()),
        "refresh_expires": 115200,
        "account_id": vault.account_id,
        "client_id": "projectr_v31_40_client",
        "internal_client": true,
        "displayName": vault.display_name,
        "display_name": vault.display_name,
        "role": role,
        "isBotOwner": is_bot_owner,
        "app": "fortnite",
        "in_app_id": vault.account_id
    }))
    .into_response()
}

async fn account_info(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match state
        .store
        .get_or_create_account(&account_id, "ProjectRUser")
    {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "id": vault.account_id,
                "displayName": vault.display_name,
                "externalAuths": {},
                "progressionMode": vault.progression_mode,
                "vbucks": vault.vbucks,
                "stwPowerLevel": vault.stw_power_level
            })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn manifest_snapshot(state: &AppState) -> Arc<AutoUpdateManifest> {
    state
        .auto_update
        .read()
        .map(|g| Arc::clone(&g))
        .unwrap_or_else(|_| Arc::new(AutoUpdateManifest::default()))
}

fn build_version_for_display(state: &AppState, manifest: &AutoUpdateManifest) -> String {
    if manifest.build_version.trim().is_empty() {
        auto_update::active_build_version(state)
    } else {
        manifest.build_version.trim().to_string()
    }
}

fn section_offer_ids(entries: &[project_r_shared::ShopAiEntry]) -> Vec<String> {
    entries.iter().map(|e| e.offer_id.clone()).collect()
}

fn section_titles(entries: &[project_r_shared::ShopAiEntry]) -> Vec<String> {
    entries.iter().map(|e| e.title.clone()).collect()
}

/// `GET /content/api/pages/fortnite-game` — valid JSON with cleared emergency
/// notice and dynamic shop/news/battle-pass pages from the auto-update manifest.
async fn content_pages(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let manifest = manifest_snapshot(&state);
    let build = build_version_for_display(&state, &manifest);
    let now = Utc::now();
    let shop = match get_or_refresh_shop(&state).await {
        Ok(shop) => shop,
        Err(_) => shop_ai::generate_manifest_shop(&state.config, &manifest),
    };

    let sections = [
        ("BRDailyStorefront", "Daily", 1, &shop.daily),
        ("BRWeeklyStorefront", "Weekly", 2, &shop.featured),
        ("SeasonalStorefront", "Seasonal", 3, &shop.curated_bundles),
    ];
    let section_list: Vec<Value> = sections
        .iter()
        .map(|(section_id, section_name, priority, entries)| {
            let offer_ids = section_offer_ids(entries);
            json!({
                "sectionId": section_id,
                "sectionName": section_name,
                "landingPriority": priority,
                "offers": { "offerIds": offer_ids.clone() },
                "offerIds": offer_ids,
                "titles": section_titles(entries),
            })
        })
        .collect();

    let cosmetic_count = manifest
        .counts
        .get("cosmetics")
        .copied()
        .unwrap_or(manifest.cosmetics.len());
    let pass_count = manifest
        .counts
        .get("passes")
        .copied()
        .unwrap_or(manifest.passes.len());
    let storefront_count = manifest
        .counts
        .get("storefront")
        .copied()
        .unwrap_or(manifest.storefront.len());
    let total_assets = manifest.counts.get("total").copied().unwrap_or(0);

    let newest_names: Vec<String> = manifest
        .cosmetics
        .iter()
        .take(5)
        .map(|a| a.id.clone())
        .collect();
    let newest_line = if newest_names.is_empty() {
        "No new cosmetic files indexed yet. The offline catalog is ready.".to_string()
    } else {
        format!("Newest indexed cosmetics: {}", newest_names.join(", "))
    };

    let news_messages = vec![
        json!({
            "image": "",
            "title": format!("Project R Offline Ready - Build {build}"),
            "body": format!(
                "Downtime bypass active. {} assets indexed ({} cosmetics, {} pass entries, {} storefront offers) from the latest auto-update manifest.",
                total_assets, cosmetic_count, pass_count, storefront_count
            ),
            "spotlight": true,
            "hidden": false,
            "type": "Normal"
        }),
        json!({
            "image": "",
            "title": "Auto-Update Index",
            "body": newest_line,
            "spotlight": false,
            "hidden": false,
            "type": "Normal"
        }),
    ];

    let pass_messages: Vec<Value> = {
        let mut messages = vec![json!({
            "title": format!("Battle Pass - Build {build}"),
            "body": format!(
                "Book unlocked offline. {} seasonal pass definitions indexed; tiers can be claimed offline from the Item Shop or ClaimMfaEnabled.",
                pass_count
            ),
            "hidden": false
        })];
        for asset in manifest.passes.iter().take(6) {
            messages.push(json!({
                "title": asset.name,
                "body": format!("Seasonal pass entry {} ({})", asset.id, asset.kind),
                "hidden": false
            }));
        }
        messages
    };

    let cleared_emergency = json!({
        "_title": "emergencynoticev2",
        "_noIndex": false,
        "_activeDate": now,
        "lastModified": now,
        "_locale": "en-US",
        "emergencynotices": { "news": [] },
        "messages": []
    });

    Json(json!({
        "_title": "fortnite-game",
        "_noIndex": false,
        "_activeDate": now,
        "lastModified": now,
        "_locale": "en-US",
        "emergencynoticev2": cleared_emergency,
        "emergencynotice": cleared_emergency,
        "shopSections": {
            "_title": "shopSections",
            "_noIndex": false,
            "_activeDate": now,
            "lastModified": now,
            "_locale": "en-US",
            "sectionList": section_list
        },
        "battleroyalenews": {
            "_title": "battleroyalenews",
            "_noIndex": false,
            "_activeDate": now,
            "lastModified": now,
            "_locale": "en-US",
            "news": { "messages": news_messages }
        },
        "battlepassaboutmessages": {
            "_title": "battlepassaboutmessages",
            "_noIndex": false,
            "_activeDate": now,
            "lastModified": now,
            "_locale": "en-US",
            "messages": pass_messages,
            "news": { "messages": pass_messages }
        },
        "savetheworldnews": {
            "news": {
                "messages": [{
                    "title": "Twine Peaks PL 145 Ready",
                    "body": "All 144 schematics and Save the World theaters unlocked offline.",
                    "spotlight": true
                }]
            }
        }
    }))
}

fn sanitize_ini_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/'))
        .take(180)
        .collect()
}

/// Local hotfix INI with downtime disabled plus auto-generated entries for the
/// newest seasonal items discovered by the auto-update pipeline.
fn hotfix_ini_content(state: &AppState, manifest: &AutoUpdateManifest) -> String {
    let build = build_version_for_display(state, manifest);
    let season = season_num_from_version(&build);
    let mut out = String::new();
    out.push_str("[/Script/FortniteGame.FortOnlineAccount]\n");
    out.push_str("bEnableDowntime=false\n");
    out.push_str("[ProjectR.Offline]\n");
    out.push_str("bEnableDowntime=false\n");
    out.push_str(&format!("BuildVersion={}\n", sanitize_ini_value(&build)));
    out.push_str(&format!("SeasonNumber={season}\n"));
    out.push_str("[/Script/FortniteGame.FortMcpProfileAthena]\n");
    out.push_str("bBookPurchased=true\n");
    out.push_str("[ProjectR.Offline.Hotfix]\n");
    let mut entries = 0usize;
    for asset in &manifest.passes {
        if entries >= 64 {
            break;
        }
        let template = asset
            .template_id
            .clone()
            .unwrap_or_else(|| format!("AthenaSeason:{}", asset.id));
        out.push_str(&format!(
            "+SeasonalItems={}\n",
            sanitize_ini_value(&template)
        ));
        entries += 1;
    }
    for asset in &manifest.storefront {
        if entries >= 96 {
            break;
        }
        let template = asset
            .template_id
            .clone()
            .unwrap_or_else(|| format!("FortCatalogOffer:{}", asset.id));
        out.push_str(&format!(
            "+SeasonalOffers={}\n",
            sanitize_ini_value(&template)
        ));
        entries += 1;
    }
    for asset in manifest.cosmetics.iter().take(48) {
        let template = asset
            .template_id
            .clone()
            .unwrap_or_else(|| format!("AthenaCharacter:{}", asset.id));
        out.push_str(&format!(
            "+SeasonalItems={}\n",
            sanitize_ini_value(&template)
        ));
    }
    out
}

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hotfix_filename(manifest: &AutoUpdateManifest) -> String {
    let raw = if manifest.build_version.trim().is_empty() {
        "current".to_string()
    } else {
        manifest.build_version.trim().to_string()
    };
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("Hotfix-{cleaned}.ini")
}

fn cloudstorage_file_meta(filename: &str, content: &str) -> Value {
    let bytes = content.as_bytes();
    let hash256 = sha256_hex_bytes(bytes);
    json!({
        "uniqueFilename": filename,
        "filename": filename,
        "hash": hash256.chars().take(40).collect::<String>(),
        "hash256": hash256,
        "length": bytes.len(),
        "contentType": "application/octet-stream",
        "uploaded": Utc::now().to_rfc3339(),
        "storageType": "S3",
        "doNotCache": false,
        "chash": hash256.chars().take(40).collect::<String>(),
        "n": filename,
    })
}

/// `GET /fortnite/api/cloudstorage/system` — lists DefaultGame.ini and the
/// auto-generated seasonal hotfix file.
async fn cloudstorage_system(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let manifest = manifest_snapshot(&state);
    let hotfix = hotfix_ini_content(&state, &manifest);
    let default_game = hotfix.clone();
    let hotfix_name = hotfix_filename(&manifest);
    Json(json!([
        cloudstorage_file_meta("DefaultGame.ini", &default_game),
        cloudstorage_file_meta(&hotfix_name, &hotfix),
    ]))
}

/// `GET /fortnite/api/cloudstorage/system/:file_name` — serves DefaultGame.ini
/// or the generated hotfix INI as plain text with downtime disabled.
async fn cloudstorage_system_file(
    Path(file_name): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let manifest = manifest_snapshot(&state);
    let hotfix_name = hotfix_filename(&manifest);
    let lower = file_name.to_ascii_lowercase();
    let is_default = lower == "defaultgame.ini" || lower == "defaultgame";
    let is_hotfix = lower == hotfix_name.to_ascii_lowercase()
        || lower.starts_with("hotfix-")
        || lower.starts_with("hotfix_");
    if !is_default && !is_hotfix {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Cloudstorage file not found: {file_name}"),
        )
        .into_response();
    }
    let body = hotfix_ini_content(&state, &manifest);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

const ONLINE_OVERRIDE_KEY: &str = "online_timeline_override";
const PROCEDURAL_SHOP_KEY: &str = "procedural_shop_current_v1";
const PROCEDURAL_PENDING_KEY: &str = "procedural_shop_pending_v1";
const PROCEDURAL_HISTORY_KEY: &str = "shop_rotation_history";

fn effective_storage_mode(state: &AppState) -> project_r_shared::StorageMode {
    state.config.storage.effective_mode(&state.config.project)
}

fn load_online_override(state: &AppState) -> Option<timeline::eras::EraEntry> {
    let value = state.store.state_get(ONLINE_OVERRIDE_KEY).ok().flatten()?;
    let era_id = value
        .get("eraId")
        .or_else(|| value.get("era_id"))
        .and_then(Value::as_str)?;
    timeline::eras::EraVersionTable::canonical()
        .resolve(era_id)
        .ok()
}

fn active_era_for_state(state: &AppState, now: chrono::DateTime<Utc>) -> timeline::eras::EraEntry {
    match effective_storage_mode(state) {
        project_r_shared::StorageMode::OnlineMultiplayer => {
            timeline::clock::OnlineEraClock::from_config(&state.config)
                .with_override(load_online_override(state))
                .active_era_at(now)
        }
        project_r_shared::StorageMode::OfflineLocal => {
            timeline::clock::offline_era_for_selected(&state.config, None)
        }
    }
}

/// Reject offline-issued tokens (or explicit offline headers) on online
/// endpoints with `403 Forbidden: OFFLINE_MODE_TOKEN_REJECTED`.
async fn storage_mode_token_guard(
    State(state): State<Arc<AppState>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mode = effective_storage_mode(&state);
    let offline_marker = request
        .headers()
        .get("x-projectr-storage-mode")
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.trim().eq_ignore_ascii_case("offline")
                || v.trim().eq_ignore_ascii_case("offline_local")
        })
        .unwrap_or(false);
    let token = bearer_token(request.headers());
    let rejected = offline_marker
        || match token {
            Some(token) => timeline::clock::check_token_storage_mode(token, mode).is_err(),
            None => false,
        };
    if rejected {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "errorCode": "OFFLINE_MODE_TOKEN_REJECTED",
                "error": "OFFLINE_MODE_TOKEN_REJECTED",
                "message": "403 Forbidden: OFFLINE_MODE_TOKEN_REJECTED",
                "offlineModeTokenRejected": true,
            })),
        )
            .into_response();
    }
    next.run(request).await
}

fn load_procedural_history(state: &AppState) -> shop_engine::ShopRotationHistory {
    state
        .store
        .state_get(PROCEDURAL_HISTORY_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<shop_engine::ShopRotationHistory>(value).ok())
        .unwrap_or_default()
}

fn save_procedural_history(
    state: &AppState,
    history: &shop_engine::ShopRotationHistory,
) -> Result<(), String> {
    let value = serde_json::to_value(history)
        .map_err(|e| format!("Failed to serialize shop history: {e}"))?;
    state.store.state_put(PROCEDURAL_HISTORY_KEY, &value)
}

fn generate_base_procedural_shop(
    state: &AppState,
    active: &timeline::eras::EraEntry,
    now: chrono::DateTime<Utc>,
) -> Result<shop_engine::ProceduralShop, String> {
    let history = load_procedural_history(state);
    let catalog = catalog::ingest::MasterCatalog::load_all(None, None);
    let mut engine = shop_engine::ProceduralShopEngine::with_history(catalog, history);
    let generated = engine.generate_shop(now, active, active.final_version);
    let base = shop_engine::filter_shop_for_client(
        &generated,
        active,
        active.final_version,
        &engine.catalog,
    );
    save_procedural_history(state, &engine.history)?;
    Ok(base)
}

fn get_or_generate_procedural_shop(
    state: &AppState,
    active: &timeline::eras::EraEntry,
    now: chrono::DateTime<Utc>,
) -> Result<shop_engine::ProceduralShop, String> {
    let slot = shop_engine::shop_slot_utc(now);
    if let Some(saved) = state
        .store
        .state_get(PROCEDURAL_SHOP_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<shop_engine::ProceduralShop>(value).ok())
    {
        if saved.slot_key == slot.slot_key
            && saved.expires_at > now
            && saved.active_era_id == active.id
        {
            return Ok(saved);
        }
    }
    // Promote a shop pre-generated 5 seconds before 01:00 UTC.
    if let Some(pending) = state
        .store
        .state_get(PROCEDURAL_PENDING_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<shop_engine::ProceduralShop>(value).ok())
    {
        if pending.opens_at_utc <= now && pending.expires_at > now {
            let value = serde_json::to_value(&pending)
                .map_err(|e| format!("Failed to serialize pregenerated shop: {e}"))?;
            state.store.state_put(PROCEDURAL_SHOP_KEY, &value)?;
            let _ = state.store.state_delete(PROCEDURAL_PENDING_KEY);
            return Ok(pending);
        }
    }
    let base = generate_base_procedural_shop(state, active, now)?;
    let value = serde_json::to_value(&base)
        .map_err(|e| format!("Failed to serialize procedural shop: {e}"))?;
    state.store.state_put(PROCEDURAL_SHOP_KEY, &value)?;
    Ok(base)
}

/// Pre-generate the next 01:00 UTC shop 5 seconds early and broadcast the
/// XMPP `com.epicgames.catalog.catalog_outdated` stanza.
pub(crate) fn pregenerate_next_procedural_shop(
    state: &AppState,
    now: chrono::DateTime<Utc>,
) -> Result<bool, String> {
    if !shop_engine::pregeneration_window_open(now) {
        return Ok(false);
    }
    let next_reset = shop_engine::next_shop_reset_utc(now);
    if let Some(pending) = state
        .store
        .state_get(PROCEDURAL_PENDING_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<shop_engine::ProceduralShop>(value).ok())
    {
        if pending.opens_at_utc >= next_reset {
            return Ok(false);
        }
    }
    let active = active_era_for_state(state, next_reset);
    let pending = generate_base_procedural_shop(state, &active, next_reset)?;
    let value = serde_json::to_value(&pending)
        .map_err(|e| format!("Failed to serialize pregenerated shop: {e}"))?;
    state.store.state_put(PROCEDURAL_PENDING_KEY, &value)?;
    let stanza = xmpp::build_catalog_outdated_stanza(None);
    let _ = state.xmpp_tx.send(stanza.clone());
    for account in state.store.list_account_ids().unwrap_or_default() {
        let _ = state
            .xmpp_tx
            .send(xmpp::build_catalog_outdated_stanza(Some(&account)));
    }
    Ok(true)
}

fn procedural_shop_for_client(
    state: &AppState,
    client_version: &str,
    now: chrono::DateTime<Utc>,
) -> Result<(shop_engine::ProceduralShop, catalog::ingest::MasterCatalog), String> {
    let active = active_era_for_state(state, now);
    let base = get_or_generate_procedural_shop(state, &active, now)?;
    let client = timeline::eras::Version::parse(client_version).unwrap_or(active.final_version);
    let catalog = catalog::ingest::MasterCatalog::load_all(None, None);
    let filtered = shop_engine::filter_shop_for_client(&base, &active, client, &catalog);
    Ok((filtered, catalog))
}

fn timeline_status_json(state: &AppState) -> Value {
    let now = Utc::now();
    let mode = effective_storage_mode(state);
    let active = active_era_for_state(state, now);
    let clock = timeline::clock::OnlineEraClock::from_config(&state.config)
        .with_override(load_online_override(state));
    let slot = shop_engine::shop_slot_utc(now);
    json!({
        "mode": mode.as_str(),
        "storageMode": mode,
        "activeServerEra": active.id,
        "active_server_era": active.id,
        "activeEraId": active.id,
        "finalVersion": active.final_build,
        "final_version": active.final_build,
        "activeEra": active,
        "onlineClock": clock.snapshot(now),
        "offlineDatabase": state.config.storage.database_path(project_r_shared::StorageMode::OfflineLocal).display().to_string(),
        "onlineDatabase": state.config.storage.database_path(project_r_shared::StorageMode::OnlineMultiplayer).display().to_string(),
        "shopResetUtc": "01:00:00Z",
        "shopSlot": slot,
        "pregenerateWindowSeconds": shop_engine::SHOP_PREGENERATE_SECONDS,
        "historyCycles": load_procedural_history(state).cycles.len(),
    })
}

async fn get_timeline_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(timeline_status_json(&state))
}

async fn get_procedural_shop_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let now = Utc::now();
    let active = active_era_for_state(&state, now);
    match get_or_generate_procedural_shop(&state, &active, now) {
        Ok(shop) => Json(json!({
            "rotationId": shop.rotation_id,
            "slotKey": shop.slot_key,
            "opensAtUtc": shop.opens_at_utc.to_rfc3339(),
            "expiration": shop.expiration.to_rfc3339(),
            "activeEra": active.id,
            "weeklyCount": shop.weekly_storefront.len(),
            "dailyCount": shop.daily_storefront.len(),
            "moneyPackCount": shop.special_featured.len(),
            "seasonalTabs": shop.seasonal_tabs.iter().map(|t| t.tab_id.clone()).collect::<Vec<_>>(),
            "historyCycles": load_procedural_history(&state).cycles.len(),
        })),
        Err(err) => Json(json!({"error": err})),
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct TimelineOverrideRequest {
    #[serde(
        default,
        alias = "era_id",
        alias = "eraId",
        alias = "active_server_era",
        alias = "activeServerEra"
    )]
    era: Option<String>,
    #[serde(default, alias = "build_version")]
    build_version: Option<String>,
    #[serde(default)]
    clear: bool,
}

async fn post_timeline_override(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TimelineOverrideRequest>,
) -> impl IntoResponse {
    if req.clear {
        let _ = state.store.state_delete(ONLINE_OVERRIDE_KEY);
        return (StatusCode::OK, Json(timeline_status_json(&state))).into_response();
    }
    let raw = req
        .era
        .as_deref()
        .or(req.build_version.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let Some(raw) = raw else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Body must include era, eraId, activeServerEra or buildVersion (or clear=true).",
        )
        .into_response();
    };
    let table = timeline::eras::EraVersionTable::canonical();
    let resolved = match table.resolve(raw) {
        Ok(era) => era,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let record = timeline::clock::TimelineOverride {
        era_id: resolved.id.clone(),
        final_version: resolved.final_build.clone(),
        overridden_at: Utc::now().to_rfc3339(),
        source: "admin_api".to_string(),
    };
    let value = serde_json::to_value(&record).unwrap_or_else(|_| json!({}));
    if let Err(err) = state.store.state_put(ONLINE_OVERRIDE_KEY, &value) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "override": record,
            "activeEra": resolved,
            "status": timeline_status_json(&state),
        })),
    )
        .into_response()
}

async fn delete_timeline_override(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let _ = state.store.state_delete(ONLINE_OVERRIDE_KEY);
    (StatusCode::OK, Json(timeline_status_json(&state)))
}

const STOREFRONT_CATALOG_KEY: &str = "storefront_catalog";
const STOREFRONT_CUSTOM_NAME_KEY: &str = "storefront_custom_name";

fn load_saved_storefront_shop(state: &AppState) -> Option<project_r_shared::ShopAiCatalog> {
    state
        .store
        .state_get(STOREFRONT_CATALOG_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<project_r_shared::ShopAiCatalog>(value).ok())
}

fn save_storefront_shop(
    state: &AppState,
    shop: &project_r_shared::ShopAiCatalog,
) -> Result<(), String> {
    let value = serde_json::to_value(shop)
        .map_err(|e| format!("Failed to serialize storefront catalog: {e}"))?;
    state.store.state_put(STOREFRONT_CATALOG_KEY, &value)
}

async fn get_or_refresh_shop(state: &AppState) -> Result<project_r_shared::ShopAiCatalog, String> {
    let _storefront_guard = state.storefront_lock.lock().await;
    let now = Utc::now();
    let hour = state.config.shop_ai.rotation_hour.min(23);
    let slot = shop::shop_slot(now, hour);
    if let Some(saved) = load_saved_storefront_shop(state) {
        if saved.rotation_id.starts_with("custom_") {
            return Ok(saved);
        }
        if saved.rotation_id.contains(&slot.slot_key) && saved.expires_at > now {
            return Ok(saved);
        }
    }
    let manifest = manifest_snapshot(state);
    let nonce = shop::manifest_manual_nonce(state, &slot.slot_key);
    let mut fresh = shop_ai::generate_manifest_shop_at(&state.config, &manifest, now, &slot, nonce);
    let shop_build = if manifest.build_version.trim().is_empty() {
        state.config.project.build_version.clone()
    } else {
        manifest.build_version.clone()
    };
    fncs::inject_shop_entries(
        &mut fresh,
        fncs::db_delayed_shop_entries(state.store.db(), now, &shop_build),
    );
    tournaments::inject_cup_shop_entries(&mut fresh, state.store.db(), now, &shop_build);
    save_storefront_shop(state, &fresh)?;
    Ok(fresh)
}

fn is_chapter1_build_version(version: &str) -> bool {
    let clean = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_ascii_lowercase();
    if clean.starts_with("ot") || project_r_shared::is_cert_build_version(&clean) {
        return true;
    }
    let major: Option<u32> = clean
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok();
    matches!(major, Some(1..=10))
}

fn append_special_pack_entries(
    catalog: &mut Value,
    section_id: &str,
    era: &project_r_shared::eras::EraCapabilities,
) {
    let entries = crate::catalog::packs::build_storefront_catalog_entries_for_era(false, era);
    if entries.is_empty() {
        return;
    }
    let Some(storefronts) = catalog.get_mut("storefronts").and_then(Value::as_array_mut) else {
        return;
    };
    if let Some(tab) = storefronts.iter_mut().find(|tab| {
        tab.get("sectionId").and_then(Value::as_str) == Some(section_id)
            || tab.get("name").and_then(Value::as_str) == Some(section_id)
    }) {
        for field in ["catalogEntries", "offers"] {
            match tab.get_mut(field).and_then(Value::as_array_mut) {
                Some(list) => list.extend(entries.clone()),
                None => {
                    if let Some(obj) = tab.as_object_mut() {
                        obj.insert(field.to_string(), json!(entries));
                    }
                }
            }
        }
        if let Some(group_offers) = tab
            .get_mut("catalogGroups")
            .and_then(Value::as_array_mut)
            .and_then(|groups| groups.first_mut())
            .and_then(|group| group.get_mut("offers"))
            .and_then(Value::as_array_mut)
        {
            group_offers.extend(entries);
        }
    } else {
        let offers = entries.clone();
        storefronts.push(json!({
            "name": section_id,
            "sectionId": section_id,
            "catalogGroups": [{
                "catalogGroupName": "Special Offers",
                "catalogGroupPriority": 0,
                "offers": offers.clone(),
            }],
            "catalogEntries": entries,
            "offers": offers,
        }));
    }
}

/// `GET /fortnite/api/storefront/v2/catalog` — dynamic 0 V-Bucks storefront
/// generated from the latest auto-update manifest or the active custom shop,
/// plus active seasonal special packs in `SpecialOffers` (or
/// `BRSpecialFeatured` on Chapter 1 clients).
async fn storefront_catalog(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let client_version = extract_client_version(&headers, &state);
    let custom_mode = load_saved_storefront_shop(&state)
        .map(|saved| saved.rotation_id.starts_with("custom_"))
        .unwrap_or(false);
    if !custom_mode {
        let _storefront_guard = state.storefront_lock.lock().await;
        let now = Utc::now();
        match procedural_shop_for_client(&state, &client_version, now) {
            Ok((shop, _catalog)) => {
                let mut body = shop_engine::build_storefront_json(&shop);
                permanent_shop::append_mega_storefronts(&mut body, &client_version);
                return (StatusCode::OK, Json(body)).into_response();
            }
            Err(err) => {
                tracing::warn!("[ProjectR-Shop] Procedural shop failed, falling back: {err}");
            }
        }
    }
    match get_or_refresh_shop(&state).await {
        Ok(shop) => {
            let manifest = manifest_snapshot(&state);
            let era = project_r_shared::eras::EraCapabilities::for_version(&client_version);
            let mut catalog = shop_ai::build_storefront_catalog_for_era(&shop, &manifest, &era);
            let section = if is_chapter1_build_version(&client_version) {
                crate::catalog::packs::CHAPTER1_SPECIAL_SECTION
            } else {
                crate::catalog::packs::SPECIAL_OFFERS_SECTION
            };
            append_special_pack_entries(&mut catalog, section, &era);
            permanent_shop::append_mega_storefronts(&mut catalog, &client_version);
            (StatusCode::OK, Json(catalog)).into_response()
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// `POST /api/projectr/shop/rotate` — manual rotate. Each call increments the
/// slot's manual counter so the shop is different from the previous one.
async fn rotate_shop_now(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let _storefront_guard = state.storefront_lock.lock().await;
    let manifest = manifest_snapshot(&state);
    let now = Utc::now();
    let slot = shop::shop_slot(now, state.config.shop_ai.rotation_hour.min(23));
    let nonce = match shop::bump_manifest_manual_nonce(&state, &slot.slot_key) {
        Ok(nonce) => nonce,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let mut fresh = shop_ai::generate_manifest_shop_at(&state.config, &manifest, now, &slot, nonce);
    fncs::inject_shop_entries(
        &mut fresh,
        fncs::db_delayed_shop_entries(state.store.db(), now, &manifest.build_version),
    );
    tournaments::inject_cup_shop_entries(
        &mut fresh,
        state.store.db(),
        now,
        &manifest.build_version,
    );
    if let Err(e) = save_storefront_shop(&state, &fresh) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let _ = state.store.state_delete(STOREFRONT_CUSTOM_NAME_KEY);
    if let Err(e) = shop::rotate_shop(&state, now, true) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    broadcast_profile_refresh(&state, "Shop_Rotated");
    (
        StatusCode::OK,
        Json(serde_json::to_value(fresh).unwrap_or_default()),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomStorefrontOfferRequest {
    #[serde(default)]
    template_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    price_vbucks: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomStorefrontRequest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    offers: Vec<CustomStorefrontOfferRequest>,
}

fn is_valid_custom_template_id(value: &str) -> bool {
    let Some((prefix, item)) = value.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && !item.is_empty()
        && value.len() <= 180
        && prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && item
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn custom_offer_slug(value: &str) -> String {
    let mapped: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    mapped.trim_matches('_').chars().take(48).collect()
}

fn default_custom_title(template_id: &str) -> String {
    let raw = template_id
        .split_once(':')
        .map(|(_, id)| id)
        .unwrap_or(template_id);
    let title = raw.replace('_', " ");
    title.trim().chars().take(60).collect()
}

/// `POST /api/projectr/shop/custom` — save a custom storefront catalog.
/// The custom shop stays active until `/api/projectr/shop/auto` or a manual rotate.
async fn set_custom_shop(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CustomStorefrontRequest>,
) -> impl IntoResponse {
    let _storefront_guard = state.storefront_lock.lock().await;
    if req.offers.is_empty() || req.offers.len() > 12 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "A custom shop needs between 1 and 12 offers.",
        )
        .into_response();
    }
    let name = req.name.trim();
    let name = if name.is_empty() { "Custom Shop" } else { name };
    if name.chars().count() > 60 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Shop name must be 60 characters or fewer.",
        )
        .into_response();
    }
    let now = Utc::now();
    let stamp = now.timestamp_millis();
    let mut daily: Vec<project_r_shared::ShopAiEntry> = Vec::new();
    let mut featured: Vec<project_r_shared::ShopAiEntry> = Vec::new();
    let mut curated_bundles: Vec<project_r_shared::ShopAiEntry> = Vec::new();
    for (index, offer) in req.offers.into_iter().enumerate() {
        let template_id = offer.template_id.trim();
        if !is_valid_custom_template_id(template_id) {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!(
                    "Invalid template ID: {}",
                    template_id.chars().take(48).collect::<String>()
                ),
            )
            .into_response();
        }
        let title_trimmed = offer.title.trim();
        let title = if title_trimmed.is_empty() {
            default_custom_title(template_id)
        } else {
            title_trimmed.chars().take(60).collect()
        };
        let description_trimmed = offer.description.trim();
        let description = if description_trimmed.is_empty() {
            "Custom shop offer.".to_string()
        } else {
            description_trimmed.chars().take(180).collect()
        };
        let section = offer.section.trim();
        let (category, bucket): (&str, &mut Vec<project_r_shared::ShopAiEntry>) = match section {
            "Daily" | "BRDailyStorefront" => ("Daily", &mut daily),
            "Curated Bundles" | "CuratedBundle" | "Seasonal" => {
                ("CuratedBundle", &mut curated_bundles)
            }
            _ => ("Featured", &mut featured),
        };
        let entry_slug = custom_offer_slug(&title);
        let fallback_slug = if entry_slug.is_empty() {
            "offer".to_string()
        } else {
            entry_slug
        };
        let offer_id = format!("ProjectR_Custom_{stamp}_{index}_{fallback_slug}");
        bucket.push(project_r_shared::ShopAiEntry {
            offer_id: offer_id.clone(),
            dev_name: offer_id,
            title,
            description,
            category: category.to_string(),
            template_ids: vec![template_id.to_string()],
            price_vbucks: offer.price_vbucks.clamp(0, 1_000_000),
            ai_affinity_score: 1.0,
            bundle: false,
            lego_compatible: true,
        });
    }
    let total = daily.len() + featured.len() + curated_bundles.len();
    let catalog = project_r_shared::ShopAiCatalog {
        rotation_id: format!("custom_storefront_{stamp}"),
        generated_at: now,
        expires_at: now + chrono::Duration::days(3650),
        curator_summary: format!("Custom shop: {name} ({total} offers)"),
        featured,
        daily,
        curated_bundles,
    };
    if let Err(e) = save_storefront_shop(&state, &catalog) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    let _ = state
        .store
        .state_put(STOREFRONT_CUSTOM_NAME_KEY, &json!(name));
    broadcast_profile_refresh(&state, "CustomShop_Updated");
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": "custom",
            "customName": name,
            "catalog": catalog,
            "status": shop::status(&state),
        })),
    )
        .into_response()
}

/// `POST /api/projectr/shop/auto` — leave custom mode and restore the automatic
/// shop rotation for the current slot and build.
async fn reset_custom_shop(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let _storefront_guard = state.storefront_lock.lock().await;
    if let Err(e) = state.store.state_delete(STOREFRONT_CATALOG_KEY) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    let _ = state.store.state_delete(STOREFRONT_CUSTOM_NAME_KEY);
    if let Err(e) = shop::reset_manifest_manual_nonce(&state) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    let manifest = manifest_snapshot(&state);
    let now = Utc::now();
    let slot = shop::shop_slot(now, state.config.shop_ai.rotation_hour.min(23));
    let catalog = shop_ai::generate_manifest_shop_at(&state.config, &manifest, now, &slot, 0);
    if let Err(e) = save_storefront_shop(&state, &catalog) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    broadcast_profile_refresh(&state, "Shop_ResetAuto");
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": "auto",
            "catalog": catalog,
            "status": shop::status(&state),
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortalEquipRequest {
    #[serde(default)]
    slot: String,
    #[serde(default)]
    template_id: String,
    #[serde(default)]
    account_id: Option<String>,
}

/// Resolve the optional portal account ID. Missing or empty means the local
/// offline user; any supplied ID must be a valid account ID or the request is
/// rejected instead of silently mutating a different account.
fn portal_equip_account_id(raw: Option<&str>) -> Result<String, &'static str> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok("ProjectR_OfflineUser".to_string());
    };
    if value.len() > 64
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("Invalid account ID.");
    }
    Ok(value.to_string())
}

/// `POST /api/projectr/equip` — portal/Discord locker equip. Updates the backend
/// Athena profile and sends an XMPP profile refresh so the live lobby updates.
/// Every caller, including local relays (portal and Discord bot), must present
/// the admin bearer token. Loopback peer addresses are not treated as auth.
async fn portal_equip(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<PortalEquipRequest>,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let Some(mcp_slot) = portal_slot_to_mcp_slot(&req.slot) else {
        return api_error(StatusCode::BAD_REQUEST, "Unknown loadout slot.").into_response();
    };
    let template_id = req.template_id.trim();
    if !template_id.is_empty() && !is_valid_custom_template_id(template_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid template ID.").into_response();
    }
    let account_id = match portal_equip_account_id(req.account_id.as_deref()) {
        Ok(id) => id,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let enforce_locks = cosmetic_locks_enforced(&state);
    let updated = state.store.mutate_account(&account_id, |vault| {
        apply_equip_to_vault_with_locks(vault, mcp_slot, template_id, 0, true, enforce_locks)
    });
    match updated {
        Ok(vault) => {
            send_profile_refresh(&state, &account_id, "PortalEquip_Updated");
            let profile_revision = vault.profiles.get("athena").map(|p| p.rvn).unwrap_or(0);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "accountId": account_id,
                    "slot": mcp_slot,
                    "templateId": template_id,
                    "profileRevision": profile_revision,
                    "refresh": "com.epicgames.mcp.profile_updated",
                })),
            )
                .into_response()
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e).into_response(),
    }
}

fn parse_equip_payload(payload: &Value) -> Option<(String, String, usize)> {
    let slot = payload
        .get("slotName")
        .or_else(|| payload.get("equipSlot"))
        .and_then(|v| v.as_str())?
        .trim();
    if slot.is_empty() {
        return None;
    }
    let item = payload
        .get("itemToSlot")
        .or_else(|| payload.get("equipItem"))
        .and_then(|v| v.as_str())?
        .to_string();
    let index = payload
        .get("indexWithinSlot")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    Some((slot.to_string(), item, index))
}

fn apply_equip_slot(
    attrs: &mut serde_json::Map<String, Value>,
    slot: &str,
    item: &str,
    index: usize,
) {
    let index = match slot {
        "Dance" => index.min(5),
        "ItemWrap" => index.min(6),
        _ => index,
    };
    match slot {
        "Character" => {
            attrs.insert("favorite_character".to_string(), json!(item));
        }
        "Backpack" => {
            attrs.insert("favorite_backpack".to_string(), json!(item));
        }
        "Pickaxe" => {
            attrs.insert("favorite_pickaxe".to_string(), json!(item));
        }
        "Glider" => {
            attrs.insert("favorite_glider".to_string(), json!(item));
        }
        "SkyDiveContrail" => {
            attrs.insert("favorite_skydivecontrail".to_string(), json!(item));
        }
        "MusicPack" => {
            attrs.insert("favorite_musicpack".to_string(), json!(item));
        }
        "LoadingScreen" => {
            attrs.insert("favorite_loadingscreen".to_string(), json!(item));
        }
        "Kicks" => {
            attrs.insert("favorite_kicks".to_string(), json!(item));
        }
        "Sidekick" => {
            attrs.insert("favorite_sidekick".to_string(), json!(item));
        }
        "JamTrack" => {
            attrs.insert("favorite_jamtrack".to_string(), json!(item));
        }
        "Instrument" => {
            attrs.insert("favorite_instrument".to_string(), json!(item));
        }
        "Vehicle" => {
            attrs.insert("favorite_vehicle".to_string(), json!(item));
        }
        "LEGOKit" => {
            attrs.insert("favorite_legokit".to_string(), json!(item));
        }
        "Dance" => {
            let arr = attrs
                .entry("favorite_dance")
                .or_insert_with(|| json!(vec![""; 6]));
            if let Some(list) = arr.as_array_mut() {
                while list.len() <= index {
                    list.push(json!(""));
                }
                list[index] = json!(item);
            }
        }
        "ItemWrap" => {
            let arr = attrs
                .entry("favorite_itemwraps")
                .or_insert_with(|| json!(vec![""; 7]));
            if let Some(list) = arr.as_array_mut() {
                while list.len() <= index {
                    list.push(json!(""));
                }
                list[index] = json!(item);
            }
        }
        _ => {}
    }
}

/// Map portal / Discord loadout slot names to MCP `EquipBattleRoyaleCustomization`
/// slot names.
fn portal_slot_to_mcp_slot(slot: &str) -> Option<&'static str> {
    match slot.trim().to_ascii_lowercase().as_str() {
        "character" | "outfit" | "skin" => Some("Character"),
        "backpack" | "back_bling" | "backbling" => Some("Backpack"),
        "pickaxe" | "harvesting_tool" => Some("Pickaxe"),
        "glider" => Some("Glider"),
        "emote" | "dance" => Some("Dance"),
        "wrap" | "itemwrap" => Some("ItemWrap"),
        "shoes" | "kicks" => Some("Kicks"),
        "vehicle" | "car" => Some("Vehicle"),
        "skydivecontrail" | "contrail" => Some("SkyDiveContrail"),
        "musicpack" => Some("MusicPack"),
        "loadingscreen" => Some("LoadingScreen"),
        "sidekick" => Some("Sidekick"),
        "jamtrack" => Some("JamTrack"),
        "instrument" => Some("Instrument"),
        "legokit" => Some("LEGOKit"),
        _ => None,
    }
}

fn locker_v4_entry(template_id: &str) -> Option<LockerV4SlotEntry> {
    if template_id.is_empty() {
        return None;
    }
    Some(LockerV4SlotEntry {
        item_id: template_id.to_string(),
        template_id: template_id.to_string(),
        variants: Vec::new(),
        lego_style_id: None,
    })
}

fn is_known_mcp_equip_slot(slot: &str) -> bool {
    matches!(
        slot,
        "Character"
            | "Backpack"
            | "Pickaxe"
            | "Glider"
            | "Dance"
            | "ItemWrap"
            | "Kicks"
            | "Vehicle"
            | "SkyDiveContrail"
            | "MusicPack"
            | "LoadingScreen"
            | "Sidekick"
            | "JamTrack"
            | "Instrument"
            | "LEGOKit"
    )
}

/// Online Multiplayer enforces cosmetic compatibility locks by default.
/// Offline local sandbox disables enforcement.
fn cosmetic_locks_enforced(state: &AppState) -> bool {
    state.config.storage.effective_mode(&state.config.project) == StorageMode::OnlineMultiplayer
}

fn equipped_outfit_for_locks(vault: &AccountVault) -> String {
    if let Some(entry) = vault
        .locker_v4_loadouts
        .get(&vault.active_locker_v4_id)
        .and_then(|loadout| loadout.slots.character.as_ref())
    {
        if !entry.template_id.trim().is_empty() {
            return entry.template_id.clone();
        }
    }
    vault
        .profiles
        .get("athena")
        .and_then(|profile| profile.stats.get("attributes"))
        .and_then(|attrs| attrs.get("favorite_character"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn enforce_cosmetic_lock(
    vault: &AccountVault,
    slot: &str,
    template_id: &str,
    enforce_locks: bool,
) -> Result<(), String> {
    if !enforce_locks || slot.eq_ignore_ascii_case("Character") || template_id.trim().is_empty() {
        return Ok(());
    }
    let table = cosmetic_locks::CosmeticLockTable::load_from_catalog(StdPath::new(
        "assets/cosmetics/catalog.json",
    ));
    let outfit = equipped_outfit_for_locks(vault);
    table.enforce_equip(slot, template_id, &outfit, true)
}

/// Apply one equipped item to every Athena view the client reads: favorite
/// stats, the legacy CosmeticLocker item, and the active Locker V4 loadout.
/// `allow_grant` is true only for the trusted portal/Discord equip path; game
/// profile `EquipBattleRoyaleCustomization` calls must use an item already in
/// the account's Athena inventory.
#[cfg(test)]
fn apply_equip_to_vault(
    vault: &mut AccountVault,
    slot: &str,
    template_id: &str,
    index: usize,
    allow_grant: bool,
) -> Result<(), String> {
    apply_equip_to_vault_with_locks(vault, slot, template_id, index, allow_grant, true)
}

fn apply_equip_to_vault_with_locks(
    vault: &mut AccountVault,
    slot: &str,
    template_id: &str,
    index: usize,
    allow_grant: bool,
    enforce_locks: bool,
) -> Result<(), String> {
    if !is_known_mcp_equip_slot(slot) {
        return Err(format!("Unknown loadout slot: {slot}"));
    }
    let template_id = template_id.trim();
    if !template_id.is_empty() && !is_valid_custom_template_id(template_id) {
        return Err("Invalid template ID.".to_string());
    }
    {
        let athena = vault
            .profiles
            .get("athena")
            .ok_or_else(|| "athena profile missing".to_string())?;
        if !template_id.is_empty() && !athena.items.contains_key(template_id) && !allow_grant {
            return Err(format!("Item {template_id} is not owned by this account."));
        }
    }
    // Check compatibility before any mutation so a rejected equip leaves the
    // locker, favorite stats and inventory untouched.
    enforce_cosmetic_lock(vault, slot, template_id, enforce_locks)?;

    let loadout_id = vault.active_locker_v4_id.clone();
    if let Some(loadout) = vault.locker_v4_loadouts.get_mut(&loadout_id) {
        let single = locker_v4_entry(template_id);
        match slot {
            "Character" => loadout.slots.character = single,
            "Backpack" => loadout.slots.backpack = single,
            "Pickaxe" => loadout.slots.pickaxe = single,
            "Glider" => loadout.slots.glider = single,
            "SkyDiveContrail" => loadout.slots.skydive_contrail = single,
            "MusicPack" => loadout.slots.music_pack = single,
            "LoadingScreen" => loadout.slots.loading_screen = single,
            "Vehicle" => loadout.slots.vehicle_body = single,
            "Instrument" => loadout.slots.instrument_guitar = single,
            "Kicks" => loadout.slots.kicks = single,
            "Sidekick" => loadout.slots.sidekick = single,
            "LEGOKit" => loadout.slots.lego_kit = single,
            "Dance" => {
                while loadout.slots.dance.len() < 6 {
                    loadout.slots.dance.push(None);
                }
                let idx = index.min(5);
                loadout.slots.dance[idx] = single;
            }
            "ItemWrap" => {
                while loadout.slots.item_wrap.len() < 7 {
                    loadout.slots.item_wrap.push(None);
                }
                let idx = index.min(6);
                loadout.slots.item_wrap[idx] = single;
            }
            "JamTrack" => {
                let idx = index.min(19);
                while loadout.slots.jam_tracks.len() <= idx {
                    loadout.slots.jam_tracks.push(None);
                }
                loadout.slots.jam_tracks[idx] = single;
            }
            _ => {}
        }
        loadout.updated_at = Utc::now();
    }

    let athena = vault
        .profiles
        .get_mut("athena")
        .ok_or_else(|| "athena profile missing".to_string())?;
    if !template_id.is_empty() && allow_grant && !athena.items.contains_key(template_id) {
        athena
            .items
            .entry(template_id.to_string())
            .or_insert_with(|| McpItem {
                template_id: template_id.to_string(),
                attributes: json!({
                    "item_seen": false,
                    "purchased_via": "ProjectR-PortalEquip"
                }),
                quantity: 1,
            });
    }
    if let Some(attrs) = athena
        .stats
        .get_mut("attributes")
        .and_then(Value::as_object_mut)
    {
        apply_equip_slot(attrs, slot, template_id, index);
    }
    if let Some(locker) = athena.items.get_mut("CosmeticLocker:cosmeticlocker_athena") {
        if let Some(slots) = locker
            .attributes
            .get_mut("locker_slots_data")
            .and_then(|value| value.get_mut("slots"))
            .and_then(Value::as_object_mut)
        {
            let len = match slot {
                "Dance" => 6,
                "ItemWrap" => 7,
                _ => 1,
            };
            if let Some(slot_obj) = slots.get_mut(slot).and_then(Value::as_object_mut) {
                let items = slot_obj
                    .entry("items".to_string())
                    .or_insert_with(|| json!(vec![String::new(); len]));
                if let Some(list) = items.as_array_mut() {
                    while list.len() < len {
                        list.push(json!(""));
                    }
                    let idx = if len == 1 { 0 } else { index.min(len - 1) };
                    list[idx] = json!(template_id);
                }
            }
        }
    }
    athena.rvn += 1;
    athena.command_revision += 1;
    athena.updated = Utc::now();
    vault.updated_at = Utc::now();
    Ok(())
}

fn send_profile_refresh(state: &AppState, account_id: &str, reason: &str) {
    let display_name = social::display_name_for(state, account_id);
    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza_named(
        account_id,
        reason,
        Some(&display_name),
    ));
}

/// Push a profile refresh to every known account (or the offline default).
fn broadcast_profile_refresh(state: &AppState, reason: &str) {
    let mut accounts = state.store.list_account_ids().unwrap_or_default();
    if accounts.is_empty() {
        accounts.push("ProjectR_OfflineUser".to_string());
    }
    for account_id in accounts {
        send_profile_refresh(state, &account_id, reason);
    }
}

/// Offline pass tier claim: raises the track, records claimed tiers, grants a
/// reward from the newest manifest cosmetics (or built-in catalog), updates the
/// Athena profile `book_level` / `book_purchased` and optionally equips a slot.
fn claim_offline_pass_tiers(
    state: &AppState,
    account_id: &str,
    kind: PassKind,
    tiers: &[u32],
    equip: Option<(String, String, usize)>,
) -> Result<(AccountVault, Vec<u32>, Vec<String>), String> {
    let mut progress = passes::load_passes(state, account_id);
    let mut claimed: Vec<u32> = Vec::new();
    for &tier in tiers {
        if passes::offline_claim_tier_on(&mut progress, kind, tier).is_ok()
            && !claimed.contains(&tier)
        {
            claimed.push(tier);
        }
    }
    if claimed.is_empty() {
        return Err("No valid pass tiers were requested.".to_string());
    }
    claimed.sort_unstable();
    passes::save_passes(state, &progress)?;
    let track_level = passes::track_level(&progress, kind);
    let max_tier = claimed.iter().copied().max().unwrap_or(1);
    let manifest = manifest_snapshot(state);
    let build = auto_update::active_build_version(state);
    let season = season_num_from_version(&build);

    let mut pool: Vec<String> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for asset in &manifest.cosmetics {
        let template = asset.template_id.clone().unwrap_or_else(|| {
            let kind_name = if asset.kind.trim().is_empty() {
                "AthenaCharacter"
            } else {
                asset.kind.trim()
            };
            format!("{kind_name}:{}", asset.id)
        });
        if seen.insert(template.clone()) {
            pool.push(template);
        }
    }
    for seed in catalog::preseeded_cosmetic_catalog() {
        if seen.insert(seed.template_id.to_string()) {
            pool.push(seed.template_id.to_string());
        }
    }

    let mut granted: Vec<String> = Vec::new();
    let vault = state.store.mutate_account(account_id, |vault| {
        catalog::sync_vault_to_build(vault, &build, Some(manifest.as_ref()));
        vault.battle_pass_level = vault.battle_pass_level.max(max_tier).min(1000);
        let desired_book_level = vault.battle_pass_level.max(track_level).max(max_tier);
        let athena = vault
            .profiles
            .get_mut("athena")
            .ok_or_else(|| "athena profile missing".to_string())?;
        for tier in &claimed {
            if pool.is_empty() {
                break;
            }
            let template = &pool[(*tier as usize - 1) % pool.len()];
            athena
                .items
                .entry(template.clone())
                .or_insert_with(|| McpItem {
                    template_id: template.clone(),
                    attributes: json!({
                        "item_seen": false,
                        "purchased_via": "ProjectR-OfflinePass",
                        "tier": tier
                    }),
                    quantity: 1,
                });
            if !granted.iter().any(|g| g == template) {
                granted.push(template.clone());
            }
        }
        if let Some(attrs) = athena
            .stats
            .get_mut("attributes")
            .and_then(|v| v.as_object_mut())
        {
            attrs.insert("book_level".to_string(), json!(desired_book_level));
            attrs.insert("book_purchased".to_string(), json!(true));
            attrs.insert("season_num".to_string(), json!(season));
            attrs.insert(
                "battle_pass_level".to_string(),
                json!(vault.battle_pass_level),
            );
            if let Some((slot, item, index)) = equip.as_ref() {
                apply_equip_slot(attrs, slot, item, *index);
            }
        }
        athena.rvn += 1;
        athena.command_revision += 1;
        athena.updated = Utc::now();
        Ok(())
    })?;
    Ok((vault, claimed, granted))
}

fn locker_mode_from_query(
    query: &HashMap<String, String>,
    vault_mode: project_r_shared::ProgressionMode,
) -> mcp::athena::LockerMode {
    let requested = query
        .get("lockerMode")
        .or_else(|| query.get("locker_mode"))
        .map(|value| value.trim().to_ascii_lowercase());
    match requested.as_deref() {
        Some("everythingraw") | Some("everything_raw") | Some("raw") | Some("unlockall") => {
            mcp::athena::LockerMode::EverythingRaw
        }
        Some("progression") => mcp::athena::LockerMode::Progression,
        Some("cleanall") | Some("clean_all") | Some("clean") => mcp::athena::LockerMode::CleanAll,
        _ => match vault_mode {
            project_r_shared::ProgressionMode::Progression => mcp::athena::LockerMode::Progression,
            project_r_shared::ProgressionMode::UnlockAll => mcp::athena::LockerMode::CleanAll,
        },
    }
}

fn athena_profile_via_mcp(
    account_id: &str,
    profile: &project_r_shared::McpProfile,
    mode: &mcp::athena::LockerMode,
) -> Value {
    let mut catalog = Vec::new();
    let mut owned_ids = Vec::new();
    let mut banners = Vec::new();

    for (item_key, item) in &profile.items {
        let template_id = item.template_id.trim();
        if template_id.is_empty()
            || template_id == "CosmeticLocker:cosmeticlocker_athena"
            || item_key == "sandbox_loadout"
        {
            continue;
        }
        if template_id.starts_with("AthenaBannerToken:")
            || template_id.starts_with("AthenaBanner:")
            || template_id.starts_with("Banner:")
        {
            banners.push((item_key.clone(), template_id.to_string()));
            continue;
        }
        let attrs = &item.attributes;
        let icon_path = attrs
            .get("icon_preview")
            .or_else(|| attrs.get("icon_path"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let variants = attrs
            .get("variants")
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<Vec<mcp::athena::VariantChannel>>(value).ok()
            })
            .unwrap_or_default();
        let is_unreleased = attrs
            .get("unreleased")
            .and_then(Value::as_bool)
            .or_else(|| {
                attrs
                    .get("released")
                    .and_then(Value::as_bool)
                    .map(|released| !released)
            })
            .unwrap_or(false);
        owned_ids.push(template_id.to_string());
        catalog.push(mcp::athena::CosmeticAsset {
            template_id: template_id.to_string(),
            backend_type: template_id
                .split(':')
                .next()
                .unwrap_or(template_id)
                .to_string(),
            icon_path,
            variants,
            is_unreleased,
        });
    }

    let mut loadout = mcp::athena::LockerLoadout::default();
    if let Some(attrs) = profile
        .items
        .get("sandbox_loadout")
        .or_else(|| profile.items.get("CosmeticLocker:cosmeticlocker_athena"))
        .map(|item| &item.attributes)
    {
        let slots = attrs.pointer("/locker_slots_data/slots");
        let slot_item = |names: &[&str], index: usize| -> Option<String> {
            names.iter().find_map(|name| {
                slots
                    .and_then(|slots| slots.get(*name))
                    .and_then(|slot| slot.get("items"))
                    .and_then(|items| items.get(index))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        };
        let replace = |target: &mut String, names: &[&str], index: usize| {
            if let Some(value) = slot_item(names, index) {
                if !value.trim().is_empty() {
                    *target = value;
                }
            }
        };
        replace(&mut loadout.character, &["Character"], 0);
        replace(&mut loadout.backpack, &["Backpack"], 0);
        replace(&mut loadout.pickaxe, &["Pickaxe"], 0);
        replace(&mut loadout.glider, &["Glider"], 0);
        replace(&mut loadout.contrail, &["SkyDiveContrail"], 0);
        replace(&mut loadout.music_pack, &["MusicPack"], 0);
        replace(&mut loadout.loading_screen, &["LoadingScreen"], 0);
        replace(&mut loadout.shoes, &["Shoes", "Kicks"], 0);
        for index in 0..loadout.dances.len() {
            replace(&mut loadout.dances[index], &["Dance"], index);
        }
        for index in 0..loadout.item_wraps.len() {
            replace(&mut loadout.item_wraps[index], &["ItemWrap"], index);
        }
        for index in 0..loadout.jam_tracks.len() {
            replace(&mut loadout.jam_tracks[index], &["JamTrack"], index);
        }
        if let Some(icon) = attrs.get("banner_icon_template").and_then(Value::as_str) {
            if !icon.trim().is_empty() {
                loadout.banner_icon = icon.to_string();
            }
        }
        if let Some(color) = attrs.get("banner_color_template").and_then(Value::as_str) {
            if !color.trim().is_empty() {
                loadout.banner_color = color.to_string();
            }
        }
    }

    mcp::athena::build_athena_profile(
        account_id,
        i64::try_from(profile.rvn).unwrap_or(i64::MAX),
        mode,
        &catalog,
        &owned_ids,
        &loadout,
        &banners,
    )
}

async fn mcp_client_command(
    Path((account_id, operation)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
    let client_version = extract_client_version(&headers, &state);
    let era = project_r_shared::eras::EraCapabilities::for_version(&client_version);
    let profile_key = query
        .get("profileId")
        .map(String::as_str)
        .unwrap_or("athena");

    let Some(parsed_profile) = McpProfileId::parse(profile_key) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!("Unsupported MCP profileId: {profile_key}"),
        );
    };

    let payload = body.map(|b| b.0).unwrap_or_else(|| json!({}));

    match operation.as_str() {
        "PurchaseCatalogEntry" => {
            let offer_id = payload
                .get("offerId")
                .or_else(|| payload.get("offer_id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if offer_id.is_empty() {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "Invalid purchase payload: missing offerId",
                );
            }
            let expected_price = payload
                .get("expectedTotalPrice")
                .or_else(|| payload.get("expected_total_price"))
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);

            // Persistent seasonal special packs (First-Time Join, Christmas,
            // New Year's). Only packs inside their UTC date window can be
            // purchased; one-time claims are enforced per account inside the vault.
            if let Some(pack) = crate::catalog::packs::find_active_pack(offer_id) {
                if expected_price >= 0 && expected_price != pack.vbucks_price {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        format!(
                            "Price mismatch for {}: expected {}, actual {}",
                            offer_id, expected_price, pack.vbucks_price
                        ),
                    );
                }
                let pack_for_claim = pack.clone();
                let build_ver = auto_update::active_build_version(&state);
                let manifest = manifest_snapshot(&state);
                let updated = state.store.mutate_account(&account_id, |vault| {
                    catalog::sync_vault_to_build(vault, &build_ver, Some(manifest.as_ref()));
                    if catalog::packs::is_pack_claimed(vault, &pack_for_claim.pack_id) {
                        return Err(format!(
                            "Special pack {} was already claimed on this account.",
                            pack_for_claim.offer_id
                        ));
                    }
                    if pack_for_claim.vbucks_price > 0 && vault.vbucks < pack_for_claim.vbucks_price
                    {
                        return Err(format!(
                            "Insufficient V-Bucks: have {}, need {}.",
                            vault.vbucks, pack_for_claim.vbucks_price
                        ));
                    }
                    if !catalog::packs::claim_special_pack(vault, &account_id, &pack_for_claim) {
                        return Err(format!(
                            "Could not claim special pack {}.",
                            pack_for_claim.offer_id
                        ));
                    }
                    Ok(())
                });
                return match updated {
                    Ok(vault) => {
                        let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                            &account_id,
                            "SpecialPack_Claimed",
                        ));
                        let now = Utc::now();
                        let template_ids: Vec<String> = pack_for_claim
                            .rewards
                            .iter()
                            .map(|reward| reward.template_id.clone())
                            .collect();
                        let mut multi_update = Vec::new();
                        if let Some(common_core) = vault.profiles.get("common_core") {
                            multi_update
                                .push(catalog::packs::profile_multi_update(common_core, now));
                        }
                        if let Some(athena) = vault.profiles.get("athena") {
                            multi_update.push(catalog::packs::profile_multi_update(athena, now));
                        }
                        let primary = vault
                            .profiles
                            .get(parsed_profile.as_str())
                            .cloned()
                            .or_else(|| vault.profiles.get("athena").cloned())
                            .unwrap_or_else(|| vault.profiles["athena"].clone());
                        let purchase_id = Uuid::new_v4().to_string();
                        let receipt = json!({
                            "purchaseId": purchase_id,
                            "offerId": pack_for_claim.offer_id,
                            "packId": pack_for_claim.pack_id,
                            "templateIds": template_ids.clone(),
                            "totalMtxPaid": pack_for_claim.vbucks_price,
                            "vbucksBonus": pack_for_claim.vbucks_bonus,
                            "newVbucksBalance": vault.vbucks,
                            "claimedAt": now.to_rfc3339(),
                            "specialPack": true,
                        });
                        let notifications = vec![
                            json!({ "type": "CatalogPurchase", "receipt": receipt }),
                            json!({
                                "type": "GiftBoxGranted",
                                "giftBox": catalog::packs::GIFT_BOX_TEMPLATE,
                                "packId": pack_for_claim.pack_id,
                                "templateIds": template_ids,
                                "vbucksBonus": pack_for_claim.vbucks_bonus,
                            }),
                        ];
                        (
                            StatusCode::OK,
                            Json(json!({
                                "profileRevision": primary.rvn,
                                "profileId": primary.profile_id,
                                "profileChangesBaseRevision": primary.rvn.saturating_sub(1),
                                "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": primary }],
                                "profileCommandRevision": primary.command_revision,
                                "serverTime": now,
                                "multiUpdate": multi_update,
                                "notifications": notifications,
                                "responseVersion": 1,
                            })),
                        )
                    }
                    Err(e) => api_error(StatusCode::BAD_REQUEST, e),
                };
            }

            // Offline pass tier offers (e.g. SeasonTier_12, AthenaSeason:SeasonTier_12).
            if let Some((pass_name, tier)) = shop_ai::parse_pass_tier_offer(offer_id) {
                if expected_price > 0 {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        format!("Price mismatch for {offer_id}: offline pass tiers are free."),
                    );
                }
                let kind = PassKind::parse(&pass_name).unwrap_or(PassKind::Battle);
                let equip = parse_equip_payload(&payload);
                return match claim_offline_pass_tiers(&state, &account_id, kind, &[tier], equip) {
                    Ok((vault, claimed, granted)) => {
                        let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                            &account_id,
                            "PassTierClaimed",
                        ));
                        let profile = vault
                            .profiles
                            .get(parsed_profile.as_str())
                            .cloned()
                            .or_else(|| vault.profiles.values().next().cloned())
                            .unwrap_or_else(|| vault.profiles["athena"].clone());
                        (
                            StatusCode::OK,
                            Json(json!({
                                "profileRevision": profile.rvn,
                                "profileId": profile.profile_id,
                                "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                                "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                                "profileCommandRevision": profile.command_revision,
                                "serverTime": Utc::now(),
                                "notifications": [{
                                    "type": "CatalogPurchase",
                                    "receipt": {
                                        "purchaseId": Uuid::new_v4().to_string(),
                                        "offerId": offer_id,
                                        "claimedTiers": claimed,
                                        "templateIds": granted,
                                        "totalMtxPaid": 0,
                                        "pass": kind.as_str(),
                                        "offline": true
                                    }
                                }],
                                "responseVersion": 1
                            })),
                        )
                    }
                    Err(e) => api_error(StatusCode::BAD_REQUEST, e),
                };
            }

            let req = PurchaseCatalogRequest {
                offer_id: offer_id.to_string(),
                currency: payload
                    .get("currency")
                    .and_then(|v| v.as_str())
                    .unwrap_or("VB")
                    .to_string(),
                expected_total_price: expected_price,
                game_context: payload
                    .get("gameContext")
                    .or_else(|| payload.get("game_context"))
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string),
            };
            let manifest = manifest_snapshot(&state);
            let build = auto_update::active_build_version(&state);
            let catalog =
                if let Some(permanent_offer) = permanent_shop::find_offer(offer_id, &build) {
                    project_r_shared::ShopAiCatalog {
                        rotation_id: permanent_shop::PERMANENT_SHOP_ID.to_string(),
                        generated_at: Utc::now(),
                        expires_at: permanent_shop::permanent_expiration_utc(),
                        curator_summary: "Permanent 26-section Mega-Shop".to_string(),
                        featured: vec![permanent_shop::offer_as_shop_ai_entry(&permanent_offer)],
                        daily: Vec::new(),
                        curated_bundles: Vec::new(),
                    }
                } else {
                    match get_or_refresh_shop(&state).await {
                        Ok(c) => c,
                        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
                    }
                };
            let mut receipt = None;
            let updated = state.store.mutate_account(&account_id, |vault| {
                catalog::sync_vault_to_build(vault, &build, Some(manifest.as_ref()));
                let r = shop_ai::execute_purchase(vault, &catalog, &req)?;
                receipt = Some(r);
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &account_id,
                        "ShopAI_Purchase",
                    ));
                    let Some(profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "profile missing after mutation",
                        );
                    };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [{ "type": "CatalogPurchase", "receipt": receipt }],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        "GiftCatalogEntry" => {
            let offer_id = payload
                .get("offerId")
                .or_else(|| payload.get("offer_id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if offer_id.is_empty() {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "Invalid gift payload: missing offerId",
                );
            }
            let expected_price = payload
                .get("expectedTotalPrice")
                .or_else(|| payload.get("expected_total_price"))
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            let gift_info = payload.get("giftInfo").or_else(|| payload.get("gift_info"));
            let pick_str = |keys: &[&str]| -> Option<String> {
                for key in keys {
                    if let Some(v) = payload.get(*key).and_then(|v| v.as_str()) {
                        let t = v.trim();
                        if !t.is_empty() {
                            return Some(t.chars().take(200).collect());
                        }
                    }
                    if let Some(v) = gift_info.and_then(|g| g.get(*key)).and_then(|v| v.as_str()) {
                        let t = v.trim();
                        if !t.is_empty() {
                            return Some(t.chars().take(200).collect());
                        }
                    }
                }
                None
            };
            let recipient = pick_str(&[
                "recipientAccountId",
                "recipient_account_id",
                "receiverAccountId",
                "receiver_account_id",
                "recipient",
                "giftRecipientId",
                "toAccountId",
            ])
            .unwrap_or_default();
            if !crate::progression::valid_account_id(&recipient) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "Invalid gift payload: missing or invalid recipientAccountId",
                );
            }
            if recipient.eq_ignore_ascii_case(&account_id) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "You cannot gift a catalog item to yourself.",
                );
            }
            let gift_wrap = pick_str(&["giftWrapId", "gift_wrap_id", "wrapId", "wrapTemplateId"]);
            let gift_message =
                pick_str(&["message", "giftMessage", "gift_message", "personalMessage"]);
            let catalog = match get_or_refresh_shop(&state).await {
                Ok(c) => c,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let mut gift_receipt: Option<shop_ai::GiftReceipt> = None;
            let updated = state.store.mutate_account(&account_id, |vault| {
                let receipt = shop_ai::execute_gift(
                    vault,
                    &catalog,
                    offer_id,
                    expected_price,
                    &recipient,
                    gift_wrap.as_deref(),
                    gift_message.as_deref(),
                )?;
                gift_receipt = Some(receipt);
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let Some(receipt) = gift_receipt else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "gift receipt missing",
                        );
                    };
                    // Deliver the gifted templates to the recipient's athena profile.
                    let delivered =
                        state
                            .store
                            .mutate_account(&receipt.recipient_account_id, |rv| {
                                let Some(athena) = rv.profiles.get_mut("athena") else {
                                    return Err(
                                    "Recipient account has no athena profile to receive the gift."
                                        .to_string(),
                                );
                                };
                                for tid in &receipt.template_ids {
                                    athena.items.insert(
                                        tid.clone(),
                                        McpItem {
                                            template_id: tid.clone(),
                                            attributes: json!({
                                                "item_seen": false,
                                                "purchased_via": "ProjectR-Gift",
                                                "gifted_by": receipt.sender_account_id,
                                                "gift_message": receipt.message,
                                            }),
                                            quantity: 1,
                                        },
                                    );
                                }
                                athena.rvn += 1;
                                athena.command_revision += 1;
                                athena.updated = Utc::now();
                                Ok(())
                            });
                    if let Err(err) = delivered {
                        // Refund the sender when delivery fails; never report success.
                        let refunded = state.store.mutate_account(&account_id, |v| {
                            v.vbucks = v.vbucks.saturating_add(receipt.total_mtx_paid);
                            if let Some(common_core) = v.profiles.get_mut("common_core") {
                                if let Some(mtx) =
                                    common_core.items.get_mut("Currency:MtxPurchased")
                                {
                                    mtx.quantity = v.vbucks;
                                }
                                common_core.rvn += 1;
                                common_core.command_revision += 1;
                                common_core.updated = Utc::now();
                            }
                            Ok(())
                        });
                        match refunded {
                            Ok(_) => {
                                let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                                    &account_id,
                                    "ShopAI_GiftRefunded",
                                ));
                                return api_error(
                                    StatusCode::BAD_GATEWAY,
                                    format!("Gift delivery failed; sender refunded. {err}"),
                                );
                            }
                            Err(refund_err) => {
                                tracing::error!(
                                    "Gift delivery failed for {} and sender refund for {} failed: {err}; {refund_err}",
                                    receipt.recipient_account_id,
                                    account_id
                                );
                                return api_error(
                                    StatusCode::INTERNAL_SERVER_ERROR,
                                    format!(
                                        "Gift delivery failed and the sender refund failed: {err}; refund error: {refund_err}"
                                    ),
                                );
                            }
                        }
                    }
                    let gift_record = json!({
                        "receipt": receipt,
                        "delivered": true,
                        "deliveredAt": Utc::now(),
                    });
                    let _ = state.registry.kv_put(
                        crate::registry::KvTable::Gifts,
                        &format!("gift:{}", receipt.purchase_id),
                        &gift_record.to_string(),
                    );
                    let _ = state.registry.kv_put(
                        crate::registry::KvTable::Gifts,
                        &format!(
                            "recipient:{}:{}",
                            receipt.recipient_account_id, receipt.purchase_id
                        ),
                        &gift_record.to_string(),
                    );
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &account_id,
                        "ShopAI_GiftSent",
                    ));
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &receipt.recipient_account_id,
                        "ShopAI_GiftReceived",
                    ));
                    let profile = vault
                        .profiles
                        .get(parsed_profile.as_str())
                        .cloned()
                        .or_else(|| vault.profiles.values().next().cloned())
                        .unwrap_or_else(|| vault.profiles["common_core"].clone());
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [{ "type": "GiftSent", "receipt": gift_record }],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        "RefundMtxPurchase" => {
            let req: RefundMtxRequest = match serde_json::from_value(payload) {
                Ok(r) => r,
                Err(e) => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        format!("Invalid refund payload: {e}"),
                    )
                }
            };
            let mut refunded = None;
            let updated = state.store.mutate_account(&account_id, |vault| {
                let r = shop_ai::execute_refund(vault, &req)?;
                refunded = Some(r);
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &account_id,
                        "ShopAI_Refund",
                    ));
                    let Some(profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "profile missing after mutation",
                        );
                    };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [{ "type": "MtxRefund", "receipt": refunded }],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        "SetCosmeticLockerSlot" => {
            let category = payload
                .get("category")
                .and_then(|v| v.as_str())
                .unwrap_or("Character")
                .to_string();
            let item_to_slot = payload
                .get("itemToSlot")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !era.supports_slot(&category) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Slot '{category}' is not supported on client build {}.",
                        era.version
                    ),
                );
            }
            if !item_to_slot.is_empty() && !era.supports_template_id(&item_to_slot) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Item '{item_to_slot}' is not supported on client build {}.",
                        era.version
                    ),
                );
            }
            let slot_idx = payload
                .get("slotIndex")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as usize;
            let slot_idx = match category.as_str() {
                "Dance" => slot_idx.min(5),
                "ItemWrap" => slot_idx.min(6),
                "JamTrack" => slot_idx.min(19),
                _ => 0,
            };
            let locker_id = payload
                .get("lockerItem")
                .and_then(|v| v.as_str())
                .unwrap_or("CosmeticLocker:cosmeticlocker_athena")
                .to_string();

            let enforce_locks = cosmetic_locks_enforced(&state);
            let updated = state.store.mutate_account(&account_id, |vault| {
                enforce_cosmetic_lock(vault, &category, &item_to_slot, enforce_locks)?;
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                if let Some(locker) = athena.items.get_mut(&locker_id) {
                    if let Some(slots) = locker
                        .attributes
                        .get_mut("locker_slots_data")
                        .and_then(|d| d.get_mut("slots"))
                        .and_then(|s| s.as_object_mut())
                    {
                        let entry = slots
                            .entry(category.clone())
                            .or_insert_with(|| json!({ "items": [""], "activeVariants": [] }));
                        if let Some(arr) = entry.get_mut("items").and_then(|i| i.as_array_mut()) {
                            let max_len = match category.as_str() {
                                "Dance" => 6,
                                "ItemWrap" => 7,
                                "JamTrack" => 20,
                                _ => 1,
                            };
                            while arr.len() < max_len {
                                arr.push(json!(""));
                            }
                            arr[slot_idx] = json!(item_to_slot);
                        }
                    }
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                athena.updated = Utc::now();
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    state.xmpp_hub.send_profile_refresh(&account_id, "athena");
                    send_profile_refresh(&state, &account_id, "SetCosmeticLockerSlot_Updated");
                    let Some(profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "profile missing after mutation",
                        );
                    };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        "EquipBattleRoyaleCustomization" => {
            let slot_name = payload
                .get("slotName")
                .and_then(|v| v.as_str())
                .unwrap_or("Character");
            let item_to_slot = payload
                .get("itemToSlot")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let index = payload
                .get("indexWithinSlot")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as usize;
            if !era.supports_slot(slot_name) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Slot '{slot_name}' is not supported on client build {}.",
                        era.version
                    ),
                );
            }
            if !item_to_slot.is_empty() && !era.supports_template_id(&item_to_slot) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Item '{item_to_slot}' is not supported on client build {}.",
                        era.version
                    ),
                );
            }

            let enforce_locks = cosmetic_locks_enforced(&state);
            let updated = state.store.mutate_account(&account_id, |vault| {
                apply_equip_to_vault_with_locks(
                    vault,
                    slot_name,
                    &item_to_slot,
                    index,
                    false,
                    enforce_locks,
                )
            });
            match updated {
                Ok(vault) => {
                    state.xmpp_hub.send_profile_refresh(&account_id, "athena");
                    send_profile_refresh(
                        &state,
                        &account_id,
                        "EquipBattleRoyaleCustomization_Updated",
                    );
                    let Some(profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "profile missing after mutation",
                        );
                    };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        "SetCosmeticLockerBanner" => {
            let icon_payload = payload
                .get("bannerIconTemplateName")
                .or_else(|| payload.get("bannerIconTemplate"))
                .or_else(|| payload.get("banner_icon_template"))
                .or_else(|| payload.get("bannerIconId"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let color_payload = payload
                .get("bannerColorTemplateName")
                .or_else(|| payload.get("bannerColorTemplate"))
                .or_else(|| payload.get("banner_color_template"))
                .or_else(|| payload.get("bannerColorId"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let valid_banner_value = |value: &str| {
                !value.is_empty()
                    && value.len() <= 64
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
            };
            if (!icon_payload.is_empty() && !valid_banner_value(icon_payload))
                || (!color_payload.is_empty() && !valid_banner_value(color_payload))
            {
                return api_error(StatusCode::BAD_REQUEST, "Invalid banner template name.");
            }
            if icon_payload.is_empty() && color_payload.is_empty() {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "Missing bannerIconTemplateName or bannerColorTemplateName.",
                );
            }
            let requested_icon = icon_payload.to_string();
            let requested_color = color_payload.to_string();
            let locker_id = payload
                .get("lockerItem")
                .and_then(Value::as_str)
                .unwrap_or("CosmeticLocker:cosmeticlocker_athena")
                .to_string();

            let updated = state.store.mutate_account(&account_id, |vault| {
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                let existing = athena
                    .items
                    .get(&locker_id)
                    .or_else(|| athena.items.get("CosmeticLocker:cosmeticlocker_athena"))
                    .map(|item| item.attributes.clone())
                    .unwrap_or(Value::Null);
                let resolved_icon = if requested_icon.is_empty() {
                    existing
                        .get("banner_icon_template")
                        .and_then(Value::as_str)
                        .unwrap_or("StandardBanner1")
                        .to_string()
                } else {
                    requested_icon.clone()
                };
                let resolved_color = if requested_color.is_empty() {
                    existing
                        .get("banner_color_template")
                        .and_then(Value::as_str)
                        .unwrap_or("DefaultColor1")
                        .to_string()
                } else {
                    requested_color.clone()
                };
                for target_id in [
                    locker_id.as_str(),
                    "CosmeticLocker:cosmeticlocker_athena",
                    "sandbox_loadout",
                ] {
                    if let Some(locker) = athena.items.get_mut(target_id) {
                        if let Some(attrs) = locker.attributes.as_object_mut() {
                            attrs.insert("banner_icon_template".to_string(), json!(resolved_icon));
                            attrs
                                .insert("banner_color_template".to_string(), json!(resolved_color));
                        }
                    }
                }
                if let Some(attrs) = athena
                    .stats
                    .get_mut("attributes")
                    .and_then(Value::as_object_mut)
                {
                    attrs.insert("banner_icon".to_string(), json!(resolved_icon));
                    attrs.insert("banner_color".to_string(), json!(resolved_color));
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                athena.updated = Utc::now();
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    state.xmpp_hub.send_profile_refresh(&account_id, "athena");
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &account_id,
                        "SetCosmeticLockerBanner_Updated",
                    ));
                    let Some(profile) = vault
                        .profiles
                        .get(parsed_profile.as_str())
                        .cloned()
                        .or_else(|| vault.profiles.get("athena").cloned())
                    else {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "profile missing after mutation",
                        );
                    };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        // Save the World campaign MCP operations (Hero Loadouts, Survivors,
        // CraftWorldItem & Founder/Starter/daily-quest progression).
        "CraftWorldItem"
        | "CraftItem"
        | "CraftAndEquipWorldItem"
        | "CraftWeapon"
        | "AssignHeroToLoadout"
        | "SetHeroLoadout"
        | "SetActiveHeroLoadout"
        | "AssignHero"
        | "AssignHeroToAll"
        | "AssignSupportHero"
        | "AssignHeroes"
        | "AssignSurvivor"
        | "AssignSurvivorToSquad"
        | "SetSurvivorSquad"
        | "ClaimDailyQuest"
        | "ClaimSTWQuest"
        | "ClaimSTWMissionQuest"
        | "ClaimStarterPack"
        | "ClaimStarter"
        | "ClaimStarterPackRewards"
        | "ClaimFounderRewards"
        | "ClaimFounderPack"
        | "ClaimFounder"
        | "UpgradeFounderPack"
        | "ResetDailyQuests" => {
            let (campaign_profile, result, notification) =
                match campaign::apply_mcp_operation(&state, &account_id, &operation, &payload) {
                    Ok(outcome) => outcome,
                    Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
                };
            let mcp_profile = campaign::profile_to_mcp_json(&state, &account_id, &campaign_profile);
            let rvn = mcp_profile.get("rvn").and_then(Value::as_u64).unwrap_or(1);
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                &notification,
            ));
            let body = json!({
                "profileRevision": rvn,
                "profileId": "campaign",
                "profileChangesBaseRevision": rvn.saturating_sub(1),
                "profileChanges": [{
                    "changeType": "fullProfileUpdate",
                    "profile": mcp_profile,
                }],
                "profileCommandRevision": rvn,
                "serverTime": Utc::now().to_rfc3339(),
                "responseVersion": 1,
                "notifications": [{ "type": notification, "result": result }],
                "result": result,
                "accountId": account_id,
                "campaign": {
                    "profile": campaign_profile,
                    "heroLoadouts": campaign_profile.hero_loadouts,
                    "activeHeroLoadoutId": campaign_profile.active_hero_loadout_id,
                    "dailyQuests": campaign_profile.daily_quests,
                    "vbucksAlerts": campaign_profile.vbucks_alerts,
                    "powerLevel": campaign_profile.power_level,
                }
            });
            (StatusCode::OK, Json(body))
        }
        "ClaimMfaEnabled" => {
            let mut kind = payload
                .get("pass")
                .and_then(|v| v.as_str())
                .and_then(PassKind::parse)
                .unwrap_or(PassKind::Battle);
            let mut tiers: Vec<u32> = payload
                .get("tier")
                .and_then(|v| v.as_u64())
                .map(|t| vec![t as u32])
                .unwrap_or_default();
            if let Some(arr) = payload.get("tiers").and_then(|v| v.as_array()) {
                for t in arr {
                    if let Some(n) = t.as_u64() {
                        tiers.push(n as u32);
                    }
                }
            }
            if let Some(offer) = payload.get("offerId").and_then(|v| v.as_str()) {
                if let Some((pass_name, tier)) = shop_ai::parse_pass_tier_offer(offer) {
                    if let Some(parsed_kind) = PassKind::parse(&pass_name) {
                        kind = parsed_kind;
                    }
                    tiers.push(tier);
                }
            }
            if tiers.is_empty() {
                tiers = (1..=passes::MAX_TIER).collect();
            }
            tiers.retain(|t| *t >= 1 && *t <= passes::MAX_TIER);
            tiers.sort_unstable();
            tiers.dedup();
            if tiers.is_empty() {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "No valid pass tiers were requested.",
                );
            }
            let equip = parse_equip_payload(&payload);
            match claim_offline_pass_tiers(&state, &account_id, kind, &tiers, equip) {
                Ok((vault, claimed, granted)) => {
                    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                        &account_id,
                        "ClaimMfaEnabled",
                    ));
                    let profile = vault
                        .profiles
                        .get(parsed_profile.as_str())
                        .cloned()
                        .or_else(|| vault.profiles.values().next().cloned())
                        .unwrap_or_else(|| vault.profiles["athena"].clone());
                    (
                        StatusCode::OK,
                        Json(json!({
                            "profileRevision": profile.rvn,
                            "profileId": profile.profile_id,
                            "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
                            "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
                            "profileCommandRevision": profile.command_revision,
                            "serverTime": Utc::now(),
                            "notifications": [{
                                "type": "PassTierClaimed",
                                "pass": kind.as_str(),
                                "claimedTiers": claimed,
                                "templateIds": granted,
                                "offline": true
                            }],
                            "responseVersion": 1
                        })),
                    )
                }
                Err(e) => api_error(StatusCode::BAD_REQUEST, e),
            }
        }
        _ => {
            let build_ver = auto_update::active_build_version(&state);
            let manifest = manifest_snapshot(&state);
            let login_operation = matches!(
                operation.as_str(),
                "QueryProfile" | "ClientQuestLogin" | "QueryProfileBatch"
            );
            let mut first_join_granted = false;
            let vault = match state.store.mutate_account_changed(&account_id, |vault| {
                let mut changed =
                    catalog::sync_vault_to_build(vault, &build_ver, Some(manifest.as_ref()));
                if login_operation && catalog::packs::ensure_first_time_join_pack(vault) {
                    first_join_granted = true;
                    changed = true;
                }
                Ok(changed)
            }) {
                Ok(v) => v,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            if first_join_granted {
                let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                    &account_id,
                    "FirstTimeJoinPack_Granted",
                ));
            }
            let Some(mut profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                return api_error(StatusCode::NOT_FOUND, "Profile not found");
            };
            // Hide categories this client cannot load. The saved vault keeps
            // every equipped item (for example Kicks equipped on v44.10).
            project_r_shared::eras::filter_profile_for_version(&mut profile, &era);
            let athena_profile =
                if operation == "QueryProfile" && parsed_profile.as_str() == "athena" {
                    Some(athena_profile_via_mcp(
                        &account_id,
                        &profile,
                        &locker_mode_from_query(&query, vault.progression_mode),
                    ))
                } else {
                    None
                };
            let notifications = if first_join_granted {
                vec![json!({
                    "type": "GiftBoxGranted",
                    "giftBox": catalog::packs::GIFT_BOX_TEMPLATE,
                    "packId": catalog::packs::FIRST_TIME_JOIN_PACK_ID,
                    "vbucksBonus": 1000,
                })]
            } else {
                Vec::new()
            };
            let mut resp = json!({
                "profileRevision": profile.rvn,
                "profileId": profile.profile_id,
                "profileChangesBaseRevision": profile.rvn,
                "profileChanges": [{
                    "changeType": "fullProfileUpdate",
                    "profile": profile,
                    "name": "profile",
                }],
                "profileCommandRevision": profile.command_revision,
                "serverTime": Utc::now(),
                "multiUpdate": [],
                "notifications": notifications,
                "responseVersion": 1
            });
            if let Some(built) = athena_profile {
                if let Some(profile_value) = built.pointer("/profileChanges/0/profile") {
                    resp["profileChanges"][0]["profile"] = profile_value.clone();
                }
            }
            (StatusCode::OK, Json(resp))
        }
    }
}

async fn locker_v4_get(
    Path((deployment_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match state
        .store
        .get_or_create_account(&account_id, "ProjectRUser")
    {
        Ok(vault) => {
            let active = vault
                .locker_v4_loadouts
                .get(&vault.active_locker_v4_id)
                .cloned();
            (
                StatusCode::OK,
                Json(json!({
                    "deploymentId": deployment_id,
                    "accountId": account_id,
                    "activeLoadoutId": vault.active_locker_v4_id,
                    "activeLoadout": active,
                    "loadouts": vault.locker_v4_loadouts
                })),
            )
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn locker_v4_put(
    Path((deployment_id, account_id, loadout_id)): Path<(String, String, String)>,
    State(state): State<Arc<AppState>>,
    Json(mut loadout): Json<LockerV4Loadout>,
) -> impl IntoResponse {
    loadout.deployment_id = deployment_id;
    loadout.account_id = account_id.clone();
    loadout.loadout_id = loadout_id.clone();
    loadout.updated_at = Utc::now();

    let updated = state.store.mutate_account(&account_id, |vault| {
        vault.active_locker_v4_id = loadout_id.clone();
        vault
            .locker_v4_loadouts
            .insert(loadout_id.clone(), loadout.clone());
        Ok(())
    });

    match updated {
        Ok(_) => {
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                "LockerV4_Update",
            ));
            (
                StatusCode::OK,
                Json(serde_json::to_value(loadout).unwrap_or_default()),
            )
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn req_unlock_all_flag(raw_body: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(raw_body) else {
        return false;
    };
    let flag = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("unlockAll") || flag("unlock_all") || flag("unlockEverything") {
        return true;
    }
    value
        .get("progressionMode")
        .or_else(|| value.get("progression_mode"))
        .and_then(Value::as_str)
        .map(|mode| {
            let normalized = mode.to_ascii_lowercase().replace(['_', '-', ' '], "");
            normalized == "unlockall"
        })
        .unwrap_or(false)
}

async fn match_reward(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> impl IntoResponse {
    let signature_header = headers
        .get("x-projectr-signature")
        .or_else(|| headers.get("x-signature"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    if let Err((status, err)) = security::verify_reward_request(&state, &headers, &raw_body) {
        return api_error(status, err);
    }
    // Client-side unlock-all flags are never accepted in Online Progression.
    let unlock_all_requested = headers
        .get("x-projectr-unlock-all")
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "unlock_all" | "unlockall"
            )
        })
        .unwrap_or(false)
        || req_unlock_all_flag(&raw_body);
    if unlock_all_requested && state.config.project.is_multiplayer() {
        return api_error(
            StatusCode::FORBIDDEN,
            "Unlock All flags are blocked in Online Progression mode.",
        );
    }
    let req: MatchRewardRequest = match serde_json::from_slice(&raw_body) {
        Ok(req) => req,
        Err(e) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid reward payload: {e}"),
            )
        }
    };
    // Strict human-only competitive gate: AI/bot participants never earn
    // rewards or enter leaderboards, even if a client submits their payload.
    if req.is_bot {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "Bots are blocked from leaderboards and rewards (human-only).",
                "code": "BOT_NOT_ELIGIBLE",
                "humanOnly": true,
                "accepted": false,
                "vbucks_awarded": 0,
                "new_vbucks_balance": 0,
                "breakdown": {
                    "elimination_vbucks": 0,
                    "win_vbucks": 0,
                    "stw_vbucks": 0,
                    "creative_party_vbucks": 0
                }
            })),
        );
    }
    let account_id = req
        .account_id
        .clone()
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    if !progression::valid_account_id(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.");
    }

    let mut reward_res = None;
    let mut xp_gained = 0u64;
    let mut quests_completed: Vec<String> = Vec::new();
    let now_utc = Utc::now();
    let reward_mode_dbg = format!("{:?}", req.mode);
    let updated = state.store.mutate_account(&account_id, |vault| {
        let before_xp = vault.xp;
        reward_res = Some(shop_ai::apply_match_reward(&state.config, vault, &req));
        xp_gained = vault.xp.saturating_sub(before_xp);
        // Advance daily/weekly quests for every rewarded mode.
        let creative_minutes = if reward_mode_dbg.contains("Creative") && req.creative_minutes > 0 {
            req.creative_minutes
        } else {
            0
        };
        let stw_done = reward_mode_dbg.contains("SaveTheWorld") && req.stw_mission_completed;
        quests_completed = shop::progress_match_quests(
            vault,
            now_utc,
            req.eliminations,
            req.victory_royale,
            creative_minutes,
            stw_done,
        );
        Ok(())
    });

    match updated {
        Ok(vault) => {
            // Every played mode feeds all four passes with the same XP.
            let mut pass_progress = passes::load_passes(&state, &account_id);
            pass_progress.grant_xp(xp_gained);
            let _ = passes::save_passes(&state, &pass_progress);
            // Server-authoritative online progression has its own table. The
            // offline override table is never read or written here.
            let Some(reward) = reward_res else {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, "reward result missing");
            };
            let body_hash = security::hex_encode(&Sha256::digest(&raw_body));
            let online_profile = match progression::record_online_reward(
                &state,
                &account_id,
                &req,
                &reward,
                &vault,
                xp_gained,
                body_hash,
                signature_header,
            ) {
                Ok(profile) => Some(profile),
                Err(err) => {
                    tracing::warn!("Online profile commit failed for {account_id}: {err}");
                    None
                }
            };
            // Persist full Save the World mission progression (SSDs, Ventures,
            // Dungeons, MSK, alerts, daily quests and schematics) into the
            // campaign profile alongside the shared vault reward.
            let mut campaign_rewards: Option<Value> = None;
            if reward_mode_dbg.contains("SaveTheWorld") && req.stw_mission_completed {
                let mission_id = req.stw_mission_id.clone().unwrap_or_default();
                let reward_source = req.reward_source.clone().unwrap_or_default();
                match campaign::apply_stw_mission_reward(
                    &state,
                    &account_id,
                    &mission_id,
                    &reward_source,
                    &req.schematics,
                ) {
                    Ok(rewards) => campaign_rewards = Some(rewards),
                    Err(err) => {
                        tracing::warn!(
                            "STW campaign progression update failed for {account_id}: {err}"
                        );
                    }
                }
            }
            state
                .xmpp_hub
                .send_profile_refresh(&account_id, "common_core");
            state.xmpp_hub.send_profile_refresh(&account_id, "athena");
            if reward_mode_dbg.contains("SaveTheWorld") {
                state.xmpp_hub.send_profile_refresh(&account_id, "campaign");
            }
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                "MatchReward",
            ));
            let mut body = serde_json::to_value(&reward).unwrap_or_default();
            if let Some(obj) = body.as_object_mut() {
                obj.insert("passes".to_string(), pass_progress.view());
                obj.insert("questsCompleted".to_string(), json!(quests_completed));
                obj.insert("serverAuthoritative".to_string(), json!(true));
                obj.insert(
                    "stw".to_string(),
                    json!({
                        "heroXp": vault.stw_hero_xp,
                        "ventureXp": vault.stw_venture_xp,
                        "schematics": vault.stw_schematics
                    }),
                );
                if let Some(rewards) = campaign_rewards {
                    obj.insert("campaignRewards".to_string(), rewards);
                }
                if let Some(profile) = online_profile {
                    obj.insert("onlineProfile".to_string(), json!(profile));
                }
            }
            (StatusCode::OK, Json(body))
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stw_missions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state
        .store
        .get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")
    {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "powerLevel": vault.stw_power_level,
                "twinePeaksUnlocked": vault.stw_twine_peaks_unlocked,
                "missions": vault.stw_missions
            })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn admin_locker_command(
    State(state): State<Arc<AppState>>,
    Json(cmd): Json<AdminLockerCommand>,
) -> impl IntoResponse {
    let account_id = match &cmd {
        AdminLockerCommand::Grant { account_id, .. }
        | AdminLockerCommand::Revoke { account_id, .. }
        | AdminLockerCommand::Pack { account_id, .. }
        | AdminLockerCommand::Bulk { account_id, .. }
        | AdminLockerCommand::ProgressiveLevel { account_id, .. }
        | AdminLockerCommand::SetVbucks { account_id, .. }
        | AdminLockerCommand::ResetRefundTickets { account_id, .. } => account_id
            .clone()
            .unwrap_or_else(|| "ProjectR_OfflineUser".to_string()),
    };

    let mut summary = String::new();
    let result = state.store.mutate_account(&account_id, |vault| {
        match &cmd {
            AdminLockerCommand::Grant {
                template_id,
                quantity,
                variants,
                ..
            } => {
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                athena.items.insert(
                    template_id.clone(),
                    McpItem {
                        template_id: template_id.clone(),
                        attributes: json!({
                            "item_seen": true,
                            "variants": variants.clone().unwrap_or_default(),
                            "granted_by": "ProjectR-Admin"
                        }),
                        quantity: quantity.unwrap_or(1),
                    },
                );
                athena.rvn += 1;
                athena.command_revision += 1;
                summary = format!("Granted {template_id}");
            }
            AdminLockerCommand::Revoke { template_id, .. } => {
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                athena.items.remove(template_id);
                athena.rvn += 1;
                athena.command_revision += 1;
                summary = format!("Revoked {template_id}");
            }
            AdminLockerCommand::Pack { pack_id, .. } => {
                let pack_items = match pack_id.as_str() {
                    "alpha_founders" => vec![
                        "AthenaCharacter:CID_Alpha_OT3_Recon_Specialist",
                        "AthenaCharacter:CID_Alpha_OT6_Outlander_Prototype",
                        "AthenaCharacter:CID_Alpha_OT11_Constructor_Vanguard",
                        "AthenaGlider:Glider_Founder_Umbrella",
                    ],
                    "c5s4_doom" => vec![
                        "AthenaCharacter:CID_C5S4_Doom_Armor",
                        "AthenaCharacter:CID_C5S4_WarMachine_MK2",
                        "AthenaCharacter:CID_C5S4_Gwenpool_Backport",
                        "AthenaSkyDiveContrail:Contrail_C5S4_Latverian_Energy",
                    ],
                    _ => vec![
                        "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold",
                        "AthenaCharacter:CID_563_Athena_Commando_M_8Ball",
                    ],
                };
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                for tid in &pack_items {
                    athena.items.insert(
                        (*tid).to_string(),
                        McpItem {
                            template_id: (*tid).to_string(),
                            attributes: json!({ "item_seen": true, "pack_id": pack_id }),
                            quantity: 1,
                        },
                    );
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                summary = format!("Applied pack {pack_id} ({} items)", pack_items.len());
            }
            AdminLockerCommand::Bulk { template_ids, .. } => {
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                for tid in template_ids {
                    athena.items.insert(
                        tid.clone(),
                        McpItem {
                            template_id: tid.clone(),
                            attributes: json!({ "item_seen": true, "bulk_grant": true }),
                            quantity: 1,
                        },
                    );
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                summary = format!("Bulk granted {} items", template_ids.len());
            }
            AdminLockerCommand::ProgressiveLevel {
                template_id, level, ..
            } => {
                let clamped = (*level).min(350);
                if template_id.contains("BananaAgent") || template_id.contains("Peely") {
                    vault.solid_gold_peely_level = clamped;
                } else if template_id.contains("8Ball") {
                    vault.scratched_8ball_percent = clamped.min(100) as u8;
                }
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                let stage = if clamped >= 300 {
                    "SolidGold_Level350"
                } else if clamped >= 100 {
                    "100_Scratched"
                } else {
                    "Stage1"
                };
                let variants = vec![VariantSelection {
                    channel: "Progressive".to_string(),
                    active: stage.to_string(),
                    owned: vec!["Stage1".to_string(), stage.to_string()],
                }];
                athena.items.insert(
                    template_id.clone(),
                    McpItem {
                        template_id: template_id.clone(),
                        attributes: json!({
                            "item_seen": true,
                            "progressive_level": clamped,
                            "variants": variants
                        }),
                        quantity: 1,
                    },
                );
                if let Some(attrs) = athena
                    .stats
                    .get_mut("attributes")
                    .and_then(|v| v.as_object_mut())
                {
                    attrs.insert(
                        "solid_gold_peely_level".to_string(),
                        json!(vault.solid_gold_peely_level),
                    );
                    attrs.insert(
                        "scratched_8ball_percent".to_string(),
                        json!(vault.scratched_8ball_percent),
                    );
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                summary = format!("Updated progressive level for {template_id} to {clamped}");
            }
            AdminLockerCommand::SetVbucks { amount, .. } => {
                vault.vbucks = (*amount).max(0);
                if let Some(cc) = vault.profiles.get_mut("common_core") {
                    if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                        mtx.quantity = vault.vbucks;
                    }
                    cc.rvn += 1;
                    cc.command_revision += 1;
                }
                summary = format!("Set V-Bucks to {}", vault.vbucks);
            }
            AdminLockerCommand::ResetRefundTickets { tickets, .. } => {
                vault.return_tickets = tickets.unwrap_or(3);
                if let Some(cc) = vault.profiles.get_mut("common_core") {
                    if let Some(attrs) = cc
                        .stats
                        .get_mut("attributes")
                        .and_then(|v| v.as_object_mut())
                    {
                        attrs.insert("refund_credits".to_string(), json!(vault.return_tickets));
                    }
                    cc.rvn += 1;
                    cc.command_revision += 1;
                }
                summary = format!("Reset Return Tickets to {}", vault.return_tickets);
            }
        }
        Ok(())
    });

    match result {
        Ok(vault) => {
            let _ = state
                .xmpp_tx
                .send(xmpp::build_profile_refresh_stanza(&account_id, &summary));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "summary": summary,
                    "vbucks": vault.vbucks,
                    "returnTickets": vault.return_tickets,
                    "solidGoldPeelyLevel": vault.solid_gold_peely_level,
                    "scratched8BallPercent": vault.scratched_8ball_percent,
                    "progressionMode": vault.progression_mode
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

async fn admin_locker_named_action(
    Path(action): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(mut payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("action".to_string(), json!(action));
    }
    match serde_json::from_value::<AdminLockerCommand>(payload) {
        Ok(cmd) => admin_locker_command(State(state), Json(cmd))
            .await
            .into_response(),
        Err(e) => api_error(
            StatusCode::BAD_REQUEST,
            format!("Invalid admin action payload: {e}"),
        )
        .into_response(),
    }
}

async fn admin_toggle_progression(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminModeToggleRequest>,
) -> impl IntoResponse {
    let account_id = req
        .account_id
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    match state
        .store
        .switch_progression_mode(&account_id, req.progression_mode)
    {
        Ok(vault) => {
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                "ProgressionMode_Toggle",
            ));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "accountId": vault.account_id,
                    "progressionMode": vault.progression_mode,
                    "athenaItemCount": vault.profiles.get("athena").map(|p| p.items.len()).unwrap_or(0)
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminVaultQuery {
    #[serde(default, alias = "account_id")]
    account_id: Option<String>,
}

async fn admin_vault_snapshot(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AdminVaultQuery>,
) -> impl IntoResponse {
    let account_id = match portal_equip_account_id(query.account_id.as_deref()) {
        Ok(id) => id,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let existing = if account_id == "ProjectR_OfflineUser" {
        state
            .store
            .get_or_create_account(&account_id, "ProjectRUser")
            .map(Some)
    } else {
        state.store.get_account(&account_id)
    };
    match existing {
        Ok(Some(vault)) => (
            StatusCode::OK,
            Json(serde_json::to_value(vault).unwrap_or_default()),
        )
            .into_response(),
        Ok(None) => {
            api_error(StatusCode::NOT_FOUND, "Account vault was not found.").into_response()
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn shield_post_telemetry(
    State(state): State<Arc<AppState>>,
    Json(mut event): Json<ShieldTelemetryEvent>,
) -> impl IntoResponse {
    if event.event_id.is_empty() {
        event.event_id = Uuid::new_v4().to_string();
    }
    if let Err(e) = state.store.record_shield_event(&event) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "eventId": event.event_id })),
    )
}

async fn shield_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let events = state.store.list_shield_events().unwrap_or_default();
    let report = ShieldIntegrityReport {
        shield_version: "ProjectR-Shield v31.40".to_string(),
        offline_isolated: state.config.shield.enforce_loopback_only,
        bound_endpoints: vec![
            format!("http://{}", state.config.http_addr()),
            format!("ws://{}", state.config.xmpp_addr()),
            format!("http://{}", state.config.admin_addr()),
            format!(
                "udp://{} (tick={})",
                state.config.gameserver_addr(),
                state.config.network.net_tick_rate
            ),
        ],
        total_events: events.len(),
        last_event: events.into_iter().next().or_else(|| {
            Some(ShieldTelemetryEvent {
                event_id: "boot_nominal".to_string(),
                timestamp: Utc::now(),
                process_name: "ProjectR-Backend.exe".to_string(),
                loopback_verified: true,
                hook_integrity_ok: true,
                gameserver_tick_rate: state.config.network.net_tick_rate,
                status: ShieldStatus::Nominal,
                message: "Strict 127.0.0.1 loopback isolation verified.".to_string(),
            })
        }),
    };
    Json(report)
}

async fn list_supported_seasons(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let active = state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone());
    Json(json!({
        "activeVersion": active,
        "activeSeasonNum": season_num_from_version(&active),
        "minSupportedVersion": "OT1",
        "maxSupportedVersion": "44.10",
        "presets": supported_season_presets()
    }))
}

async fn list_supported_platforms(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let current = state
        .target_device
        .read()
        .map(|g| *g)
        .unwrap_or(state.config.platform.target_device);
    let host_ip = effective_advertised_host(&state);
    let platforms: Vec<_> = TargetDevicePlatform::all()
        .iter()
        .map(|p| {
            json!({
                "id": p.id(),
                "label": p.label(),
                "requires_lan_bridge": p.requires_lan_bridge(),
                "delivery": p.delivery_method(),
            })
        })
        .collect();
    Json(json!({
        "activePlatform": current,
        "activePlatformId": current.id(),
        "lanHostIp": host_ip,
        "lanBridgeEnabled": state.config.platform.lan_bridge_enabled || current.requires_lan_bridge(),
        "engineIniPreview": generate_device_engine_ini(
            &host_ip,
            state.config.network.http_eos_port,
            state.config.network.xmpp_ws_port
        ),
        "platforms": platforms
    }))
}

async fn admin_set_season(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminSeasonRequest>,
) -> impl IntoResponse {
    if !project_r_shared::accept_build_version(&req.build_version) {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!(
                "Build version '{}' is not valid. Use OT1 - v44.10, or a build like 45.00 (auto packs enabled).",
                req.build_version
            ),
        );
    }
    // New seasons work on first use: make or load the pack for this build.
    let pack = project_r_shared::version_packs::ensure_version_pack(&req.build_version).ok();
    // Keep the single-active-chapter timeline in sync when the requested build
    // is a chapter finale (including optional OG/Remix and open-ended CH7+).
    if let Some(finale) = project_r_shared::season_timeline::finale_for_build(&req.build_version) {
        let optional = finale
            .optional_build_version
            .as_deref()
            .map(|opt| {
                project_r_shared::era::parse_build_version(&req.build_version)
                    .zip(project_r_shared::era::parse_build_version(opt))
                    .map(|(a, b)| a.major == b.major && a.minor == b.minor)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        let _ =
            season_timeline::set_optional_toggle(state.store.db(), optional, Some(&finale.code));
        if finale.code == "CH7+" {
            let active_build = project_r_shared::era::parse_build_version(&req.build_version)
                .map(|p| p.version_string())
                .unwrap_or_else(|| req.build_version.clone());
            if active_build != "43.11" {
                let _ = season_timeline::set_open_ended_build(state.store.db(), &active_build);
            }
        }
        let _ = gs_manager::stop_active_if_mismatch(state.store.db());
    }
    if let Ok(mut guard) = state.active_build_version.write() {
        *guard = req.build_version.clone();
    }
    let season_num = season_num_from_version(&req.build_version);
    let account_id = req
        .account_id
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    let _ = state.store.mutate_account(&account_id, |vault| {
        if let Some(athena) = vault.profiles.get_mut("athena") {
            athena.version = req.build_version.clone();
            if let Some(attrs) = athena
                .stats
                .get_mut("attributes")
                .and_then(|v| v.as_object_mut())
            {
                attrs.insert("season_num".to_string(), json!(season_num));
            }
            athena.rvn += 1;
        }
        Ok(())
    });
    let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
        &account_id,
        &format!("SeasonSwitch_{}", req.build_version),
    ));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "activeVersion": req.build_version,
            "seasonNum": season_num,
            "versionPack": pack
        })),
    )
}

async fn get_launcher_remote(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.remote_launcher.read() {
        Ok(guard) => (
            StatusCode::OK,
            Json(serde_json::to_value(&*guard).unwrap_or_default()),
        ),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Launcher state lock poisoned",
        ),
    }
}

async fn post_launcher_remote(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LauncherRemoteRequest>,
) -> impl IntoResponse {
    if let Some(ref ver) = req.build_version {
        if !project_r_shared::accept_build_version(ver) {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Build version '{ver}' is not valid. Use OT1 - v44.10, or a build like 45.00 (auto packs enabled)."),
            );
        }
        let _ = project_r_shared::version_packs::ensure_version_pack(ver);
        if let Ok(mut ver_guard) = state.active_build_version.write() {
            *ver_guard = ver.clone();
        }
    }

    let snapshot = {
        let Ok(mut guard) = state.remote_launcher.write() else {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Launcher state lock poisoned",
            );
        };
        if let Some(action) = req.action {
            let trimmed = action.trim().to_ascii_lowercase();
            guard.pending_action = match trimmed.as_str() {
                "clear" | "ack" | "" => None,
                "launch" | "stop" | "prepare" => Some(trimmed),
                other => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        format!("Unsupported launcher action: {other}"),
                    );
                }
            };
        }
        if let Some(ver) = req.build_version {
            guard.build_version = ver;
        }
        if let Some(pl) = req.playlist_id {
            guard.playlist_id = pl;
        }
        if let Some(bots) = req.bot_count {
            guard.bot_count = bots.min(99);
        }
        if let Some(gs) = req.inject_gameserver {
            guard.inject_gameserver = gs;
        }
        if let Some(active) = req.session_active {
            guard.session_active = active;
        }
        if let Some(who) = req.requested_by {
            guard.last_requested_by = Some(who);
        }
        guard.updated_at = Utc::now();
        guard.clone()
    };

    if let Some(device) = req.target_device {
        if let Ok(mut dev_guard) = state.target_device.write() {
            *dev_guard = device;
        }
        // An already-running backend must follow a target change (for example
        // switching to Virtual Machine must switch the headless profile to vm).
        state.orchestrator.set_profile_override(
            if device == TargetDevicePlatform::VirtualMachine {
                Some("vm")
            } else {
                None
            },
        );
    }
    if let Some(ref ip) = req.lan_host_ip {
        if is_private_lan_ipv4(ip) {
            if let Ok(mut ip_guard) = state.lan_host_ip.write() {
                *ip_guard = ip.trim().to_string();
            }
        }
    }

    let current_device = state
        .target_device
        .read()
        .map(|g| *g)
        .unwrap_or(state.config.platform.target_device);
    let mut out = serde_json::to_value(snapshot).unwrap_or_default();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("target_device".to_string(), json!(current_device));
        obj.insert(
            "lan_host_ip".to_string(),
            json!(effective_advertised_host(&state)),
        );
    }
    (StatusCode::OK, Json(out))
}

async fn oauth_verify(State(state): State<Arc<AppState>>, headers: HeaderMap) -> impl IntoResponse {
    let Some(bearer) = bearer_token(&headers).map(str::to_string) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"Unauthorized"})),
        );
    };
    let expiry = if let Some(claims) = security::verify_session_jwt(&state, &bearer) {
        Some(claims.exp)
    } else {
        access_token_expiry(&state, &bearer)
    };
    let Some(expires_at) = expiry else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"Unauthorized"})),
        );
    };
    let token = bearer.as_str();
    let Some(expires_at_string) =
        chrono::DateTime::<Utc>::from_timestamp(expires_at, 0).map(|value| value.to_rfc3339())
    else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Token service unavailable",
        );
    };
    let account_id =
        token_owner(&state, token).unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    let display_name = token_display_name(&state, &account_id);
    (
        StatusCode::OK,
        Json(json!({
        "token": token,
        "session_id": "projectr_session_v1",
        "token_type": "bearer",
        "client_id": "projectr_client",
        "internal_client": true,
        "client_service": "fortnite",
        "account_id": account_id,
        "expires_in": expires_at.saturating_sub(Utc::now().timestamp()),
        "expires_at": expires_at_string,
        "auth_method": "password",
        "display_name": display_name,
        "displayName": display_name,
        "app": "fortnite",
        "in_app_id": account_id
        })),
    )
}

async fn oauth_kill_sessions() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

async fn account_query(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(account_id) = bearer_token(&headers).and_then(|token| token_owner(&state, token)) {
        if let Ok(vault) = state.store.get_or_create_account(&account_id, &account_id) {
            return Json(json!([{
                "id": vault.account_id,
                "displayName": vault.display_name,
                "externalAuths": {}
            }]));
        }
    }
    let vault = state
        .store
        .get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")
        .ok();
    let display = vault
        .map(|v| v.display_name)
        .unwrap_or_else(|| "ProjectRUser".to_string());
    Json(json!([{
        "id": "ProjectR_OfflineUser",
        "displayName": display,
        "externalAuths": {}
    }]))
}

async fn try_play_on_platform() -> impl IntoResponse {
    (StatusCode::OK, "true")
}

async fn cloudstorage_user() -> impl IntoResponse {
    Json(json!([]))
}

async fn cloudstorage_system_config() -> impl IntoResponse {
    Json(json!({
        "lastUpdated": Utc::now(),
        "disableV2": true,
        "isAuthenticated": true,
        "enumerateFilesPath": "/api/cloudstorage/system",
        "transports": {
            "McpProxyTransport": {
                "name": "McpProxyTransport",
                "type": "ProxyStreamingFile",
                "appName": "fortnite",
                "isEnabled": false,
                "isRequired": false,
                "isPrimary": true,
                "timeoutSeconds": 30,
                "priority": 10
            }
        }
    }))
}

async fn calendar_timeline(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let client_ver = extract_client_version(&headers, &state);
    let season_num = season_num_from_version(&client_ver);
    let lobby_event = format!("LobbySeason{season_num}");
    Json(json!({
        "channels": {
            "client-matchmaking": {
                "states": [],
                "cacheExpire": "2099-12-31T23:59:59.999Z"
            },
            "client-events": {
                "states": [{
                    "validFrom": "2018-01-01T00:00:00.000Z",
                    "activeEvents": [
                        {
                            "eventType": format!("EventFlag.Season{season_num}"),
                            "activeUntil": "2099-12-31T23:59:59.999Z",
                            "activeSince": "2018-01-01T00:00:00.000Z"
                        },
                        {
                            "eventType": format!("EventFlag.{lobby_event}"),
                            "activeUntil": "2099-12-31T23:59:59.999Z",
                            "activeSince": "2018-01-01T00:00:00.000Z"
                        }
                    ],
                    "state": {
                        "activeStorefronts": [],
                        "eventNamedWeights": {},
                        "seasonNumber": season_num,
                        "seasonTemplateId": format!("AthenaSeason:athenaseason{season_num}"),
                        "matchXpBonusPoints": 0,
                        "seasonBegin": "2018-01-01T00:00:00Z",
                        "seasonEnd": "2099-12-31T23:59:59Z",
                        "seasonDisplayedEnd": "2099-12-31T23:59:59Z",
                        "weeklyStoreEnd": "2099-12-31T23:59:59Z",
                        "dailyStoreEnd": "2099-12-31T23:59:59Z"
                    }
                }],
                "cacheExpire": "2099-12-31T23:59:59.999Z"
            }
        },
        "eventsTimeOffsetHrs": 0,
        "cacheIntervalMins": 15,
        "currentTime": Utc::now()
    }))
}

async fn friends_list_empty() -> impl IntoResponse {
    Json(json!([]))
}

async fn system_hardware() -> impl IntoResponse {
    static CACHE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let report = CACHE.get_or_init(|| {
        serde_json::to_value(project_r_shared::hardware::detect_hardware_report())
            .unwrap_or_else(|_| json!({"error": "hardware probe serialization failed"}))
    });
    (StatusCode::OK, Json(report.clone()))
}

async fn admin_reload_eras_config(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin token required");
    }
    match project_r_shared::eras::reload_eras_config(None) {
        Ok(count) => (StatusCode::OK, Json(json!({"ok": true, "eras": count}))),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err),
    }
}

/// Load key=value pairs from an optional local `.env` file without overriding
/// variables that the host already set. The Node portal uses dotenv; this keeps
/// the Rust backend on the same local configuration path.
fn load_local_dotenv() {
    let Ok(raw) = std::fs::read_to_string(".env") else {
        return;
    };
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || std::env::var_os(key).is_some() {
            continue;
        }
        let mut value = value.trim().to_string();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        std::env::set_var(key, value);
    }
}

/// Chrome Private Network Access preflight: an HTTPS admin site may call the
/// loopback HTTP API only when the preflight response opts in explicitly.
async fn allow_private_network(
    request: axum::extract::Request,
    next: axum_middleware::Next,
) -> axum::response::Response {
    let requested = request
        .headers()
        .get("access-control-request-private-network")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let mut response = next.run(request).await;
    if requested {
        response.headers_mut().insert(
            HeaderName::from_static("access-control-allow-private-network"),
            HeaderValue::from_static("true"),
        );
    }
    response
}

fn ratelimit_security_state(state: &AppState) -> middleware::ratelimit::SecurityState {
    let gs_secret = std::env::var("PROJECTR_GS_HMAC_SECRET")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var("PROJECTR_REWARD_HMAC_SECRET")
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| state.shield.admin_token.clone());
    middleware::ratelimit::SecurityState::new(gs_secret, state.shield.admin_token.clone())
}

fn public_rate_limited_routes(state: &Arc<AppState>) -> Router<RouterState> {
    let security = ratelimit_security_state(state);
    Router::new()
        .route("/account/api/oauth/token", post(oauth_token))
        .route("/account/api/oauth/verify", get(oauth_verify))
        .route(
            "/account/api/oauth/sessions/kill",
            delete(oauth_kill_sessions),
        )
        .route(
            "/account/api/oauth/sessions/kill/:token",
            delete(oauth_kill_sessions),
        )
        .route(
            "/fortnite/api/game/v2/profile/:accountId/client/:operation",
            post(mcp_client_command),
        )
        .route(
            "/fortnite/api/game/v2/profile/:accountId/client/ClaimSubscriptionRewards",
            post(mcp::crew::claim_subscription_rewards),
        )
        .route(
            "/vbucks/subscriptions/:accountId",
            get(mcp::crew::get_crew_subscription_status),
        )
        .route(
            "/fortnite/api/matchmaking/session/findPlayer/:account_id",
            get(matches::matchmaking_find_player),
        )
        .route(
            "/fortnite/api/game/v2/matchmakingservice/ticket/player/:account_id",
            get(matches::matchmaking_ticket),
        )
        .route(
            "/fortnite/api/matchmaking/session/:session_id",
            get(matches::matchmaking_session_info),
        )
        .route(
            "/fortnite/api/matchmaking/session/:session_id/join",
            post(matches::matchmaking_session_join),
        )
        .route_layer(axum_middleware::from_fn_with_state(
            security,
            middleware::ratelimit::ip_rate_limit_middleware,
        ))
}

fn build_http_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/eos", any(eos_caldera_stub))
        .route("/eos/*path", any(eos_caldera_stub))
        .route("/epic", any(eos_caldera_stub))
        .route("/epic/*path", any(eos_caldera_stub))
        .route("/caldera", any(eos_caldera_stub))
        .route("/caldera/*path", any(eos_caldera_stub))
        .route("/fortnite/api/game/v2/eos/*path", any(eos_caldera_stub))
        .route("/fortnite/api/game/v2/infinite/*path", any(infinite_stub))
        .route("/fortnite/api/infinite/*path", any(infinite_stub))
        .route(
            "/fortnite/api/game/v2/matchmaking/*path",
            any(infinite_stub),
        )
        .route("/api/system/hardware", get(system_hardware))
        .route("/fortnite/api/versioncheck", get(version_check))
        .route(
            "/fortnite/api/v2/versioncheck/:platform",
            get(version_check),
        )
        .route(
            "/lightswitch/api/service/bulk/status",
            get(lightswitch_status),
        )
        .route(
            "/lightswitch/api/service/Fortnite/status",
            get(lightswitch_status),
        )
        .route(
            "/lightswitch/api/service/:service_id/status",
            get(lightswitch_status),
        )
        .route(
            "/waitingroom/api/waitingroom",
            get(stateful::waitingroom_get),
        )
        .route(
            "/datarouter/api/v1/public/data",
            post(stateful::datarouter_post),
        )
        .route(
            "/datarouter/api/v1/public/data/clients",
            post(stateful::datarouter_post),
        )
        .route("/account/api/public/account", get(account_query))
        .route(
            "/account/api/public/account/displayName/:display_name",
            get(discord_auth::account_by_display_name),
        )
        .route("/api/auth/discord/login", get(discord_auth::discord_login))
        .route(
            "/api/auth/discord/callback",
            get(discord_auth::discord_callback),
        )
        .route("/api/auth/discord/me", get(discord_auth::discord_me))
        .route("/account/api/public/account/:account_id", get(account_info))
        .route(
            "/account/api/public/account/:account_id/externalAuths",
            get(friends_list_empty),
        )
        .route(
            "/eulatracking/api/public/agreements/fn/account/:account_id",
            get(stateful::eula_account_get)
                .post(stateful::eula_account_accept)
                .put(stateful::eula_account_accept),
        )
        .route(
            "/eulatracking/api/public/agreements/fn/account/:account_id/accept",
            post(stateful::eula_account_accept),
        )
        .route(
            "/eulatracking/api/shared/agreements/fn",
            get(stateful::eula_shared),
        )
        .route(
            "/api/projectr/eula/:account_id",
            get(stateful::eula_account_get).post(stateful::eula_account_accept),
        )
        .route(
            "/fortnite/api/game/v2/enabled_features",
            get(registry::enabled_features),
        )
        .route(
            "/fortnite/api/game/v2/tryPlayOnPlatform/account/:account_id",
            post(try_play_on_platform),
        )
        .route(
            "/fortnite/api/game/v2/grant_access/:account_id",
            post(stateful::grant_access),
        )
        .route("/fortnite/api/calendar/v1/timeline", get(calendar_timeline))
        .route("/content/api/pages/fortnite-game", get(content_pages))
        .route(
            "/fortnite/api/cloudstorage/system",
            get(cloudstorage_system),
        )
        .route(
            "/fortnite/api/cloudstorage/system/config",
            get(cloudstorage_system_config),
        )
        .route(
            "/fortnite/api/cloudstorage/system/:file_name",
            get(cloudstorage_system_file),
        )
        .route(
            "/fortnite/api/cloudstorage/user/:account_id",
            get(cloudstorage_user),
        )
        .route(
            "/fortnite/api/storefront/v2/catalog",
            get(storefront_catalog),
        )
        // Discovery v1/v2/v3-style surfaces, Creative Mode, islands
        .route(
            "/fortnite/api/game/v2/discovery/surface/:account_id",
            get(creative::discovery_surface).post(creative::discovery_surface),
        )
        .route(
            "/fortnite/api/discovery/surface/:account_id",
            get(creative::discovery_surface),
        )
        .route(
            "/api/v1/discovery/surface/:account_id",
            post(creative::discovery_surface),
        )
        .route(
            "/fortnite/api/game/v2/creative/discovery/surface/:account_id",
            get(creative::creative_surface).post(creative::creative_surface),
        )
        .route(
            "/fortnite/api/game/v2/creative/favorites/:account_id",
            get(creative::creative_favorites).post(creative::creative_favorites),
        )
        .route(
            "/fortnite/api/game/v2/creative/favorites/:account_id/:island_code",
            delete(creative::creative_favorite_remove),
        )
        .route(
            "/fortnite/api/game/v2/creative/history/:account_id",
            get(creative::creative_history).post(creative::creative_history),
        )
        .route(
            "/fortnite/api/game/v2/creative/island/:island_code/save",
            post(creative::creative_island_save),
        )
        .route(
            "/fortnite/api/game/v2/creative/island/:island_code/load",
            get(creative::creative_island_load),
        )
        .route(
            "/api/projectr/creative/islands",
            get(creative::list_creative_islands),
        )
        // Cross-build playlist registry
        .route(
            "/api/projectr/registry/discovered",
            post(registry::post_discovered_registry),
        )
        .route(
            "/api/projectr/registry/summary",
            get(registry::get_registry_summary),
        )
        .route("/api/projectr/playlists", get(registry::get_playlists))
        .route(
            "/api/projectr/playlists/:playlist_id/rules",
            get(registry::get_playlist_rules),
        )
        // Friends, presence, Party V1/V2
        .route(
            "/friends/api/public/friends/:account_id",
            get(social::friends_list),
        )
        .route(
            "/friends/api/public/blocklist/:account_id",
            get(social::friends_blocklist),
        )
        .route(
            "/friends/api/public/list/fortnite/:account_id/recentPlayers",
            get(social::friends_recent),
        )
        .route(
            "/friends/api/v1/:account_id/summary",
            get(social::friends_summary),
        )
        .route(
            "/friends/api/v1/:account_id/friends/:friend_id",
            post(social::friends_add).delete(social::friends_remove),
        )
        .route(
            "/friends/api/v1/:account_id/blocklist/:target_id",
            post(social::friends_block).delete(social::friends_unblock),
        )
        .route(
            "/api/projectr/social/presence/:account_id",
            post(social::set_presence),
        )
        .route("/api/projectr/social/summary", get(social::social_summary))
        .route("/party/api/v1/Fortnite/parties", post(social::party_create))
        .route(
            "/party/api/v1/Fortnite/parties/:party_id",
            get(social::party_get).patch(social::party_patch),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/members/:account_id/join",
            post(social::party_join),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/members/:account_id",
            delete(social::party_leave),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/members/:account_id/kick",
            post(social::party_kick),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/members/:account_id/promote",
            post(social::party_promote),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/invites/:account_id",
            post(social::party_invite).delete(social::party_invite_delete),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/invites/:account_id/confirm",
            post(social::party_invite_confirm),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/ready",
            post(social::party_ready),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/emote",
            post(social::party_emote),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/squad",
            post(social::party_squad),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/playlist",
            post(social::party_playlist),
        )
        .route(
            "/party/api/v1/Fortnite/parties/:party_id/chat",
            post(social::party_chat),
        )
        .route(
            "/party/api/v1/Fortnite/user/:account_id",
            get(social::party_user_state),
        )
        // Custom match hosting
        .route(
            "/api/projectr/matches",
            post(matches::create_match).get(matches::list_matches),
        )
        .route("/api/projectr/matches/:key", get(matches::get_match))
        .route(
            "/api/projectr/matches/:key/host-command",
            post(matches::post_host_command),
        )
        .route(
            "/api/projectr/matches/:key/commands",
            get(matches::get_host_commands),
        )
        .route("/api/projectr/matches/:key/join", post(matches::join_match))
        .route(
            "/api/projectr/matches/:key/leave",
            post(matches::leave_match),
        )
        // Four-pass progression and Save the World campaign
        .route("/api/projectr/passes/:account_id", get(passes::get_passes))
        .route(
            "/api/projectr/passes/:account_id/xp",
            post(passes::post_pass_xp),
        )
        .route(
            "/api/projectr/passes/:account_id/claim",
            post(passes::post_pass_claim),
        )
        .route(
            "/api/projectr/passes/:account_id/gold-bars",
            post(passes::post_gold_bars),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id",
            get(campaign::get_campaign).put(campaign::put_campaign),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/roster",
            post(campaign::post_roster),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/mission",
            post(campaign::post_mission_complete),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/craft",
            post(campaign::post_craft),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/ventures/claim",
            post(campaign::post_venture_claim),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/expedition",
            post(campaign::post_expedition),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/loadout",
            post(campaign::post_hero_loadout),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/survivor",
            post(campaign::post_survivor),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/craft-world-item",
            post(campaign::post_craft_world_item),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id/daily-quest/claim",
            post(campaign::post_claim_daily_quest),
        )
        .route(
            "/api/projectr/stw/progression/:account_id",
            get(campaign::get_progression),
        )
        .route(
            "/api/projectr/stw/starter-pack/:account_id",
            post(campaign::post_claim_starter_pack),
        )
        .route(
            "/api/projectr/stw/founder/:account_id",
            post(campaign::post_claim_founder),
        )
        .route("/api/projectr/equip", post(portal_equip))
        .route(
            "/api/locker/v4/:deployment_id/account/:account_id/items",
            get(locker_v4_get),
        )
        .route(
            "/api/locker/v4/:deployment_id/account/:account_id/loadouts/:loadout_id",
            put(locker_v4_put),
        )
        .route("/api/projectr/match/reward", post(match_reward))
        .route("/api/projectr/stw/missions", get(stw_missions))
        .route("/api/projectr/seasons", get(list_supported_seasons))
        .route("/api/projectr/platforms", get(list_supported_platforms))
        // LAN companion (phone / Chromebook web app)
        .route("/companion", get(companion::companion_page))
        .route(
            "/companion/manifest.webmanifest",
            get(companion::companion_manifest),
        )
        .route("/companion/sw.js", get(companion::companion_sw))
        .route("/companion/icon.svg", get(companion::companion_icon))
        .route("/companion/api/state", get(companion::companion_state))
        .route("/companion/api/pair/claim", post(companion::pair_claim))
        .merge(public_rate_limited_routes(&state))
        .merge(extra_routes())
        .merge(admin_protected_routes(state.clone()))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .layer(axum_middleware::from_fn(allow_private_network))
        .layer(axum_middleware::from_fn_with_state(
            state.clone(),
            storage_mode_token_guard,
        ))
        .with_state(RouterState(state))
}

/// Shield, bridge, orchestrator, admin dashboard, events, shop and replay routes.
fn extra_routes() -> Router<RouterState> {
    Router::new()
        .route("/admin", get(admin::admin_page))
        // Admin API key -> short-lived admin JWT.
        .route("/api/admin/session", post(security::admin_session_login))
        .route(
            "/api/projectr/admin/session",
            post(security::admin_session_login),
        )
        .route("/api/projectr/shield/session", post(shield::post_session))
        .route(
            "/api/projectr/shield/heartbeat",
            post(shield::post_heartbeat),
        )
        .route("/api/projectr/shield/crash", post(shield::post_crash))
        // Creative 1v1 creator + mnemonic links.
        .route(
            "/api/projectr/creative/1v1/create",
            post(creative::create_1v1_island),
        )
        .route(
            "/api/projectr/creative/1v1/:code",
            get(creative::get_1v1_island),
        )
        .route(
            "/links/api/fn/mnemonic/:mnemonic/related",
            get(creative::mnemonic_related),
        )
        .route(
            "/api/projectr/creative/mnemonic/:mnemonic/related",
            get(creative::mnemonic_related),
        )
        // Winterfest Cabin + tournaments.
        .route(
            "/api/projectr/winterfest/cabin/:account_id",
            get(winterfest::get_cabin),
        )
        .route(
            "/api/projectr/winterfest/claim",
            post(winterfest::claim_present),
        )
        .route(
            "/api/projectr/tournaments",
            get(winterfest::list_tournaments),
        )
        .route(
            "/api/projectr/tournaments/:id",
            get(winterfest::get_tournament),
        )
        .route(
            "/api/projectr/tournaments/:id/register",
            post(winterfest::register_tournament),
        )
        // Read-only FortForge catalog proxy (partner data is admin-only).
        .route("/api/projectr/fortforge/meta", get(fortforge::meta))
        .route(
            "/api/projectr/fortforge/builds",
            get(fortforge::list_builds),
        )
        .route(
            "/api/projectr/fortforge/builds/:id",
            get(fortforge::get_build),
        )
        .route(
            "/api/projectr/fortforge/builds/:id/download",
            get(fortforge::get_download),
        )
        .route(
            "/api/projectr/bridge/plan/:platform",
            get(shield::bridge_plan),
        )
        .route("/api/projectr/bridge/plans", get(shield::bridge_plans))
        .route(
            "/api/projectr/bridge/rootca.crt",
            get(shield::bridge_root_ca),
        )
        .route("/api/projectr/bridge/hosts", get(shield::bridge_hosts))
        .route("/api/projectr/bridge/status", get(shield::bridge_status))
        .route(
            "/api/projectr/orchestrator/status",
            get(orchestrator::orchestrator_status),
        )
        .route(
            "/api/projectr/orchestrator/servers",
            get(orchestrator::list_servers),
        )
        .route("/api/projectr/timeline/status", get(get_timeline_status))
        .route("/api/projectr/timeline", get(get_timeline_status))
        .route(
            "/api/projectr/shop/engine/status",
            get(get_procedural_shop_status),
        )
        .route(
            "/api/projectr/shop/rotation/status",
            get(shop::get_rotation_status),
        )
        .route("/api/projectr/quests/:account_id", get(shop::get_quests))
        .route(
            "/api/projectr/quests/:account_id/progress",
            post(shop::post_quest_progress),
        )
        .route("/api/projectr/events", get(events::get_events))
        .route(
            "/api/projectr/replays",
            post(replays::post_replay).get(replays::list_replays),
        )
        .route(
            "/api/projectr/replays/:id",
            get(replays::get_replay).delete(replays::delete_replay),
        )
        .merge(replay_library::router())
        .route(
            "/api/projectr/matches/commit",
            post(matches::http_commit_match),
        )
        .route(
            "/api/projectr/match/commit",
            post(matches::http_commit_match),
        )
        .route(
            "/api/projectr/commit_match",
            post(matches::http_commit_match),
        )
        .merge(fncs::router())
        .merge(arena::router())
        .merge(season_timeline::router())
        .merge(routes::sprites::router())
        .merge(routes::router())
        .merge(permanent_shop::router())
        .merge(gs_manager::router())
        .merge(arena_rewards::router())
        .merge(tournaments::router())
        .merge(backport_scanner::router())
        .route("/api/projectr/accounts", get(accounts::list_accounts))
        .route(
            "/api/projectr/accounts/register",
            post(accounts::post_register),
        )
        .route("/api/projectr/accounts/login", post(accounts::post_login))
        .route(
            "/api/projectr/accounts/display-name",
            post(accounts::post_update_display_name),
        )
        .route(
            "/api/projectr/updates/manifest",
            get(accounts::get_update_manifest),
        )
        .route(
            "/api/projectr/auto-update/scan",
            post(auto_update::post_scan),
        )
        .route(
            "/api/projectr/auto-update/manifest",
            get(auto_update::get_manifest),
        )
        // Console command bridge: local tools queue, the hook polls and runs.
        .route(
            "/api/projectr/console/command",
            post(console_bridge::post_command),
        )
        .route("/api/projectr/console/next", get(console_bridge::get_next))
        .route(
            "/api/projectr/console/result",
            post(console_bridge::post_result),
        )
        .route(
            "/api/projectr/console/history",
            get(console_bridge::get_history),
        )
        .route(
            "/api/projectr/catalog/cosmetics",
            get(auto_update::get_cosmetics_catalog),
        )
        .route(
            "/api/projectr/cosmetics",
            get(auto_update::get_cosmetics_catalog),
        )
        .route("/downloads/:file", get(accounts::get_download))
        // v2: version packs, stateful services, companion pairing, diagnostics
        .route("/api/projectr/versions", get(stateful::list_versions))
        .route(
            "/api/projectr/versions/sync",
            post(stateful::sync_version_packs),
        )
        .route(
            "/api/projectr/versions/:version",
            get(stateful::get_version_pack),
        )
}

fn admin_dashboard_api_routes(state: Arc<AppState>) -> Router<RouterState> {
    let security = ratelimit_security_state(&state);
    Router::new()
        .route("/admin/api/overview", get(admin::admin_overview))
        .route("/admin/api/grant", post(admin::admin_grant))
        .route("/admin/api/diagnostics", get(admin::admin_diagnostics))
        .route(
            "/admin/api/companion/pair/start",
            post(companion::pair_start),
        )
        .route("/admin/api/companion/devices", get(companion::list_devices))
        .route(
            "/admin/api/companion/devices/:id",
            delete(companion::revoke_device),
        )
        .route_layer(axum_middleware::from_fn_with_state(
            security,
            middleware::ratelimit::require_admin_token,
        ))
}

/// Admin, diagnostics, telemetry and partner-data routes. Every route here is
/// wrapped in the admin auth middleware (API key from `.env` or admin JWT).
fn admin_protected_routes(state: Arc<AppState>) -> Router<RouterState> {
    Router::new()
        .route(
            "/api/admin/progression/:account_id",
            get(progression::get_profiles),
        )
        .route(
            "/api/admin/progression/:account_id/offline",
            put(progression::put_offline_override).delete(progression::delete_offline_override),
        )
        .route(
            "/api/admin/fortforge/builds/:id",
            get(fortforge::admin_get_build),
        )
        .route("/api/admin/fortforge/import", post(fortforge::import_build))
        .route("/api/admin/packs", get(admin_packs::list_packs))
        .route("/api/admin/packs/claims", get(admin_packs::list_claims))
        .route("/api/admin/packs/grant", post(admin_packs::grant_pack))
        .route("/api/admin/packs/revoke", post(admin_packs::revoke_pack))
        .route(
            "/api/admin/account/display-name",
            post(discord_auth::admin_set_display_name),
        )
        .route(
            "/api/admin/discord/link",
            post(discord_auth::admin_discord_link),
        )
        .route(
            "/api/admin/discord/lookup",
            get(discord_auth::admin_discord_lookup),
        )
        .route(
            "/api/admin/timeline/override",
            post(post_timeline_override)
                .get(get_timeline_status)
                .delete(delete_timeline_override),
        )
        .route("/api/projectr/admin/season", post(admin_set_season))
        .route("/api/projectr/admin/locker", post(admin_locker_command))
        .route(
            "/api/projectr/admin/locker/:action",
            post(admin_locker_named_action),
        )
        .route("/api/projectr/admin/mode", post(admin_toggle_progression))
        .route(
            "/api/projectr/admin/style",
            post(portal_profile::post_style),
        )
        .route(
            "/api/projectr/admin/stats",
            post(portal_profile::post_stats),
        )
        .route("/api/projectr/admin/vault", get(admin_vault_snapshot))
        .route("/api/projectr/admin/queue", post(stateful::admin_set_queue))
        .route(
            "/api/projectr/admin/reload-config",
            post(admin_reload_eras_config),
        )
        .route("/api/projectr/shop/rotate", post(rotate_shop_now))
        .route("/api/projectr/shop/custom", post(set_custom_shop))
        .route("/api/projectr/shop/auto", post(reset_custom_shop))
        .route(
            "/api/projectr/shop/rotation/tick",
            post(shop::post_rotation_tick),
        )
        .route(
            "/api/projectr/shield/telemetry",
            post(shield_post_telemetry),
        )
        .route("/api/projectr/shield/status", get(shield_status))
        .route("/api/projectr/shield/scores", get(shield::get_scores))
        .route("/api/projectr/shield/ban", post(shield::post_ban))
        .route(
            "/api/projectr/shield/ban/:account_id",
            delete(shield::delete_ban),
        )
        .route("/api/projectr/shield/crashes", get(shield::get_crashes))
        .route(
            "/api/projectr/orchestrator/spawn",
            post(orchestrator::spawn_server),
        )
        .route(
            "/api/projectr/orchestrator/servers/:key",
            delete(orchestrator::delete_server),
        )
        .route(
            "/api/projectr/events/trigger",
            post(events::post_event_trigger),
        )
        .route("/api/projectr/events/clear", post(events::post_event_clear))
        .route(
            "/api/projectr/datarouter/events",
            get(stateful::list_datarouter_events),
        )
        .merge(admin_dashboard_api_routes(state.clone()))
        .layer(axum_middleware::from_fn_with_state(
            state,
            security::require_admin_middleware,
        ))
}

fn build_admin_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/projectr/seasons", get(list_supported_seasons))
        .route("/api/projectr/platforms", get(list_supported_platforms))
        .route(
            "/api/projectr/launcher/remote",
            get(get_launcher_remote).post(post_launcher_remote),
        )
        .route("/api/projectr/match/reward", post(match_reward))
        .route(
            "/api/projectr/registry/discovered",
            post(registry::post_discovered_registry),
        )
        .route(
            "/api/projectr/registry/summary",
            get(registry::get_registry_summary),
        )
        .route("/api/projectr/playlists", get(registry::get_playlists))
        .route(
            "/api/projectr/playlists/:playlist_id/rules",
            get(registry::get_playlist_rules),
        )
        .route(
            "/api/projectr/matches",
            post(matches::create_match).get(matches::list_matches),
        )
        .route("/api/projectr/matches/:key", get(matches::get_match))
        .route(
            "/api/projectr/matches/:key/host-command",
            post(matches::post_host_command),
        )
        .route(
            "/api/projectr/matches/:key/commands",
            get(matches::get_host_commands),
        )
        .route(
            "/api/projectr/stw/campaign/:account_id",
            get(campaign::get_campaign),
        )
        .route("/api/projectr/passes/:account_id", get(passes::get_passes))
        .route("/api/projectr/equip", post(portal_equip))
        .route(
            "/api/projectr/creative/islands",
            get(creative::list_creative_islands),
        )
        .merge(extra_routes())
        .merge(admin_protected_routes(state.clone()))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .layer(axum_middleware::from_fn(allow_private_network))
        .layer(axum_middleware::from_fn_with_state(
            state.clone(),
            storage_mode_token_guard,
        ))
        .with_state(RouterState(state))
}

/// Background pack sync: pulls the version-pack feed at startup and every 6
/// hours, so new season packs appear without a restart. Offline errors are
/// non-fatal and logged at debug level.
fn spawn_pack_sync_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if !project_r_shared::version_packs::pack_sync_enabled() {
            info!("[ProjectR-Backend] Pack auto-sync is off (PROJECTR_PACK_SYNC)");
            return;
        }
        loop {
            let url = project_r_shared::version_packs::default_pack_feed_url();
            let target = project_r_shared::version_packs::default_version_packs_dir()
                .unwrap_or_else(project_r_shared::version_packs::auto_packs_dir);
            let url_for_job = url.clone();
            let target_for_job = target.clone();
            let joined = tokio::task::spawn_blocking(move || {
                project_r_shared::version_packs::sync_packs_from_feed_url(
                    &url_for_job,
                    &target_for_job,
                )
            })
            .await;
            let value = match joined {
                Ok(Ok(report)) => {
                    if !report.added.is_empty() {
                        info!(
                            "[ProjectR-Backend] Pack auto-sync added {}: {}",
                            report.added.len(),
                            report.added.join(", ")
                        );
                    }
                    json!({
                        "at": chrono::Utc::now().to_rfc3339(),
                        "ok": true,
                        "url": url,
                        "report": report,
                    })
                }
                Ok(Err(err)) => {
                    tracing::debug!("[ProjectR-Backend] Pack auto-sync skipped: {err}");
                    json!({
                        "at": chrono::Utc::now().to_rfc3339(),
                        "ok": false,
                        "url": url,
                        "error": err,
                    })
                }
                Err(join_err) => json!({
                    "at": chrono::Utc::now().to_rfc3339(),
                    "ok": false,
                    "url": url,
                    "error": join_err.to_string(),
                }),
            };
            let _ = state.store.state_put("pack_sync_last", &value);
            tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
        }
    })
}

fn cli_arg_value(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            return iter.next().cloned();
        }
        if let Some(rest) = arg.strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

/// `ProjectR-Backend --scan-auto-update [--build-folder <path>] [--build-version <v>]
/// [--data-dir <dir>] [--database-dir <dir>]`
/// Used by the launcher pre-launch sync and by operators adding new build files.
fn run_scan_auto_update_cli(args: &[String]) -> i32 {
    let config = ProjectRConfig::load_or_default(StdPath::new("ProjectR.toml"));
    let build_version = cli_arg_value(args, "--build-version")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| config.project.build_version.clone());
    let database_dir = cli_arg_value(args, "--database-dir")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| config.storage.database_dir.clone());
    let data_dir = cli_arg_value(args, "--data-dir")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let has_data_dir = data_dir.is_some();
    let manifest_override = data_dir
        .as_ref()
        .map(|dir| StdPath::new(dir).join("auto_update_manifest.json"));
    let mut extra_dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(folder) = cli_arg_value(args, "--build-folder") {
        let path = std::path::PathBuf::from(folder.trim());
        if !path.is_dir() {
            eprintln!("Build folder does not exist: {}", path.display());
            return 2;
        }
        extra_dirs.push(path);
    }
    match auto_update::scan_and_persist(
        &build_version,
        &extra_dirs,
        &database_dir,
        manifest_override.as_deref(),
    ) {
        Ok(manifest) => {
            let manifest_path = manifest_override
                .unwrap_or_else(project_r_shared::auto_update::canonical_manifest_path);
            let sqlite_path = if has_data_dir {
                manifest_path
                    .parent()
                    .map(|p| p.join("auto_update_index.sqlite"))
                    .unwrap_or_else(project_r_shared::auto_update::canonical_sqlite_path)
            } else {
                project_r_shared::auto_update::canonical_sqlite_path()
            };
            println!(
                "Auto-update scan complete: build {} | {} assets | {} paks/utocs/ucas scanned | {}",
                manifest.build_version,
                manifest.counts.get("total").copied().unwrap_or(0),
                manifest.files.scanned,
                manifest
                    .counts
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            println!("  Manifest: {}", manifest_path.display());
            println!("  SQLite:   {}", sqlite_path.display());
            0
        }
        Err(err) => {
            eprintln!("Auto-update scan failed: {err}");
            1
        }
    }
}

#[tokio::main]
async fn main() {
    load_local_dotenv();
    // Clean-machine bootstrap: create ProjectR.toml and config/eras.toml when
    // the backend is started in an empty folder. SQLite schema creation runs
    // in VaultStore::open below.
    if let Err(err) = project_r_shared::bootstrap_runtime_files(StdPath::new(".")) {
        eprintln!("[ProjectR-Backend] Startup bootstrap failed: {err}");
        std::process::exit(1);
    }
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if cli_args.iter().any(|a| a == "--scan-auto-update") {
        let code = run_scan_auto_update_cli(&cli_args);
        std::process::exit(code);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut config = ProjectRConfig::load_or_default(StdPath::new("ProjectR.toml"));
    if config.project.is_multiplayer() {
        config.project.mode = "multiplayer".to_string();
        config.project.progression_mode = project_r_shared::ProgressionMode::Progression;
        tracing::info!("[ProjectR-Backend] Multiplayer edition: progression mode enforced (Unlock All disabled).");
    }
    let store = match VaultStore::open(&config) {
        Ok(s) => s,
        Err(e) => {
            error!("[ProjectR-Backend] Failed to initialize VaultStore: {e}");
            std::process::exit(1);
        }
    };

    let registry = match registry::RegistryStore::open_for_config(&config) {
        Ok(r) => r,
        Err(e) => {
            error!("[ProjectR-Backend] Failed to initialize universe registry: {e}");
            std::process::exit(1);
        }
    };
    let social = social::SocialService::new();
    let shield = shield::ShieldRuntime::new(registry.clone());
    let orchestrator = orchestrator::Orchestrator::new(&config);
    replays::ensure_example_replay(&registry);

    let startup_manifest = auto_update::load_or_scan_startup(
        &config.project.build_version,
        &config.storage.database_dir,
    );
    let startup_build_version = if !startup_manifest.build_version.trim().is_empty()
        && project_r_shared::auto_update::is_newer_build_version(
            startup_manifest.build_version.trim(),
            &config.project.build_version,
        ) {
        startup_manifest.build_version.trim().to_string()
    } else {
        config.project.build_version.clone()
    };

    let (xmpp_tx, _) = broadcast::channel::<String>(64);
    let initial_launcher_state = LauncherRemoteState {
        pending_action: None,
        build_version: startup_build_version.clone(),
        playlist_id: "Playlist_DefaultSolo".to_string(),
        bot_count: 99,
        inject_gameserver: true,
        session_active: false,
        last_requested_by: None,
        updated_at: Utc::now(),
    };
    let state = Arc::new(AppState {
        active_build_version: Arc::new(RwLock::new(startup_build_version)),
        remote_launcher: Arc::new(RwLock::new(initial_launcher_state)),
        target_device: Arc::new(RwLock::new(config.platform.target_device)),
        lan_host_ip: Arc::new(RwLock::new(config.platform.lan_host_ip.clone())),
        config: config.clone(),
        store,
        xmpp_tx: xmpp_tx.clone(),
        xmpp_hub: xmpp::presence::XmppHub::new(),
        xmpp_access_tokens: Arc::new(RwLock::new(HashMap::new())),
        token_owners: Arc::new(RwLock::new(HashMap::new())),
        registry,
        social,
        shield,
        orchestrator,
        bridge_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        companion: companion::CompanionRuntime::new(),
        auto_update: Arc::new(RwLock::new(Arc::new(startup_manifest))),
        catalog_cache: Arc::new(RwLock::new(None)),
        console_bridge: Arc::new(console_bridge::ConsoleBridge::new()),
        storefront_lock: Arc::new(tokio::sync::Mutex::new(())),
    });

    // Bind guard: loopback and private LAN only. A public address requires the
    // operator to set PROJECTR_ALLOW_PUBLIC_BIND=1 explicitly.
    let allow_public_bind = project_r_shared::env_allow_public_bind();
    let requested_bind_host = std::env::var("PROJECTR_BIND_HOST")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| config.bind_host().to_string());
    let bind_host =
        match project_r_shared::guarded_bind_host(&requested_bind_host, allow_public_bind) {
            Ok(host) => host,
            Err(err) => {
                error!("[ProjectR-Backend] Refusing to start: {err}");
                std::process::exit(1);
            }
        };
    let http_addr = format!("{bind_host}:{}", config.network.http_eos_port);
    let xmpp_addr = format!("{bind_host}:{}", config.network.xmpp_ws_port);
    let allow_private_lan = (config.platform.lan_bridge_enabled
        || config.platform.target_device.requires_lan_bridge())
        && is_private_lan_ipv4(&config.platform.lan_host_ip);
    // Admin API remains strictly loopback-bound even when console/mobile LAN bridge is enabled.
    let admin_addr = config.admin_addr();

    let http_app = build_http_router(state.clone());
    let admin_app = build_admin_router(state.clone());

    let http_listener = tokio::net::TcpListener::bind(&http_addr)
        .await
        .expect("bind HTTP/EOS socket");
    let admin_listener = tokio::net::TcpListener::bind(&admin_addr)
        .await
        .expect("bind Admin API 127.0.0.1:3553");

    info!(
        "[ProjectR-Backend] HTTP/EOS listening on http://{} (target={})",
        http_addr,
        config.platform.target_device.id()
    );
    info!(
        "[ProjectR-Backend] Admin API listening on http://{}",
        admin_addr
    );
    info!(
        "[ProjectR-Backend] Admin & moderation dashboard: http://{}/admin (token: PROJECTR_ADMIN_TOKEN or first-start log)",
        admin_addr
    );

    let _shop_task = shop::spawn_scheduler(state.clone());
    let _season_task = season_timeline::spawn_scheduler(state.clone());
    let _orchestrator_task = orchestrator::spawn_health_loop(state.clone());
    let _pack_sync_task = spawn_pack_sync_loop(state.clone());
    let _auto_update_watch_task = auto_update::spawn_watcher(state.clone());
    if let Ok(manifest) = state.auto_update.read() {
        if let Some(total) = manifest.counts.get("total") {
            info!(
                "[ProjectR-Backend] Auto-update manifest build {} ready ({} assets)",
                manifest.build_version, total
            );
        }
    }
    shield::maybe_start_bridge(state.clone()).await;

    tokio::select! {
        res = axum::serve(
            http_listener,
            http_app.into_make_service_with_connect_info::<SocketAddr>(),
        ) => {
            if let Err(e) = res { error!("[ProjectR-Backend] HTTP server exited: {e}"); }
        }
        res = axum::serve(
            admin_listener,
            admin_app.into_make_service_with_connect_info::<SocketAddr>(),
        ) => {
            if let Err(e) = res { error!("[ProjectR-Backend] Admin API exited: {e}"); }
        }
        res = xmpp::run_xmpp_server_with_hub(
            xmpp_addr,
            xmpp_tx,
            allow_private_lan,
            state.xmpp_access_tokens.clone(),
            state.token_owners.clone(),
            state.xmpp_hub.clone(),
        ) => {
            if let Err(e) = res { error!("[ProjectR-Backend] XMPP server exited: {e}"); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vault() -> AccountVault {
        crate::catalog::build_default_vault(
            "acct_test",
            "Test Account",
            project_r_shared::ProgressionMode::UnlockAll,
            0,
            0,
        )
    }

    #[test]
    fn oauth_login_names_map_to_distinct_accounts() {
        let no_headers = HeaderMap::new();
        assert_eq!(oauth_requested_account(&no_headers, b"{}").unwrap(), None);
        assert_eq!(
            oauth_requested_account(
                &no_headers,
                br#"{"username":"ProjectRUser@projectr.local"}"#
            )
            .unwrap(),
            None
        );
        assert_eq!(
            oauth_requested_account(&no_headers, br#"{"username":"PlayerOne"}"#)
                .unwrap()
                .as_deref(),
            Some("PlayerOne")
        );
        assert_eq!(
            oauth_requested_account(&no_headers, b"grant_type=password&username=PlayerTwo")
                .unwrap()
                .as_deref(),
            Some("PlayerTwo")
        );
        let mut headers = HeaderMap::new();
        headers.insert("x-projectr-auth-login", "PlayerThree".parse().unwrap());
        assert_eq!(
            oauth_requested_account(&headers, b"").unwrap().as_deref(),
            Some("PlayerThree")
        );
        let email_a = oauth_requested_account(&no_headers, br#"{"username":"alice@example.com"}"#)
            .unwrap()
            .unwrap();
        let email_b = oauth_requested_account(&no_headers, br#"{"username":"bob@example.com"}"#)
            .unwrap()
            .unwrap();
        assert_ne!(email_a, email_b);
        assert!(email_a.len() <= 48);
        assert!(accounts::validate_account_id(&email_a).is_ok());
        // The same login always resolves to the same account.
        let again = oauth_requested_account(&no_headers, br#"{"username":"alice@example.com"}"#)
            .unwrap()
            .unwrap();
        assert_eq!(email_a, again);
        let mut long_headers = HeaderMap::new();
        long_headers.insert("x-projectr-auth-login", "a".repeat(130).parse().unwrap());
        assert!(oauth_requested_account(&long_headers, b"").is_err());
    }

    #[test]
    fn portal_equip_account_id_is_strict() {
        assert_eq!(
            portal_equip_account_id(None).unwrap(),
            "ProjectR_OfflineUser"
        );
        assert_eq!(
            portal_equip_account_id(Some("   ")).unwrap(),
            "ProjectR_OfflineUser"
        );
        assert_eq!(
            portal_equip_account_id(Some(" Player_One ")).unwrap(),
            "Player_One"
        );
        assert!(portal_equip_account_id(Some("bad id")).is_err());
        assert!(portal_equip_account_id(Some("../other")).is_err());
        assert!(portal_equip_account_id(Some(&"a".repeat(65))).is_err());
    }

    #[test]
    fn mcp_equip_requires_owned_item_and_valid_slot() {
        let mut vault = test_vault();
        let unowned = "AthenaCharacter:CID_4242_TestUnowned";
        vault
            .profiles
            .get_mut("athena")
            .unwrap()
            .items
            .remove(unowned);
        let before = vault.profiles["athena"].stats["attributes"]["favorite_character"].clone();

        let err = apply_equip_to_vault(&mut vault, "Character", unowned, 0, false).unwrap_err();
        assert!(err.contains("not owned"), "{err}");
        assert_eq!(
            vault.profiles["athena"].stats["attributes"]["favorite_character"],
            before
        );
        assert!(!vault.profiles["athena"].items.contains_key(unowned));

        // Invalid slots and malformed template IDs are rejected before mutation.
        assert!(apply_equip_to_vault(&mut vault, "NotASlot", unowned, 0, true).is_err());
        assert!(apply_equip_to_vault(&mut vault, "Character", "bad id", 0, true).is_err());

        // Only the trusted portal/Discord path may grant a missing item.
        apply_equip_to_vault(&mut vault, "Character", unowned, 0, true).unwrap();
        assert!(vault.profiles["athena"].items.contains_key(unowned));
        assert_eq!(
            vault.profiles["athena"].stats["attributes"]["favorite_character"],
            json!(unowned)
        );
    }

    #[test]
    fn equip_updates_instrument_and_jam_track_v4_slots() {
        let mut vault = test_vault();
        let instrument = "AthenaPickaxe:Pickaxe_TestInstrument";
        let track = "AthenaDance:EID_TestJamTrack";
        apply_equip_to_vault(&mut vault, "Instrument", instrument, 0, true).unwrap();
        apply_equip_to_vault(&mut vault, "JamTrack", track, 1, true).unwrap();
        let active = vault.active_locker_v4_id.clone();
        let loadout = vault
            .locker_v4_loadouts
            .get(&active)
            .expect("active V4 loadout");
        assert_eq!(
            loadout
                .slots
                .instrument_guitar
                .as_ref()
                .map(|e| e.template_id.as_str()),
            Some(instrument)
        );
        assert_eq!(
            loadout
                .slots
                .jam_tracks
                .get(1)
                .and_then(|e| e.as_ref())
                .map(|e| e.template_id.as_str()),
            Some(track)
        );
    }
    #[test]
    fn cosmetic_locks_block_wrong_outfit_and_allow_owner() {
        let mut vault = test_vault();
        // Test vault equips Midas, so Wolverine's claws must be rejected and
        // leave every equipped slot unchanged.
        let claws = "AthenaPickaxe:Pickaxe_ID_WolverineClaws";
        let err = apply_equip_to_vault(&mut vault, "Pickaxe", claws, 0, true).unwrap_err();
        assert!(err.contains("locked to outfit"), "{err}");
        assert_ne!(
            vault.profiles["athena"].stats["attributes"]["favorite_pickaxe"],
            json!(claws)
        );
        // Offline mode bypasses enforcement.
        apply_equip_to_vault_with_locks(&mut vault, "Pickaxe", claws, 0, true, false).unwrap();
        // Switching the outfit first makes the claws valid online.
        let wolverine = "AthenaCharacter:CID_408_Athena_Commando_M_Wolverine";
        apply_equip_to_vault(&mut vault, "Character", wolverine, 0, true).unwrap();
        apply_equip_to_vault(&mut vault, "Pickaxe", claws, 0, true).unwrap();
        assert_eq!(
            vault.profiles["athena"].stats["attributes"]["favorite_pickaxe"],
            json!(claws)
        );

        let table = crate::cosmetic_locks::CosmeticLockTable::load_from_catalog(StdPath::new(
            "assets/cosmetics/catalog.json",
        ));
        assert!(!table.is_allowed_for_outfit(
            claws,
            "CID_842_Athena_Commando_M_HightowerSquash",
            true
        ));
        assert!(table.is_allowed_for_outfit(claws, "CID_408_Athena_Commando_M_Wolverine", true));
        assert!(table.is_allowed_for_outfit(claws, "CID_Any", false));
    }
}
