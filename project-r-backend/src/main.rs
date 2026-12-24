mod catalog;
mod db;
mod legacy_importer;
mod shop_ai;
mod xmpp;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use db::VaultStore;
use project_r_shared::{
    generate_device_engine_ini, is_private_lan_ipv4, is_supported_build_version,
    season_num_from_version, supported_season_presets, AccountVault, AdminLockerCommand,
    AdminModeToggleRequest, AdminSeasonRequest, LauncherRemoteRequest, LauncherRemoteState,
    LockerV4Loadout, MatchRewardRequest, McpItem, McpProfileChange, McpProfileId, McpResponse,
    ProjectRConfig, PurchaseCatalogRequest, RefundMtxRequest, ShieldIntegrityReport, ShieldStatus,
    ShieldTelemetryEvent, TargetDevicePlatform, VariantSelection,
};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path as StdPath;
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tracing::{error, info};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    config: ProjectRConfig,
    store: Arc<VaultStore>,
    xmpp_tx: broadcast::Sender<String>,
    xmpp_access_tokens: Arc<RwLock<HashMap<String, i64>>>,
    parties: Arc<RwLock<HashMap<String, serde_json::Value>>>,
    active_build_version: Arc<RwLock<String>>,
    remote_launcher: Arc<RwLock<LauncherRemoteState>>,
    target_device: Arc<RwLock<TargetDevicePlatform>>,
    lan_host_ip: Arc<RwLock<String>>,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..max_len {
        let ab = if i < a.len() { a[i] } else { 0 };
        let bb = if i < b.len() { b[i] } else { 0 };
        diff |= ab ^ bb;
    }
    diff == 0 && !a.is_empty()
}

fn verify_admin_header(headers: &HeaderMap) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    let expected = match std::env::var("PROJECTR_ADMIN_SECRET") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => return Ok(()), // Loopback-only mode when no shared secret is configured.
    };
    let provided = headers
        .get("x-projectr-admin-secret")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::UNAUTHORIZED,
            "Missing or invalid X-ProjectR-Admin-Secret header.",
        ))
    }
}

fn extract_client_version(headers: &HeaderMap, state: &AppState) -> String {
    if let Some(hdr) = headers.get("x-projectr-build").and_then(|v| v.to_str().ok()) {
        if is_supported_build_version(hdr) {
            return hdr.trim().to_string();
        }

    }
    if let Some(ua) = headers.get("user-agent").and_then(|v| v.to_str().ok()) {
        if let Some(idx) = ua.find("Release-") {
            let rest = &ua[idx + "Release-".len()..];
            let ver: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !ver.is_empty() && is_supported_build_version(&ver) {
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

fn issue_access_token(state: &AppState) -> Result<(String, i64, String), String> {
    let token = format!("projectr_token_{}", Uuid::new_v4());
    let expires_at = Utc::now() + chrono::Duration::hours(8);
    let expires_at_unix = expires_at.timestamp();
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

fn api_error(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(json!({ "error": msg.into() })))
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

fn effective_advertised_host(state: &AppState) -> String {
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

async fn version_check(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let req_ver = query
        .get("version")
        .cloned()
        .unwrap_or_else(|| extract_client_version(&headers, &state));
    let supported = is_supported_build_version(&req_ver);
    Json(json!({
        "type": if supported { "NO_UPDATE" } else { "UNSUPPORTED_BUILD_VERSION" },
        "version": req_ver,
        "minSupportedVersion": "OT1",
        "maxSupportedVersion": "44.10",
        "supported": supported,
        "edition": state.config.project.edition
    }))
}

async fn lightswitch_status() -> impl IntoResponse {
    Json(json!([{
        "serviceInstanceId": "fortnite",
        "status": "UP",
        "message": "Project R Offline Preservation (OT1 - v44.10 Current Season)",
        "maintenanceUri": null,
        "overrideCatalogIds": ["a7f138b2e51945ffbfdacc1af7ef4121"],
        "allowedActions": ["PLAY", "DOWNLOAD"],
        "banned": false
    }]))
}

async fn datarouter_stub() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

async fn oauth_token(State(state): State<Arc<AppState>>) -> axum::response::Response {
    let account_id = "ProjectR_OfflineUser";
    let vault = state
        .store
        .get_or_create_account(account_id, "ProjectRUser")
        .unwrap_or_else(|_| {
            catalog::build_default_vault(
                account_id,
                "ProjectRUser",
                state.config.project.progression_mode,
                state.config.economy.starting_vbucks,
                state.config.economy.starting_return_tickets,
            )
        });

    let (access_token, expires_at_unix, expires_at) = match issue_access_token(&state) {
        Ok(token) => token,
        Err(err) => {
            error!("[ProjectR-Backend] Failed to issue OAuth token: {err}");
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Token service unavailable").into_response();
        }
    };

    let client_id = if state.config.discord.client_id.trim().is_empty() {
        "projectr_client".to_string()
    } else {
        state.config.discord.client_id.clone()
    };

    Json(json!({
        "access_token": access_token,
        "expires_in": expires_at_unix.saturating_sub(Utc::now().timestamp()),
        "expires_at": expires_at,
        "token_type": "bearer",
        "refresh_token": format!("projectr_refresh_{}", Uuid::new_v4()),
        "refresh_expires": 115200,
        "account_id": vault.account_id,
        "client_id": client_id,
        "internal_client": true,
        "displayName": vault.display_name,
        "app": "fortnite",
        "in_app_id": vault.account_id
    })).into_response()
}

async fn account_info(Path(account_id): Path<String>, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.store.get_or_create_account(&account_id, "ProjectRUser") {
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

async fn content_pages(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let active_ver = state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone());
    let mode_label = if state.config.project.mode.to_ascii_lowercase().contains("online") {
        "Online Multiplayer Mode"
    } else {
        "Offline Single-Player Mode"
    };
    let brand = if state.config.project.name.trim().is_empty() {
        "Project Rv1"
    } else {
        state.config.project.name.trim()
    };

    Json(json!({
        "_title": "fortnite-game",
        "_activeDate": Utc::now(),
        "emergencynotice": {
            "news": {
                "messages": [{
                    "hidden": false,
                    "_type": "CommonUI Simple Message Base",
                    "title": format!("{brand} — v{active_ver}"),
                    "body": format!("{mode_label} active • Supported builds OT1 – v44.10"),
                    "spotlight": true
                }]
            }
        },
        "emergencynoticev2": {
            "emergencynotices": {
                "emergencynotices": [{
                    "gamemodes": [],
                    "hidden": false,
                    "_type": "Emergency Notice Base",
                    "title": brand,
                    "body": format!("Running {mode_label} on v{active_ver}.")
                }]
            }
        },
        "subgameinfo": {
            "battleroyale": {
                "color": "0b132b",
                "description": format!("{brand} Battle Royale, Zero Build, Reload & OG"),
                "subgame": "battleroyale",
                "standardMessageLine1": brand,
                "title": "Battle Royale"
            },
            "savetheworld": {
                "color": "1c2541",
                "description": "Twine Peaks PL 145 & 144 Schematics ready.",
                "subgame": "savetheworld",
                "standardMessageLine1": brand,
                "title": "Save the World"
            },
            "creative": {
                "color": "3a506b",
                "description": "Build and explore custom islands locally.",
                "subgame": "creative",
                "standardMessageLine1": brand,
                "title": "Creative"
            }
        },
        "subgameselectdata": {
            "saveTheWorldUnowned": { "message": { "title": "Save the World", "body": "Unlocked in Project Rv1." } },
            "saveTheWorld": { "message": { "title": "Save the World", "body": "Twine Peaks PL 145 Ready." } },
            "battleRoyale": { "message": { "title": "Battle Royale", "body": format!("{brand} v{active_ver} • {mode_label}") } },
            "creative": { "message": { "title": "Creative", "body": "Custom islands and training grounds." } }
        },
        "battleroyalenews": {
            "news": {
                "messages": [{
                    "title": format!("{brand} — v{active_ver}"),
                    "body": format!("{mode_label} • Preservation Suite (OT1 – v44.10)"),
                    "spotlight": true
                }]
            }
        },
        "savetheworldnews": {
            "news": {
                "messages": [{
                    "title": "Twine Peaks PL 145 Ready",
                    "body": "All 144 schematics and Save the World theaters unlocked.",
                    "spotlight": true
                }]
            }
        }
    }))
}

async fn cloudstorage_system() -> impl IntoResponse {
    Json(json!([]))
}

async fn get_or_refresh_shop(state: &AppState, vault: &AccountVault) -> Result<project_r_shared::ShopAiCatalog, String> {
    if let Some(existing) = state.store.load_shop_catalog()? {
        if existing.expires_at > Utc::now() {
            return Ok(existing);
        }
    }
    let fresh = shop_ai::generate_shop_rotation(&state.config, vault);
    state.store.save_shop_catalog(&fresh)?;
    Ok(fresh)
}

async fn storefront_catalog(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let vault = match state.store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser") {
        Ok(v) => v,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match get_or_refresh_shop(&state, &vault).await {
        Ok(catalog) => (StatusCode::OK, Json(serde_json::to_value(catalog).unwrap_or_default())),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn rotate_shop_now(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let vault = match state.store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser") {
        Ok(v) => v,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let fresh = shop_ai::generate_shop_rotation(&state.config, &vault);
    if let Err(e) = state.store.save_shop_catalog(&fresh) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (StatusCode::OK, Json(serde_json::to_value(fresh).unwrap_or_default()))
}

async fn mcp_client_command(
    Path((account_id, operation)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
    let client_ver = extract_client_version(&headers, &state);
    let client_season = season_num_from_version(&client_ver);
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
            let req: PurchaseCatalogRequest = match serde_json::from_value(payload) {
                Ok(r) => r,
                Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("Invalid purchase payload: {e}")),
            };
            let current_vault = match state.store.get_or_create_account(&account_id, "ProjectRUser") {
                Ok(v) => v,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let catalog = match get_or_refresh_shop(&state, &current_vault).await {
                Ok(c) => c,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let mut receipt = None;
            let updated = state.store.mutate_account(&account_id, |vault| {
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
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "RefundMtxPurchase" => {
            let req: RefundMtxRequest = match serde_json::from_value(payload) {
                Ok(r) => r,
                Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("Invalid refund payload: {e}")),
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
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
            let slot_idx = payload
                .get("slotIndex")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as usize;
            let locker_id = payload
                .get("lockerItem")
                .and_then(|v| v.as_str())
                .unwrap_or("CosmeticLocker:cosmeticlocker_athena")
                .to_string();

            let updated = state.store.mutate_account(&account_id, |vault| {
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
                            while arr.len() <= slot_idx {
                                arr.push(json!(""));
                            }
                            arr[slot_idx] = json!(item_to_slot);
                        }
                    }
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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

            let updated = state.store.mutate_account(&account_id, |vault| {
                let athena = vault
                    .profiles
                    .get_mut("athena")
                    .ok_or_else(|| "athena profile missing".to_string())?;
                if let Some(attrs) = athena.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                    match slot_name {
                        "Character" => { attrs.insert("favorite_character".to_string(), json!(item_to_slot)); }
                        "Backpack" => { attrs.insert("favorite_backpack".to_string(), json!(item_to_slot)); }
                        "Pickaxe" => { attrs.insert("favorite_pickaxe".to_string(), json!(item_to_slot)); }
                        "Glider" => { attrs.insert("favorite_glider".to_string(), json!(item_to_slot)); }
                        "SkyDiveContrail" => { attrs.insert("favorite_skydivecontrail".to_string(), json!(item_to_slot)); }
                        "MusicPack" => { attrs.insert("favorite_musicpack".to_string(), json!(item_to_slot)); }
                        "LoadingScreen" => { attrs.insert("favorite_loadingscreen".to_string(), json!(item_to_slot)); }
                        "Dance" => {
                            let arr = attrs.entry("favorite_dance").or_insert_with(|| json!(vec![""; 6]));
                            if let Some(list) = arr.as_array_mut() {
                                while list.len() <= index { list.push(json!("")); }
                                list[index] = json!(item_to_slot);
                            }
                        }
                        "ItemWrap" => {
                            let arr = attrs.entry("favorite_itemwraps").or_insert_with(|| json!(vec![""; 7]));
                            if let Some(list) = arr.as_array_mut() {
                                while list.len() <= index { list.push(json!("")); }
                                list[index] = json!(item_to_slot);
                            }
                        }
                        _ => {}
                    }
                }
                athena.rvn += 1;
                athena.command_revision += 1;
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "MarkItemSeen" => {
            let item_ids: Vec<String> = payload
                .get("itemIds")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                .unwrap_or_default();
            let updated = state.store.mutate_account(&account_id, |vault| {
                if let Some(profile) = vault.profiles.get_mut(parsed_profile.as_str()) {
                    for id in &item_ids {
                        if let Some(item) = profile.items.get_mut(id) {
                            if let Some(obj) = item.attributes.as_object_mut() {
                                obj.insert("item_seen".to_string(), json!(true));
                            }
                        }
                    }
                    profile.rvn += 1;
                    profile.command_revision += 1;
                }
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "SetItemFavoriteStatusBatch" => {
            let item_ids: Vec<String> = payload
                .get("itemIds")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                .unwrap_or_default();
            let fav_flags: Vec<bool> = payload
                .get("itemFavStatus")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|x| x.as_bool().unwrap_or(false)).collect())
                .unwrap_or_default();
            let updated = state.store.mutate_account(&account_id, |vault| {
                if let Some(profile) = vault.profiles.get_mut(parsed_profile.as_str()) {
                    for (idx, id) in item_ids.iter().enumerate() {
                        let fav = fav_flags.get(idx).copied().unwrap_or(true);
                        if let Some(item) = profile.items.get_mut(id) {
                            if let Some(obj) = item.attributes.as_object_mut() {
                                obj.insert("favorite".to_string(), json!(fav));
                            }
                        }
                    }
                    profile.rvn += 1;
                    profile.command_revision += 1;
                }
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "SetAffiliateName" => {
            let affiliate = payload
                .get("affiliateName")
                .and_then(|v| v.as_str())
                .unwrap_or("PROJECT_RV1")
                .to_string();
            let updated = state.store.mutate_account(&account_id, |vault| {
                if let Some(cc) = vault.profiles.get_mut("common_core") {
                    if let Some(attrs) = cc.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                        attrs.insert("mtx_affiliate".to_string(), json!(affiliate));
                        attrs.insert("mtx_affiliate_set_time".to_string(), json!(Utc::now()));
                    }
                    cc.rvn += 1;
                    cc.command_revision += 1;
                }
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "SetReceiveGiftsEnabled" => {
            let enabled = payload
                .get("bReceiveGifts")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let updated = state.store.mutate_account(&account_id, |vault| {
                if let Some(cc) = vault.profiles.get_mut("common_core") {
                    if let Some(attrs) = cc.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                        attrs.insert("allowed_to_receive_gifts".to_string(), json!(enabled));
                    }
                    cc.rvn += 1;
                    cc.command_revision += 1;
                }
                Ok(())
            });
            match updated {
                Ok(vault) => {
                    let profile = vault.profiles.get(parsed_profile.as_str()).cloned().unwrap();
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
        "ClaimMfaEnabled" | "ClientQuestLogin" | "QueryProfile" | "UpdateQuestClientObjectives" | "ClaimQuestReward" => {
            let vault = match state.store.get_or_create_account(&account_id, "ProjectRUser") {
                Ok(v) => v,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let Some(mut profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                return api_error(StatusCode::NOT_FOUND, "Profile not found");
            };
            profile.version = client_ver.clone();
            if parsed_profile == McpProfileId::Athena {
                if let Some(attrs) = profile.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                    attrs.insert("season_num".to_string(), json!(client_season));
                }
            }
            let resp = McpResponse {
                profile_revision: profile.rvn,
                profile_id: profile.profile_id.clone(),
                profile_changes_base_revision: profile.rvn,
                profile_changes: vec![McpProfileChange {
                    change_type: "fullProfileUpdate".to_string(),
                    item_id: None,
                    item: None,
                    name: Some("profile".to_string()),
                    value: Some(serde_json::to_value(&profile).unwrap_or_default()),
                }],
                profile_command_revision: profile.command_revision,
                server_time: Utc::now(),
                multi_update: Vec::new(),
                notifications: Vec::new(),
                response_version: 1,
            };
            (StatusCode::OK, Json(serde_json::to_value(resp).unwrap_or_default()))
        }
        _ => {
            let vault = match state.store.get_or_create_account(&account_id, "ProjectRUser") {
                Ok(v) => v,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let Some(mut profile) = vault.profiles.get(parsed_profile.as_str()).cloned() else {
                return api_error(StatusCode::NOT_FOUND, "Profile not found");
            };
            profile.version = client_ver.clone();
            if parsed_profile == McpProfileId::Athena {
                if let Some(attrs) = profile.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                    attrs.insert("season_num".to_string(), json!(client_season));
                }
            }
            let resp = McpResponse {
                profile_revision: profile.rvn,
                profile_id: profile.profile_id.clone(),
                profile_changes_base_revision: profile.rvn,
                profile_changes: vec![McpProfileChange {
                    change_type: "fullProfileUpdate".to_string(),
                    item_id: None,
                    item: None,
                    name: Some("profile".to_string()),
                    value: Some(serde_json::to_value(&profile).unwrap_or_default()),
                }],
                profile_command_revision: profile.command_revision,
                server_time: Utc::now(),
                multi_update: Vec::new(),
                notifications: Vec::new(),
                response_version: 1,
            };
            (StatusCode::OK, Json(serde_json::to_value(resp).unwrap_or_default()))
        }
    }
}

async fn locker_v4_get(
    Path((deployment_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match state.store.get_or_create_account(&account_id, "ProjectRUser") {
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
        vault.locker_v4_loadouts.insert(loadout_id.clone(), loadout.clone());
        Ok(())
    });

    match updated {
        Ok(_) => {
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                "LockerV4_Update",
            ));
            (StatusCode::OK, Json(serde_json::to_value(loadout).unwrap_or_default()))
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn match_reward(
    State(state): State<Arc<AppState>>,
    Json(req): Json<MatchRewardRequest>,
) -> impl IntoResponse {
    let account_id = req
        .account_id
        .clone()
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());

    let mut reward_res = None;
    let updated = state.store.mutate_account(&account_id, |vault| {
        reward_res = Some(shop_ai::apply_match_reward(&state.config, vault, &req));
        Ok(())
    });

    match updated {
        Ok(_) => {
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                "MatchReward",
            ));
            (
                StatusCode::OK,
                Json(serde_json::to_value(reward_res.unwrap()).unwrap_or_default()),
            )
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stw_missions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser") {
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
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(cmd): Json<AdminLockerCommand>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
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
                template_id,
                level,
                ..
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
                if let Some(attrs) = athena.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
                    attrs.insert("solid_gold_peely_level".to_string(), json!(vault.solid_gold_peely_level));
                    attrs.insert("scratched_8ball_percent".to_string(), json!(vault.scratched_8ball_percent));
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
                    if let Some(attrs) = cc.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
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
            let _ = state.xmpp_tx.send(xmpp::build_profile_refresh_stanza(
                &account_id,
                &summary,
            ));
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
    headers: HeaderMap,
    Path(action): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(mut payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err.into_response();
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("action".to_string(), json!(action));
    }
    match serde_json::from_value::<AdminLockerCommand>(payload) {
        Ok(cmd) => admin_locker_command(headers, State(state), Json(cmd)).await.into_response(),
        Err(e) => api_error(StatusCode::BAD_REQUEST, format!("Invalid admin action payload: {e}")).into_response(),
    }
}

async fn admin_toggle_progression(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminModeToggleRequest>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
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
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn admin_vault_snapshot(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
    match state.store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser") {
        Ok(vault) => (StatusCode::OK, Json(serde_json::to_value(vault).unwrap_or_default())),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn admin_import_legacy(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
    let account_id = payload
        .get("account_id")
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser")
        .to_string();
    let athena_path = payload.get("athena_path").and_then(|v| v.as_str()).map(StdPath::new);
    let shop_path = payload.get("shop_path").and_then(|v| v.as_str()).map(StdPath::new);

    let mut report = None;
    let updated = state.store.mutate_account(&account_id, |vault| {
        let r = if athena_path.is_some() || shop_path.is_some() {
            legacy_importer::import_legacy_files(vault, athena_path, shop_path)?
        } else {
            legacy_importer::import_legacy_values(
                vault,
                payload.get("athena"),
                payload.get("shop"),
            )?
        };
        report = Some(r);
        Ok(())
    });

    match updated {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "accountId": account_id, "report": report })),
        ),
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

async fn stw_claim_rewards(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    let claim_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("all");
    let mut awarded = 0i64;
    let updated = state.store.mutate_account("ProjectR_OfflineUser", |vault| {
        for quest in &mut vault.quests {
            if !quest.completed && (claim_type == "all" || quest.quest_id.to_ascii_lowercase().contains(claim_type)) {
                quest.current = quest.target;
                quest.completed = true;
                vault.vbucks += quest.vbucks_reward;
                awarded += quest.vbucks_reward;
            }
        }
        if let Some(cc) = vault.profiles.get_mut("common_core") {
            if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                mtx.quantity = vault.vbucks;
            }
            cc.rvn += 1;
        }
        Ok(())
    });
    match updated {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "claimType": claim_type,
                "vbucksAwarded": awarded,
                "newBalance": vault.vbucks,
                "message": if awarded > 0 {
                    format!("Claimed pending STW quests for +{awarded} V-Bucks.")
                } else {
                    "No unclaimed STW quests remaining.".to_string()
                }
            })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn shield_post_telemetry(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(mut event): Json<ShieldTelemetryEvent>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
    if event.event_id.is_empty() {
        event.event_id = Uuid::new_v4().to_string();
    }
    if let Err(e) = state.store.record_shield_event(&event) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (StatusCode::OK, Json(json!({ "ok": true, "eventId": event.event_id })))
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
            format!("udp://{} (tick={})", state.config.gameserver_addr(), state.config.network.net_tick_rate),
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
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminSeasonRequest>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
    if !is_supported_build_version(&req.build_version) {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!("Build version '{}' is outside supported range (OT1 - v44.10).", req.build_version),
        );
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
            if let Some(attrs) = athena.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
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
            "seasonNum": season_num
        })),
    )
}

async fn get_launcher_remote(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.remote_launcher.read() {
        Ok(guard) => (StatusCode::OK, Json(serde_json::to_value(&*guard).unwrap_or_default())),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "Launcher state lock poisoned"),
    }
}

async fn post_launcher_remote(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(req): Json<LauncherRemoteRequest>,
) -> impl IntoResponse {
    if let Err(err) = verify_admin_header(&headers) {
        return err;
    }
    if let Some(ref ver) = req.build_version {
        if !is_supported_build_version(ver) {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Build version '{ver}' is outside supported range (OT1 - v44.10)."),
            );
        }
        if let Ok(mut ver_guard) = state.active_build_version.write() {
            *ver_guard = ver.clone();
        }
    }

    let snapshot = {
        let Ok(mut guard) = state.remote_launcher.write() else {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Launcher state lock poisoned");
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
        obj.insert("lan_host_ip".to_string(), json!(effective_advertised_host(&state)));
    }
    (StatusCode::OK, Json(out))
}

async fn oauth_verify(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let token_and_expiry = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|token| access_token_expiry(&state, token).map(|expiry| (token, expiry)));
    let Some((token, expires_at)) = token_and_expiry else {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"Unauthorized"})));
    };
    let Some(expires_at_string) = chrono::DateTime::<Utc>::from_timestamp(expires_at, 0)
        .map(|value| value.to_rfc3339())
    else {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Token service unavailable");
    };
    (
        StatusCode::OK,
        Json(json!({
        "token": token,
        "session_id": "projectr_session_v1",
        "token_type": "bearer",
        "client_id": "projectr_client",
        "internal_client": true,
        "client_service": "fortnite",
        "account_id": "ProjectR_OfflineUser",
        "expires_in": expires_at.saturating_sub(Utc::now().timestamp()),
        "expires_at": expires_at_string,
        "auth_method": "password",
        "display_name": "ProjectRUser",
        "app": "fortnite",
        "in_app_id": "ProjectR_OfflineUser"
        })),
    )
}

async fn oauth_kill_sessions() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

async fn account_query(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn waitingroom_stub() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

async fn enabled_features_stub() -> impl IntoResponse {
    Json(json!([]))
}

async fn try_play_on_platform() -> impl IntoResponse {
    (StatusCode::OK, "true")
}

async fn grant_access_stub() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

async fn eula_stub() -> impl IntoResponse {
    Json(json!({}))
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

async fn calendar_timeline(headers: HeaderMap, State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn friends_summary() -> impl IntoResponse {
    Json(json!({
        "friends": [],
        "incoming": [],
        "outgoing": [],
        "suggested": [],
        "blocklist": [],
        "settings": { "acceptInvites": "public" }
    }))
}

async fn party_user_state(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let current: Vec<serde_json::Value> = state
        .parties
        .read()
        .map(|map| {
            map.values()
                .filter(|p| {
                    p.get("members")
                        .and_then(|m| m.as_array())
                        .is_some_and(|arr| arr.iter().any(|mem| mem["account_id"].as_str() == Some(&account_id)))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    Json(json!({
        "current": current,
        "pending": [],
        "invites": [],
        "pings": []
    }))
}

async fn party_create(
    State(state): State<Arc<AppState>>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let party_id = Uuid::new_v4().to_string();
    let join_info = body.get("join_info").cloned().unwrap_or_else(|| json!({}));
    let account_id = join_info
        .get("connection")
        .and_then(|c| c.get("id"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.split('@').next())
        .unwrap_or("ProjectR_OfflineUser")
        .to_string();
    let now = Utc::now();
    let party = json!({
        "id": party_id,
        "created_at": now,
        "updated_at": now,
        "config": body.get("config").cloned().unwrap_or_else(|| json!({})),
        "meta": body.get("meta").cloned().unwrap_or_else(|| json!({})),
        "members": [{
            "account_id": account_id,
            "meta": {},
            "connections": [join_info.get("connection").cloned().unwrap_or_else(|| json!({}))],
            "revision": 0,
            "updated_at": now,
            "joined_at": now,
            "role": "CAPTAIN"
        }],
        "applicants": [],
        "invites": [],
        "revision": 0
    });
    if let Ok(mut map) = state.parties.write() {
        map.insert(party_id.clone(), party.clone());
    }
    (StatusCode::OK, Json(party))
}

async fn party_get(
    Path(party_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let found = state.parties.read().ok().and_then(|m| m.get(&party_id).cloned());
    match found {
        Some(party) => (StatusCode::OK, Json(party)),
        None => api_error(StatusCode::NOT_FOUND, "Party not found"),
    }
}

async fn party_delete(
    Path(party_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if let Ok(mut map) = state.parties.write() {
        map.remove(&party_id);
    }
    StatusCode::NO_CONTENT
}

async fn matchmaking_find_player() -> impl IntoResponse {
    Json(json!([]))
}

async fn matchmaking_ticket(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let host = effective_advertised_host(&state);
    Json(json!({
        "serviceUrl": format!("ws://{}:{}", host, state.config.network.xmpp_ws_port),
        "ticketType": "mms-player",
        "payload": account_id,
        "signature": Uuid::new_v4().to_string()
    }))
}

async fn matchmaking_session_info(
    Path(session_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let host = effective_advertised_host(&state);
    Json(json!({
        "id": session_id,
        "ownerId": "ProjectR_OfflineUser",
        "ownerName": "[ProjectR]LocalServer",
        "serverName": "[ProjectR]LocalServer",
        "serverAddress": host,
        "serverPort": state.config.network.gameserver_udp_port,
        "maxPublicPlayers": 100,
        "openPublicPlayers": 99,
        "maxPrivatePlayers": 0,
        "openPrivatePlayers": 0,
        "shouldAdvertise": false,
        "allowJoinInProgress": true,
        "allowInvites": true,
        "usesPresence": false,
        "allowJoinViaPresence": true,
        "allowJoinViaPresenceFriendsOnly": false,
        "buildUniqueId": format!("projectr_{}", state.config.project.build_version.replace('.', "_")),
        "attributes": {
            "REGION_s": "LOCAL",
            "GAMEMODE_s": "FORTATHENA",
            "ALLOWBROADCASTING_b": false,
            "SUBREGION_s": "LOOPBACK",
            "DCID_s": "PROJECTR-LOCAL"
        },
        "serverKey": Uuid::new_v4().simple().to_string(),
        "publicPlayers": [],
        "privatePlayers": [],
        "totalPlayers": 1,
        "started": false
    }))
}

async fn matchmaking_session_join(Path(session_id): Path<String>) -> impl IntoResponse {
    Json(json!({ "joined": true, "sessionId": session_id }))
}

fn build_http_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/fortnite/api/versioncheck", get(version_check))
        .route("/fortnite/api/v2/versioncheck/:platform", get(version_check))
        .route("/lightswitch/api/service/Fortnite/status", get(lightswitch_status))
        .route("/lightswitch/api/service/bulk/status", get(lightswitch_status))
        .route("/waitingroom/api/waitingroom", get(waitingroom_stub))
        .route("/datarouter/api/v1/public/data", post(datarouter_stub))
        .route("/account/api/oauth/token", post(oauth_token))
        .route("/account/api/oauth/verify", get(oauth_verify))
        .route("/account/api/oauth/sessions/kill", delete(oauth_kill_sessions))
        .route("/account/api/oauth/sessions/kill/:token", delete(oauth_kill_sessions))
        .route("/account/api/public/account", get(account_query))
        .route("/account/api/public/account/:account_id", get(account_info))
        .route("/account/api/public/account/:account_id/externalAuths", get(friends_list_empty))
        .route("/eulatracking/api/public/agreements/fn/account/:account_id", get(eula_stub))
        .route("/eulatracking/api/shared/agreements/fn", get(eula_stub))
        .route("/fortnite/api/game/v2/enabled_features", get(enabled_features_stub))
        .route("/fortnite/api/game/v2/tryPlayOnPlatform/account/:account_id", post(try_play_on_platform))
        .route("/fortnite/api/game/v2/grant_access/:account_id", post(grant_access_stub))
        .route("/fortnite/api/calendar/v1/timeline", get(calendar_timeline))
        .route("/content/api/pages/fortnite-game", get(content_pages))
        .route("/fortnite/api/cloudstorage/system", get(cloudstorage_system))
        .route("/fortnite/api/cloudstorage/system/config", get(cloudstorage_system_config))
        .route("/fortnite/api/cloudstorage/user/:account_id", get(cloudstorage_user))
        .route("/fortnite/api/storefront/v2/catalog", get(storefront_catalog))
        .route("/friends/api/public/friends/:account_id", get(friends_list_empty))
        .route("/friends/api/public/blocklist/:account_id", get(friends_list_empty))
        .route("/friends/api/public/list/fortnite/:account_id/recentPlayers", get(friends_list_empty))
        .route("/friends/api/v1/:account_id/summary", get(friends_summary))
        .route("/party/api/v1/Fortnite/user/:account_id", get(party_user_state))
        .route("/party/api/v1/Fortnite/parties", post(party_create))
        .route("/party/api/v1/Fortnite/parties/:party_id", get(party_get).delete(party_delete))
        .route("/fortnite/api/matchmaking/session/findPlayer/:account_id", get(matchmaking_find_player))
        .route("/fortnite/api/game/v2/matchmakingservice/ticket/player/:account_id", get(matchmaking_ticket))
        .route("/fortnite/api/matchmaking/session/:session_id", get(matchmaking_session_info))
        .route("/fortnite/api/matchmaking/session/:session_id/join", post(matchmaking_session_join))
        .route("/api/projectr/shop/rotate", post(rotate_shop_now))
        .route(
            "/fortnite/api/game/v2/profile/:account_id/client/:operation",
            post(mcp_client_command),
        )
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
        .route("/api/projectr/stw/claim", post(stw_claim_rewards))
        .route("/api/projectr/seasons", get(list_supported_seasons))
        .route("/api/projectr/platforms", get(list_supported_platforms))
        .route("/api/projectr/shield/telemetry", post(shield_post_telemetry))
        .route("/api/projectr/shield/status", get(shield_status))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

fn build_admin_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/projectr/seasons", get(list_supported_seasons))
        .route("/api/projectr/platforms", get(list_supported_platforms))
        .route("/api/projectr/admin/season", post(admin_set_season))
        .route("/api/projectr/admin/import_legacy", post(admin_import_legacy))
        .route(
            "/api/projectr/launcher/remote",
            get(get_launcher_remote).post(post_launcher_remote),
        )
        .route("/api/projectr/admin/locker", post(admin_locker_command))
        .route("/api/projectr/admin/locker/:action", post(admin_locker_named_action))
        .route("/api/projectr/admin/mode", post(admin_toggle_progression))
        .route("/api/projectr/admin/vault", get(admin_vault_snapshot))
        .route("/api/projectr/shop/rotate", post(rotate_shop_now))
        .route("/api/projectr/match/reward", post(match_reward))
        .route("/api/projectr/shield/telemetry", post(shield_post_telemetry))
        .route("/api/projectr/shield/status", get(shield_status))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config = ProjectRConfig::load_or_default(StdPath::new("ProjectR.toml"));
    let store = match VaultStore::open(&config) {
        Ok(s) => s,
        Err(e) => {
            error!("[ProjectR-Backend] Failed to initialize VaultStore: {e}");
            std::process::exit(1);
        }
    };

    let (xmpp_tx, _) = broadcast::channel::<String>(64);
    let initial_launcher_state = LauncherRemoteState {
        pending_action: None,
        build_version: config.project.build_version.clone(),
        playlist_id: "Playlist_DefaultSolo".to_string(),
        bot_count: 99,
        inject_gameserver: true,
        session_active: false,
        last_requested_by: None,
        updated_at: Utc::now(),
    };
    let state = Arc::new(AppState {
        active_build_version: Arc::new(RwLock::new(config.project.build_version.clone())),
        remote_launcher: Arc::new(RwLock::new(initial_launcher_state)),
        target_device: Arc::new(RwLock::new(config.platform.target_device)),
        lan_host_ip: Arc::new(RwLock::new(config.platform.lan_host_ip.clone())),
        config: config.clone(),
        store,
        xmpp_tx: xmpp_tx.clone(),
        xmpp_access_tokens: Arc::new(RwLock::new(HashMap::new())),
        parties: Arc::new(RwLock::new(HashMap::new())),
    });

    let http_addr = config.http_bind_addr();
    let xmpp_addr = config.xmpp_bind_addr();
    let allow_private_lan =
        (config.platform.lan_bridge_enabled || config.platform.target_device.requires_lan_bridge())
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

    tokio::select! {
        res = axum::serve(http_listener, http_app) => {
            if let Err(e) = res { error!("[ProjectR-Backend] HTTP server exited: {e}"); }
        }
        res = axum::serve(admin_listener, admin_app) => {
            if let Err(e) = res { error!("[ProjectR-Backend] Admin API exited: {e}"); }
        }
        res = xmpp::run_xmpp_server(
            xmpp_addr,
            xmpp_tx,
            allow_private_lan,
            state.xmpp_access_tokens.clone(),
        ) => {
            if let Err(e) = res { error!("[ProjectR-Backend] XMPP server exited: {e}"); }
        }
    }
}
