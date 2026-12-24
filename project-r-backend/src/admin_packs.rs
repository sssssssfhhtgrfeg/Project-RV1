//! Admin Special Packs visibility, claim logs, and grant/revoke controls.
//! All reads and writes go through the single SQLite WAL `VaultStore`; grants
//! and revokes also push an XMPP profile refresh and log the admin action.

use crate::catalog::packs::{self, SpecialPack, GIFT_BOX_TEMPLATE};
use crate::db::{DiscordLinkRecord, VaultStore};
use crate::{api_error, AppState};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{DateTime, Utc};
use project_r_shared::AccountVault;
use project_r_shared::ProgressionMode;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

fn active_window(pack: &SpecialPack) -> Value {
    match pack.pack_id.as_str() {
        packs::FIRST_TIME_JOIN_PACK_ID => {
            json!({ "label": "Always active", "from": null, "until": null })
        }
        packs::CHRISTMAS_PACK_ID => {
            json!({ "label": "December 1-30 UTC", "from": "12-01", "until": "12-30" })
        }
        packs::NEW_YEARS_PACK_ID => {
            json!({ "label": "December 28 - January 7 UTC", "from": "12-28", "until": "01-07" })
        }
        _ => json!({ "label": "Always active", "from": null, "until": null }),
    }
}

fn is_pack_active_now(pack: &SpecialPack, now: DateTime<Utc>) -> bool {
    packs::get_active_special_packs_at(true, now)
        .iter()
        .find(|p| p.pack_id == pack.pack_id)
        .map(|_| {
            // `get_active_special_packs_at(true, ..)` returns all packs, so use
            // the non-forced call for the seasonal window check.
            packs::get_active_special_packs_at(false, now)
                .iter()
                .any(|active| active.pack_id == pack.pack_id)
        })
        .unwrap_or(false)
}

fn pack_view(pack: &SpecialPack, total_claims: u64, now: DateTime<Utc>) -> Value {
    let mut grants: Vec<Value> = pack
        .rewards
        .iter()
        .map(|r| json!({ "templateId": r.template_id, "quantity": r.quantity }))
        .collect();
    if pack.vbucks_bonus > 0 {
        grants
            .push(json!({ "templateId": "Currency:MtxPurchased", "quantity": pack.vbucks_bonus }));
    }
    json!({
        "id": pack.pack_id,
        "packId": pack.pack_id,
        "offerId": pack.offer_id,
        "title": pack.title,
        "description": pack.description,
        "price": pack.vbucks_price,
        "vbucksPrice": pack.vbucks_price,
        "isFree": pack.vbucks_price == 0,
        "oneTimeOnly": pack.one_time_only,
        "active": is_pack_active_now(pack, now),
        "activeWindow": active_window(pack),
        "item_count": grants.len(),
        "itemCount": grants.len(),
        "grants": grants,
        "vbucks_grant": pack.vbucks_bonus,
        "vbucksGrant": pack.vbucks_bonus,
        "giftBoxTemplate": GIFT_BOX_TEMPLATE,
        "giftBox": GIFT_BOX_TEMPLATE,
        "total_claims": total_claims,
        "totalClaims": total_claims,
    })
}

/// `GET /api/admin/packs` — every pack with exact item counts and live claims.
pub async fn list_packs(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let vaults = match state.store.list_account_vaults() {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let now = Utc::now();
    let mut claim_counts: HashMap<String, u64> = HashMap::new();
    for vault in &vaults {
        for pack_id in vault.claimed_special_packs.keys() {
            *claim_counts.entry(pack_id.clone()).or_insert(0) += 1;
        }
    }
    let items: Vec<Value> = packs::all_special_packs()
        .iter()
        .map(|pack| {
            let total = claim_counts.get(&pack.pack_id).copied().unwrap_or(0);
            pack_view(pack, total, now)
        })
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "packs": items,
            "count": items.len(),
            "accounts": vaults.len(),
            "giftBoxTemplate": GIFT_BOX_TEMPLATE,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimsQuery {
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
}

/// `GET /api/admin/packs/claims?accountId=...` — per-player claim logs with
/// timestamps, linked Discord tag and Offline/Online Progression mode.
pub async fn list_claims(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ClaimsQuery>,
) -> impl IntoResponse {
    let filter = query
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(account_id) = filter {
        if let Err(err) = crate::accounts::validate_account_id(account_id) {
            return api_error(StatusCode::BAD_REQUEST, err).into_response();
        }
    }
    let vaults = match state.store.list_account_vaults() {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let links = state.store.discord_list().unwrap_or_default();
    let link_by_account: HashMap<String, crate::db::DiscordLinkRecord> = links
        .into_iter()
        .map(|l| (l.account_id.clone(), l))
        .collect();
    let online = state.config.project.is_multiplayer();
    let mut claims: Vec<Value> = Vec::new();
    for vault in &vaults {
        if let Some(wanted) = filter {
            if !vault.account_id.eq_ignore_ascii_case(wanted) {
                continue;
            }
        }
        let link = link_by_account.get(&vault.account_id);
        let discord_tag = link
            .map(
                |l| match l.global_name.as_deref().filter(|g| !g.trim().is_empty()) {
                    Some(global) => format!("{} (@{})", global, l.username),
                    None => format!("@{}", l.username),
                },
            )
            .unwrap_or_default();
        let mode = if online || vault.progression_mode == ProgressionMode::Progression {
            "Online Progression"
        } else {
            "Offline"
        };
        for (pack_id, claimed_at) in &vault.claimed_special_packs {
            let pack_title = packs::find_pack_by_id(pack_id)
                .map(|p| p.title)
                .unwrap_or_else(|| pack_id.clone());
            claims.push(json!({
                "accountId": vault.account_id,
                "account_id": vault.account_id,
                "displayName": vault.display_name,
                "discordId": link.map(|l| l.discord_id.clone()),
                "discordTag": if discord_tag.is_empty() { Value::Null } else { json!(discord_tag) },
                "discord_id": link.map(|l| l.discord_id.clone()),
                "packId": pack_id,
                "packTitle": pack_title,
                "claimedAt": claimed_at,
                "mode": mode,
                "progressionMode": mode,
                "role": link.map(|l| l.role.clone()).unwrap_or_else(|| "player".to_string()),
            }));
        }
    }
    claims.sort_by(|a, b| {
        b["claimedAt"]
            .as_str()
            .unwrap_or_default()
            .cmp(a["claimedAt"].as_str().unwrap_or_default())
    });
    (
        StatusCode::OK,
        Json(json!({
            "claims": claims,
            "count": claims.len(),
            "accountId": filter,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackActionRequest {
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
    #[serde(default, alias = "discord_id")]
    pub discord_id: Option<String>,
    #[serde(default)]
    pub pack_id: String,
    #[serde(default, alias = "offerId")]
    pub pack: Option<String>,
}

fn requested_pack(req: &PackActionRequest) -> Result<SpecialPack, String> {
    let raw = if !req.pack_id.trim().is_empty() {
        req.pack_id.trim()
    } else {
        req.pack.as_deref().map(str::trim).unwrap_or("")
    };
    if raw.is_empty() {
        return Err("packId is required.".to_string());
    }
    if raw.len() > 64 {
        return Err("packId is too long.".to_string());
    }
    packs::find_pack_by_id(raw)
        .or_else(|| packs::find_pack_by_offer_id(raw))
        .ok_or_else(|| format!("Unknown special pack: {raw}"))
}

/// Resolve the audit actor from the authenticated admin request, never from
/// the target account's Discord link.
fn admin_actor(state: &AppState, headers: &HeaderMap) -> String {
    let mut tokens: Vec<&str> = Vec::new();
    if let Some(token) = crate::bearer_token(headers) {
        tokens.push(token);
    }
    for name in ["x-admin-api-key", "x-admin-token"] {
        if let Some(token) = headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
        {
            if !token.is_empty() {
                tokens.push(token);
            }
        }
    }
    for token in &tokens {
        if let Some(claims) = crate::security::verify_session_jwt(state, token) {
            if let Ok(Some(link)) = state.store.discord_get_by_account_id(&claims.sub) {
                return format!("discord:{}", link.discord_id);
            }
            return format!("session:{}", claims.sub);
        }
        if crate::security::verify_admin_jwt(state, token) {
            return "admin-jwt".to_string();
        }
    }
    "admin-api".to_string()
}

/// Apply one admin pack grant through the SQLite store and build the XMPP
/// refresh stanza. Separated from the Axum handler so tests can verify grant,
/// GiftBox delivery and claim locks against a real temporary SQLite store.
fn perform_grant(
    store: &VaultStore,
    account_id: &str,
    link: Option<&DiscordLinkRecord>,
    pack: &SpecialPack,
    actor: &str,
) -> Result<(AccountVault, String), (StatusCode, String)> {
    store
        .get_or_create_account(
            account_id,
            link.map(|l| l.display_name.as_str())
                .unwrap_or("ProjectRUser"),
        )
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err))?;
    let updated = store.mutate_account(account_id, |vault| {
        if vault.claimed_special_packs.contains_key(&pack.pack_id) {
            return Err(format!(
                "Special pack {} is already claimed; revoke it first to grant again.",
                pack.pack_id
            ));
        }
        if !packs::claim_special_pack(vault, account_id, pack) {
            return Err(format!(
                "Could not grant special pack {} (unsupported account or insufficient funds).",
                pack.pack_id
            ));
        }
        Ok(())
    });
    match updated {
        Ok(vault) => {
            let _ = store.log_admin_pack_action(
                account_id,
                link.map(|l| l.discord_id.as_str()),
                &pack.pack_id,
                "grant",
                actor,
            );
            let stanza = crate::xmpp::build_profile_refresh_stanza_named(
                account_id,
                "AdminSpecialPack_Granted",
                Some(&vault.display_name),
            );
            Ok((vault, stanza))
        }
        Err(err) => {
            let status = if err.contains("already claimed") {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            Err((status, err))
        }
    }
}

/// Remove one pack claim, its granted items, GiftBox and V-Bucks bonus, then
/// build the XMPP refresh stanza.
fn perform_revoke(
    store: &VaultStore,
    account_id: &str,
    link: Option<&DiscordLinkRecord>,
    pack: &SpecialPack,
    actor: &str,
) -> Result<(AccountVault, String), (StatusCode, String)> {
    if store
        .get_account(account_id)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err))?
        .is_none()
    {
        return Err((
            StatusCode::NOT_FOUND,
            "Account vault not found.".to_string(),
        ));
    }
    let updated = store.mutate_account(account_id, |vault| {
        if vault.claimed_special_packs.remove(&pack.pack_id).is_none() {
            return Err(format!(
                "Special pack {} is not claimed on this account.",
                pack.pack_id
            ));
        }
        let now = Utc::now();
        let bonus = pack.vbucks_bonus.max(0);
        vault.vbucks = (vault.vbucks - bonus).max(0);
        if let Some(common_core) = vault.profiles.get_mut("common_core") {
            if let Some(mtx) = common_core.items.get_mut("Currency:MtxPurchased") {
                mtx.quantity = vault.vbucks;
            }
            common_core.rvn += 1;
            common_core.command_revision += 1;
            common_core.updated = now;
        }
        if let Some(athena) = vault.profiles.get_mut("athena") {
            for reward in &pack.rewards {
                athena.items.remove(&reward.template_id);
            }
            if athena
                .items
                .get(GIFT_BOX_TEMPLATE)
                .map(|item| {
                    item.attributes.get("packId").and_then(Value::as_str)
                        == Some(pack.pack_id.as_str())
                })
                .unwrap_or(false)
            {
                athena.items.remove(GIFT_BOX_TEMPLATE);
            }
            athena.rvn += 1;
            athena.command_revision += 1;
            athena.updated = now;
        }
        Ok(())
    });
    match updated {
        Ok(vault) => {
            let _ = store.log_admin_pack_action(
                account_id,
                link.map(|l| l.discord_id.as_str()),
                &pack.pack_id,
                "revoke",
                actor,
            );
            let stanza = crate::xmpp::build_profile_refresh_stanza_named(
                account_id,
                "AdminSpecialPack_Revoked",
                Some(&vault.display_name),
            );
            Ok((vault, stanza))
        }
        Err(err) => Err((StatusCode::CONFLICT, err)),
    }
}

/// `POST /api/admin/packs/grant` — grant a pack (by packId or offerId) to an
/// account ID or linked Discord ID, with immediate GiftBox XMPP delivery.
pub async fn grant_pack(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<PackActionRequest>,
) -> impl IntoResponse {
    let pack = match requested_pack(&req) {
        Ok(p) => p,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let (account_id, link) = match crate::discord_auth::resolve_target_account(
        &state.store,
        req.account_id.as_deref(),
        req.discord_id.as_deref(),
    ) {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let actor = admin_actor(&state, &headers);
    match perform_grant(&state.store, &account_id, link.as_ref(), &pack, &actor) {
        Ok((vault, stanza)) => {
            let _ = state.xmpp_tx.send(stanza);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "action": "grant",
                    "accountId": vault.account_id,
                    "displayName": vault.display_name,
                    "packId": pack.pack_id,
                    "offerId": pack.offer_id,
                    "itemCount": pack.rewards.len(),
                    "vbucks": vault.vbucks,
                    "claimedAt": vault.claimed_special_packs.get(&pack.pack_id),
                    "giftBoxTemplate": GIFT_BOX_TEMPLATE,
                    "xmppRefreshSent": true,
                })),
            )
                .into_response()
        }
        Err((status, err)) => api_error(status, err).into_response(),
    }
}

/// `POST /api/admin/packs/revoke` — reset the claim lock and remove the pack's
/// granted items, GiftBox and V-Bucks bonus (clamped at zero).
pub async fn revoke_pack(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<PackActionRequest>,
) -> impl IntoResponse {
    let pack = match requested_pack(&req) {
        Ok(p) => p,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let (account_id, link) = match crate::discord_auth::resolve_target_account(
        &state.store,
        req.account_id.as_deref(),
        req.discord_id.as_deref(),
    ) {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let actor = admin_actor(&state, &headers);
    match perform_revoke(&state.store, &account_id, link.as_ref(), &pack, &actor) {
        Ok((vault, stanza)) => {
            let _ = state.xmpp_tx.send(stanza);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "action": "revoke",
                    "accountId": vault.account_id,
                    "displayName": vault.display_name,
                    "packId": pack.pack_id,
                    "itemCount": pack.rewards.len(),
                    "vbucks": vault.vbucks,
                    "claimed": false,
                    "claimLockReset": true,
                    "xmppRefreshSent": true,
                })),
            )
                .into_response()
        }
        Err((status, err)) => api_error(status, err).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_view_reports_exact_grant_count_and_gift_box() {
        let pack = packs::find_pack_by_id(packs::CHRISTMAS_PACK_ID).expect("christmas pack");
        let view = pack_view(&pack, 3, Utc::now());
        let grants = view["grants"].as_array().expect("grants array");
        // 4 cosmetic rewards + 1 Currency:MtxPurchased grant = 5 itemGrants.
        assert_eq!(grants.len(), 5);
        assert_eq!(view["item_count"].as_u64(), Some(5));
        assert_eq!(view["itemCount"].as_u64(), Some(5));
        assert_eq!(view["total_claims"].as_u64(), Some(3));
        assert_eq!(view["vbucks_grant"].as_i64(), Some(600));
        assert_eq!(view["giftBoxTemplate"].as_str(), Some(GIFT_BOX_TEMPLATE));
    }

    #[test]
    fn admin_pack_grant_and_revoke_deliver_xmpp_and_reset_claims() {
        let dir = std::env::temp_dir().join(format!(
            "projectr-admin-packs-test-{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = project_r_shared::ProjectRConfig::default();
        cfg.storage.database_dir = dir.display().to_string();
        let store = VaultStore::open(&cfg).expect("open store");
        let seeded = store
            .update_account_display_name("discord_dev", "Carmiela Custom")
            .expect("seed dev account");
        let baseline_vbucks = seeded.vbucks;
        let link = DiscordLinkRecord {
            discord_id: "111111111111111111".to_string(),
            account_id: "discord_dev".to_string(),
            username: "carmiela".to_string(),
            global_name: None,
            role: "dev".to_string(),
            is_bot_owner: true,
            display_name: "Carmiela Custom".to_string(),
            linked_at: 1,
            updated_at: 1,
        };
        store.discord_upsert(&link).expect("link discord");
        let pack = packs::find_pack_by_id(packs::CHRISTMAS_PACK_ID).expect("christmas pack");

        let (vault, grant_stanza) =
            perform_grant(&store, "discord_dev", Some(&link), &pack, "test-admin")
                .expect("grant pack");
        assert!(vault.claimed_special_packs.contains_key(&pack.pack_id));
        assert!(vault.profiles["athena"]
            .items
            .contains_key(GIFT_BOX_TEMPLATE));
        assert_eq!(
            vault.vbucks,
            baseline_vbucks - pack.vbucks_price + pack.vbucks_bonus
        );
        assert!(grant_stanza.contains("AdminSpecialPack_Granted"));
        assert!(grant_stanza.contains("<display-name>Carmiela Custom</display-name>"));
        assert!(grant_stanza.contains("to=\"discord_dev@projectr.local\""));
        let grant_gift = vault.profiles["athena"].items[GIFT_BOX_TEMPLATE].clone();
        assert_eq!(
            grant_gift.attributes["packId"].as_str(),
            Some(pack.pack_id.as_str())
        );

        // Duplicate grant is rejected with 409 and does not send a second box.
        let dup = perform_grant(&store, "discord_dev", Some(&link), &pack, "test-admin");
        assert_eq!(dup.unwrap_err().0, StatusCode::CONFLICT);

        let (revoked, revoke_stanza) =
            perform_revoke(&store, "discord_dev", Some(&link), &pack, "test-admin")
                .expect("revoke pack");
        assert!(!revoked.claimed_special_packs.contains_key(&pack.pack_id));
        assert!(!revoked.profiles["athena"]
            .items
            .contains_key(GIFT_BOX_TEMPLATE));
        assert_eq!(revoked.vbucks, baseline_vbucks - pack.vbucks_price);
        assert!(revoke_stanza.contains("AdminSpecialPack_Revoked"));
        assert!(revoke_stanza.contains("<display-name>Carmiela Custom</display-name>"));

        let second = perform_revoke(&store, "discord_dev", Some(&link), &pack, "test-admin");
        assert_eq!(second.unwrap_err().0, StatusCode::CONFLICT);

        // After revoke, the claim lock is reset and grant succeeds again.
        let (regranted, _) = perform_grant(&store, "discord_dev", Some(&link), &pack, "test-admin")
            .expect("re-grant pack");
        assert!(regranted.claimed_special_packs.contains_key(&pack.pack_id));
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
