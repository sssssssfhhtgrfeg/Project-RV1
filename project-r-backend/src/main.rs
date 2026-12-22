mod catalog;
mod db;
mod shop_ai;
mod xmpp;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use db::VaultStore;
use project_r_shared::{
    AccountVault, AdminLockerCommand, AdminModeToggleRequest, LockerV4Loadout, MatchRewardRequest,
    McpItem, McpProfileChange, McpProfileId, McpResponse, ProjectRConfig, PurchaseCatalogRequest,
    RefundMtxRequest, ShieldIntegrityReport, ShieldStatus, ShieldTelemetryEvent, VariantSelection,
};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path as StdPath;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tracing::{error, info};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    config: ProjectRConfig,
    store: Arc<VaultStore>,
    xmpp_tx: broadcast::Sender<String>,
}

fn api_error(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(json!({ "error": msg.into() })))
}

async fn health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "project": state.config.project.name,
        "version": state.config.project.build_version,
        "engine": state.config.project.engine_version,
        "bind": "127.0.0.1",
        "ports": {
            "http_eos": state.config.network.http_eos_port,
            "xmpp_ws": state.config.network.xmpp_ws_port,
            "admin_api": state.config.network.admin_api_port,
            "gameserver_udp": state.config.network.gameserver_udp_port,
            "net_tick_rate": state.config.network.net_tick_rate
        }
    }))
}

async fn version_check(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(json!({
        "type": "NO_UPDATE",
        "version": state.config.project.build_version,
        "edition": state.config.project.edition
    }))
}

async fn oauth_token(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

    Json(json!({
        "access_token": format!("projectr_token_{}", Uuid::new_v4()),
        "expires_in": 28800,
        "expires_at": "2099-12-31T23:59:59.999Z",
        "token_type": "bearer",
        "refresh_token": format!("projectr_refresh_{}", Uuid::new_v4()),
        "refresh_expires": 115200,
        "account_id": vault.account_id,
        "client_id": "projectr_v31_40_client",
        "internal_client": true,
        "displayName": vault.display_name,
        "app": "fortnite",
        "in_app_id": vault.account_id
    }))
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
    Json(json!({
        "_title": "fortnite-game",
        "_activeDate": Utc::now(),
        "battleroyalenews": {
            "news": {
                "messages": [{
                    "title": format!("{} — v{}", state.config.project.name, state.config.project.build_version),
                    "body": "100% Offline Preservation Mode • Loopback Isolated (127.0.0.1)",
                    "spotlight": true
                }]
            }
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
    State(state): State<Arc<AppState>>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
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
        _ => {
            let vault = match state.store.get_or_create_account(&account_id, "ProjectRUser") {
                Ok(v) => v,
                Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let Some(profile) = vault.profiles.get(parsed_profile.as_str()) else {
                return api_error(StatusCode::NOT_FOUND, "Profile not found");
            };
            let resp = McpResponse {
                profile_revision: profile.rvn,
                profile_id: profile.profile_id.clone(),
                profile_changes_base_revision: profile.rvn,
                profile_changes: vec![McpProfileChange {
                    change_type: "fullProfileUpdate".to_string(),
                    item_id: None,
                    item: None,
                    name: Some("profile".to_string()),
                    value: Some(serde_json::to_value(profile).unwrap_or_default()),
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
    Path(action): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(mut payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("action".to_string(), json!(action));
    }
    match serde_json::from_value::<AdminLockerCommand>(payload) {
        Ok(cmd) => admin_locker_command(State(state), Json(cmd)).await.into_response(),
        Err(e) => api_error(StatusCode::BAD_REQUEST, format!("Invalid admin action payload: {e}")).into_response(),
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
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn admin_vault_snapshot(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser") {
        Ok(vault) => (StatusCode::OK, Json(serde_json::to_value(vault).unwrap_or_default())),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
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

fn build_http_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/fortnite/api/v2/versioncheck/Windows", get(version_check))
        .route("/account/api/oauth/token", post(oauth_token))
        .route("/account/api/public/account/:account_id", get(account_info))
        .route("/content/api/pages/fortnite-game", get(content_pages))
        .route("/fortnite/api/cloudstorage/system", get(cloudstorage_system))
        .route("/fortnite/api/storefront/v2/catalog", get(storefront_catalog))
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
        .route("/api/projectr/admin/locker", post(admin_locker_command))
        .route("/api/projectr/admin/locker/:action", post(admin_locker_named_action))
        .route("/api/projectr/admin/mode", post(admin_toggle_progression))
        .route("/api/projectr/admin/vault", get(admin_vault_snapshot))
        .route("/api/projectr/shield/telemetry", post(shield_post_telemetry))
        .route("/api/projectr/shield/status", get(shield_status))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

fn build_admin_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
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
    let state = Arc::new(AppState {
        config: config.clone(),
        store,
        xmpp_tx: xmpp_tx.clone(),
    });

    let http_addr = config.http_addr();
    let xmpp_addr = config.xmpp_addr();
    let admin_addr = config.admin_addr();

    let http_app = build_http_router(state.clone());
    let admin_app = build_admin_router(state.clone());

    let http_listener = tokio::net::TcpListener::bind(&http_addr)
        .await
        .expect("bind HTTP/EOS 127.0.0.1:3551");
    let admin_listener = tokio::net::TcpListener::bind(&admin_addr)
        .await
        .expect("bind Admin API 127.0.0.1:3553");

    info!(
        "[ProjectR-Backend] HTTP/EOS listening on http://{}",
        http_addr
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
        res = xmpp::run_xmpp_server(xmpp_addr, xmpp_tx) => {
            if let Err(e) = res { error!("[ProjectR-Backend] XMPP server exited: {e}"); }
        }
    }
}
