//! Embedded web admin & moderation dashboard (`/admin`) and its JSON API.

use crate::registry::KvTable;
use crate::{api_error, companion, events, shop, stateful, AppState};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use project_r_shared::version_packs;
use project_r_shared::McpItem;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const ADMIN_HTML: &str = include_str!("admin_ui.html");

fn is_authed(state: &AppState, headers: &HeaderMap, query: &HashMap<String, String>) -> bool {
    state
        .shield
        .is_admin(headers, query.get("token").map(String::as_str))
}

/// `GET /admin` — single-file dashboard shell. Data calls need the bearer token.
pub async fn admin_page() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        ADMIN_HTML,
    )
        .into_response()
}

/// `GET /admin/api/overview` — aggregated live state for the dashboard.
pub async fn admin_overview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if !is_authed(&state, &headers, &query) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let bans = state.shield.bans();
    let shield_players = state.shield.players_snapshot();
    let shield_suspicion = state.shield.engine.suspicion_snapshot();
    let shield_cfg = state.shield.engine.config();
    let presence: Vec<Value> = state
        .social
        .presence
        .iter()
        .map(|p| json!(p.value()))
        .collect();
    let matches: Vec<Value> = state
        .registry
        .kv_list(KvTable::Matches)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<Value>(&raw).ok())
        .map(|m| {
            json!({
                "key": m.get("key").cloned().unwrap_or(Value::Null),
                "matchId": m.get("matchId").cloned().unwrap_or(Value::Null),
                "playlistId": m.get("playlistId").cloned().unwrap_or(Value::Null),
                "players": m.get("players").cloned().unwrap_or_else(|| json!([])),
                "started": m.get("started").cloned().unwrap_or(Value::Null),
                "ended": m.get("ended").cloned().unwrap_or(Value::Null),
                "activeEvent": m.get("activeEvent").cloned().unwrap_or(Value::Null),
                "udpPort": m.get("udpPort").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let replay_count = state
        .registry
        .kv_list(KvTable::Replays)
        .map(|r| r.len())
        .unwrap_or(0);
    let crashes = state.shield.crashes();
    let crash_groups = group_crashes(&crashes);
    let companion_devices = companion::list_registered_devices(&state.store)
        .map(|d| d.len())
        .unwrap_or(0);
    let active_version = stateful::active_version(&state);
    let version_pack = version_packs::ensure_version_pack(&active_version).ok();
    let pack_sync_last = state.store.state_get("pack_sync_last").ok().flatten();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "moderation": {
            "bans": bans,
        },
        "shield": {
            "enabled": state.shield.anticheat_enabled(),
            "players": shield_players,
            "suspicion": shield_suspicion,
            "bans": bans,
            "kickThreshold": shield_cfg.scoring.kick_threshold,
            "banThreshold": shield_cfg.scoring.ban_threshold,
            "totalBlocked": state.shield.bans().len(),
        },
        "presence": presence,
        "matches": matches,
        "servers": state.orchestrator.status(),
        "shop": shop::status(&state),
        "events": events::snapshot(&state),
        "replays": { "count": replay_count },
        "crashes": crashes.len(),
        "crashGroupCount": crash_groups.len(),
        "crashGroups": crash_groups.iter().take(10).collect::<Vec<_>>(),
        "companionDevices": companion_devices,
        "queue": stateful::queue_state_snapshot(&state),
        "versionPack": version_pack,
        "packSyncLast": pack_sync_last,
        "bridge": {
            "enabled": state.config.bridge.enabled || state.bridge_active.load(std::sync::atomic::Ordering::Relaxed),
            "lanIp": state.config.bridge.lan_ip,
            "httpPort": state.config.bridge.http_port,
            "httpsPort": state.config.bridge.https_port,
        },
        "time": chrono::Utc::now().to_rfc3339(),
    }))
    .into_response()
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRequest {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub vbucks: i64,
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub quantity: u32,
    #[serde(default)]
    pub set_vbucks: Option<i64>,
}

/// `POST /admin/api/grant` — grant V-Bucks and/or one cosmetic to an account.
pub async fn admin_grant(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let req: GrantRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid grant JSON: {err}"),
            )
            .into_response()
        }
    };
    let account_id = if req.account_id.trim().is_empty() {
        "ProjectR_OfflineUser".to_string()
    } else {
        req.account_id.trim().to_string()
    };
    let item_id = req.item_id.trim().to_string();
    let quantity = req.quantity.max(1);
    let mut applied_item = String::new();
    let mut new_balance = 0i64;
    let result = state.store.mutate_account(&account_id, |vault| {
        if let Some(target) = req.set_vbucks {
            vault.vbucks = target.max(0);
        } else if req.vbucks != 0 {
            vault.vbucks = (vault.vbucks + req.vbucks).max(0);
        }
        if !item_id.is_empty() {
            if !item_id.contains(':') {
                return Err("itemId must be a full template id such as AthenaCharacter:CID_...".to_string());
            }
            let athena = vault
                .profiles
                .get_mut("athena")
                .ok_or_else(|| "athena profile missing".to_string())?;
            athena.items.insert(
                item_id.clone(),
                McpItem {
                    template_id: item_id.clone(),
                    attributes: json!({ "item_seen": true, "granted_by": "ProjectR-Admin-Dashboard" }),
                    quantity: i64::from(quantity),
                },
            );
            athena.rvn += 1;
            athena.command_revision += 1;
            applied_item = item_id.clone();
        }
        new_balance = vault.vbucks;
        Ok(())
    });
    match result {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accountId": vault.account_id,
                "vbucks": vault.vbucks,
                "grantedItem": if applied_item.is_empty() { Value::Null } else { json!(applied_item) },
                "quantity": if applied_item.is_empty() { 0 } else { quantity },
                "deltaVbucks": new_balance,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Crash grouping and diagnostics
// ---------------------------------------------------------------------------

fn crash_field(crash: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        crash.get(*key).and_then(|value| {
            let text = match value {
                Value::String(s) => s.trim().to_string(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            if text.is_empty() || text == "null" {
                None
            } else {
                Some(text)
            }
        })
    })
}

fn normalize_crash_text(raw: &str) -> String {
    let normalized: Vec<String> = raw
        .split_whitespace()
        .map(|token| {
            if token.starts_with("0x") || token.starts_with("0X") {
                "0x?".to_string()
            } else {
                token.to_string()
            }
        })
        .collect();
    normalized.join(" ").chars().take(140).collect()
}

/// Stable signature for a crash report. Uses an explicit signature field when
/// present, otherwise module/function/exception code, otherwise the first line
/// of the message or stack. Hex addresses are masked so the same fault groups
/// together across runs.
pub fn crash_signature(crash: &Value) -> String {
    if let Some(sig) = crash_field(
        crash,
        &[
            "signature",
            "fingerprint",
            "crashSignature",
            "crash_signature",
        ],
    ) {
        return normalize_crash_text(&sig);
    }
    let parts: Vec<String> = ["module", "function"]
        .iter()
        .filter_map(|key| crash_field(crash, &[key]))
        .collect();
    let code = crash_field(
        crash,
        &["exceptionCode", "exception_code", "errorCode", "crashType"],
    );
    let mut signature = if parts.is_empty() {
        String::new()
    } else {
        normalize_crash_text(&parts.join(" | "))
    };
    if let Some(code) = code {
        if !signature.is_empty() {
            signature.push_str(" | ");
        }
        signature.push_str(&code.chars().take(40).collect::<String>());
    }
    if !signature.is_empty() {
        return signature;
    }
    let message = crash_field(
        crash,
        &[
            "message",
            "error",
            "reason",
            "stack",
            "stackTrace",
            "stack_trace",
            "report",
        ],
    )
    .unwrap_or_else(|| "unknown crash".to_string());
    let first_line = message.lines().next().unwrap_or("unknown crash");
    normalize_crash_text(first_line)
}

/// Group crash reports by signature. Groups are sorted by count (highest first)
/// and then by most recent report.
pub fn group_crashes(crashes: &[Value]) -> Vec<Value> {
    struct Group {
        count: u64,
        first_seen: String,
        last_seen: String,
        sample_id: Value,
        versions: Vec<String>,
        platforms: Vec<String>,
    }
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for crash in crashes {
        let signature = crash_signature(crash);
        let received = crash
            .get("receivedAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let group = groups.entry(signature).or_insert_with(|| Group {
            count: 0,
            first_seen: received.clone(),
            last_seen: received.clone(),
            sample_id: crash.get("id").cloned().unwrap_or(Value::Null),
            versions: Vec::new(),
            platforms: Vec::new(),
        });
        group.count += 1;
        if group.first_seen.is_empty() || (!received.is_empty() && received < group.first_seen) {
            group.first_seen = received.clone();
        }
        if received >= group.last_seen {
            group.last_seen = received.clone();
        }
        if let Some(version) = crash_field(crash, &["buildVersion", "build_version", "version"]) {
            if !group.versions.contains(&version) {
                group.versions.push(version);
            }
        }
        if let Some(platform) = crash_field(crash, &["platform", "os", "platformId"]) {
            if !group.platforms.contains(&platform) {
                group.platforms.push(platform);
            }
        }
    }
    let mut list: Vec<Value> = groups
        .into_iter()
        .map(|(signature, group)| {
            json!({
                "signature": signature,
                "count": group.count,
                "firstSeen": group.first_seen,
                "lastSeen": group.last_seen,
                "sampleId": group.sample_id,
                "versions": group.versions,
                "platforms": group.platforms,
            })
        })
        .collect();
    list.sort_by(|a, b| {
        let count_a = a["count"].as_u64().unwrap_or(0);
        let count_b = b["count"].as_u64().unwrap_or(0);
        count_b.cmp(&count_a).then_with(|| {
            let last_a = a["lastSeen"].as_str().unwrap_or("");
            let last_b = b["lastSeen"].as_str().unwrap_or("");
            last_b.cmp(last_a)
        })
    });
    list
}

/// `GET /admin/api/diagnostics` — admin only. Downloads a JSON bundle with the
/// sanitized config, counts, grouped crashes, version pack state and which
/// secret environment variables are set (names only, never values).
/// No tokens, secrets or account credentials are included.
pub async fn admin_diagnostics(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if !is_authed(&state, &headers, &query) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let crashes = state.shield.crashes();
    let crash_groups = group_crashes(&crashes);
    let packs_dir = version_packs::default_version_packs_dir();
    let active_version = stateful::active_version(&state);
    let catalog = version_packs::versions_catalog(packs_dir.as_deref(), &active_version);
    let target_device = state
        .target_device
        .read()
        .map(|d| d.id().to_string())
        .unwrap_or_else(|_| state.config.platform.target_device.id().to_string());
    let companion_devices = companion::list_registered_devices(&state.store)
        .map(|devices| {
            devices
                .into_iter()
                .map(|d| json!({ "id": d.id, "name": d.name, "createdAt": d.created_at, "expiresAt": d.expires_at, "lastSeenAt": d.last_seen_at }))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let eula = stateful::eula_acceptances(&state);
    let grants = stateful::access_grants(&state);
    let datarouter_count = state
        .store
        .state_list_prefix(stateful::DATAROUTER_KEY_PREFIX)
        .map(|r| r.len())
        .unwrap_or(0);
    let env_set = |name: &str| {
        std::env::var(name)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    };
    let body = json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "product": {
            "name": state.config.project.name,
            "backendVersion": env!("CARGO_PKG_VERSION"),
            "activeVersion": active_version,
            "supportedVersionRange": state.config.project.supported_version_range,
            "engineVersion": state.config.project.engine_version,
        },
        "host": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        },
        "config": {
            "bindHost": state.config.bind_host(),
            "httpEosPort": state.config.network.http_eos_port,
            "xmppWsPort": state.config.network.xmpp_ws_port,
            "adminApiPort": state.config.network.admin_api_port,
            "gameserverUdpPort": state.config.network.gameserver_udp_port,
            "lanBridgeEnabled": state.config.platform.lan_bridge_enabled,
            "lanHostIp": state.config.platform.lan_host_ip,
            "targetDevice": target_device,
            "bridgeEnabled": state.config.bridge.enabled,
            "databaseDir": state.config.storage.database_dir,
            "databaseFile": state.config.storage.database_file,
            "progressionMode": state.config.project.progression_mode,
        },
        "counts": {
            "accounts": state.store.list_account_ids().map(|a| a.len()).unwrap_or(0),
            "bans": state.shield.bans().len(),
            "matches": state.registry.kv_list(KvTable::Matches).map(|m| m.len()).unwrap_or(0),
            "replays": state.registry.kv_list(KvTable::Replays).map(|r| r.len()).unwrap_or(0),
            "crashes": crashes.len(),
            "crashGroups": crash_groups.len(),
            "companionDevices": companion_devices.len(),
            "eulaAcceptances": eula.len(),
            "accessGrants": grants.len(),
            "datarouterEvents": datarouter_count,
        },
        "crashGroups": crash_groups,
        "queue": stateful::queue_state_snapshot(&state),
        "eulaAcceptances": eula,
        "accessGrants": grants,
        "companionDevices": companion_devices,
        "versionPacks": {
            "packsDir": catalog["packsDir"],
            "autoPacksDir": catalog["autoPacksDir"],
            "autoPacksEnabled": catalog["autoPacksEnabled"],
            "directoryPackCount": catalog["directoryPackCount"],
            "autoPackCount": catalog["autoPackCount"],
            "builtinPackCount": catalog["builtinPackCount"],
            "totalPackCount": catalog["totalPackCount"],
            "errors": catalog["errors"],
            "autoErrors": catalog["autoErrors"],
            "resolved": catalog["resolved"],
        },
        "packSyncLast": state.store.state_get("pack_sync_last").ok().flatten(),
        "environment": {
            "PROJECTR_ADMIN_TOKEN": env_set("PROJECTR_ADMIN_TOKEN"),
            "PROJECTR_PLATFORM": env_set("PROJECTR_PLATFORM"),
            "PROJECTR_PERF_PROFILE": env_set("PROJECTR_PERF_PROFILE"),
            "DISCORD_BOT_TOKEN": env_set("DISCORD_BOT_TOKEN"),
            "PROJECTR_ALLOW_PUBLIC_BIND": env_set("PROJECTR_ALLOW_PUBLIC_BIND"),
            "PROJECTR_VERSION_PACKS_DIR": env_set("PROJECTR_VERSION_PACKS_DIR"),
            "PROJECTR_AUTO_PACKS": env_set("PROJECTR_AUTO_PACKS"),
            "PROJECTR_AUTO_PACKS_DIR": env_set("PROJECTR_AUTO_PACKS_DIR"),
            "PROJECTR_PACK_SYNC": env_set("PROJECTR_PACK_SYNC"),
            "PROJECTR_PACK_SYNC_URL": env_set("PROJECTR_PACK_SYNC_URL"),
        },
        "notes": [
            "This file has no tokens, secrets or passwords.",
            "Attach it to bug reports together with the last part of the backend log.",
        ],
    });
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"projectr-diagnostics.json\""),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_signatures_mask_addresses_and_use_specific_fields() {
        let c1 = json!({ "message": "Access violation at 0x7FF1234 in module X" });
        let c2 = json!({ "message": "Access violation at 0x00ABCDEF in module X" });
        assert_eq!(crash_signature(&c1), crash_signature(&c2));
        assert!(crash_signature(&c1).contains("0x?"));

        let explicit = json!({ "signature": "abort|RenderThread", "message": "other" });
        assert_eq!(crash_signature(&explicit), "abort|RenderThread");

        let fields = json!({ "module": "FortniteClient-Win64-Shipping.exe", "function": "FScene::Tick", "exceptionCode": "0xC0000005" });
        assert_eq!(
            crash_signature(&fields),
            "FortniteClient-Win64-Shipping.exe | FScene::Tick | 0xC0000005"
        );
    }

    #[test]
    fn crashes_group_by_signature_and_sort_by_count() {
        let crashes = vec![
            json!({ "id": "a", "receivedAt": "2026-01-01T10:00:00Z", "module": "m", "function": "f1", "buildVersion": "44.10" }),
            json!({ "id": "b", "receivedAt": "2026-01-01T11:00:00Z", "module": "m", "function": "f1", "buildVersion": "44.10", "platform": "windows_pc" }),
            json!({ "id": "c", "receivedAt": "2026-01-01T12:00:00Z", "module": "m", "function": "f1", "buildVersion": "40.00" }),
            json!({ "id": "d", "receivedAt": "2026-01-01T13:00:00Z", "module": "m", "function": "f2" }),
        ];
        let groups = group_crashes(&crashes);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0]["signature"], "m | f1");
        assert_eq!(groups[0]["count"], 3);
        assert_eq!(groups[0]["firstSeen"], "2026-01-01T10:00:00Z");
        assert_eq!(groups[0]["lastSeen"], "2026-01-01T12:00:00Z");
        assert_eq!(groups[0]["versions"], json!(["44.10", "40.00"]));
        assert_eq!(groups[0]["platforms"], json!(["windows_pc"]));
        assert_eq!(groups[1]["signature"], "m | f2");
        assert_eq!(groups[1]["count"], 1);
    }

    #[test]
    fn empty_crash_list_groups_to_empty() {
        assert!(group_crashes(&[]).is_empty());
    }
}
