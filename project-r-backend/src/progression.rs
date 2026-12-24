//! Strict Offline Custom Overrides vs. Online Server-Authoritative Progression.
//!
//! Offline overrides live in their own redb table (`offline_profiles`) and are
//! only read by offline sessions. Online progression lives in a separate table
//! (`online_profiles`) and changes only through signed server-authoritative
//! commits such as `POST /api/projectr/match/reward` (HMAC-SHA256) or explicit
//! admin actions. Saving an offline override can never mutate online progress.

use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::{AccountVault, MatchRewardRequest, MatchRewardResponse};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OfflineProfileOverride {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub build_version: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub cosmetic_unlocks: Vec<String>,
    #[serde(default)]
    pub vbucks_override: Option<i64>,
    #[serde(default)]
    pub battle_pass_level_override: Option<u32>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OnlineRewardRecord {
    pub reward_id: String,
    pub mode: String,
    pub xp_earned: u64,
    pub xp_awarded: u64,
    pub vbucks_awarded: i64,
    pub victory_royale: bool,
    pub eliminations: u32,
    pub stw_mission_completed: bool,
    pub creative_minutes: u32,
    #[serde(default)]
    pub hero_xp: u64,
    #[serde(default)]
    pub venture_xp: u64,
    #[serde(default)]
    pub schematics: Vec<String>,
    pub body_sha256: String,
    pub signature: String,
    pub committed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OnlineProfile {
    #[serde(default)]
    pub account_id: String,
    #[serde(default = "default_version")]
    pub build_version: String,
    #[serde(default)]
    pub xp: u64,
    #[serde(default = "default_level")]
    pub battle_pass_level: u32,
    #[serde(default)]
    pub vbucks: i64,
    #[serde(default)]
    pub wins: u64,
    #[serde(default)]
    pub eliminations: u64,
    #[serde(default)]
    pub matches_played: u64,
    #[serde(default)]
    pub stw_missions_completed: u64,
    #[serde(default)]
    pub stw_hero_xp: u64,
    #[serde(default)]
    pub stw_venture_xp: u64,
    #[serde(default)]
    pub creative_minutes: u64,
    #[serde(default)]
    pub reward_ledger: Vec<OnlineRewardRecord>,
    #[serde(default)]
    pub updated_at: String,
}

fn default_version() -> String {
    "44.10".to_string()
}

fn default_level() -> u32 {
    1
}

pub fn valid_account_id(account_id: &str) -> bool {
    !account_id.is_empty()
        && account_id.len() <= 64
        && account_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

fn offline_key(account_id: &str) -> String {
    format!("offline:{account_id}")
}

fn online_key(account_id: &str) -> String {
    format!("online:{account_id}")
}

pub fn load_offline_override(
    state: &AppState,
    account_id: &str,
) -> Result<Option<OfflineProfileOverride>, String> {
    let Some(raw) = state
        .registry
        .kv_get(KvTable::OfflineProfiles, &offline_key(account_id))?
    else {
        return Ok(None);
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|e| format!("Corrupt offline profile override for {account_id}: {e}"))
}

pub fn save_offline_override(
    state: &AppState,
    account_id: &str,
    input: OfflineOverrideInput,
    actor: &str,
) -> Result<OfflineProfileOverride, String> {
    if !valid_account_id(account_id) {
        return Err("Invalid accountId.".to_string());
    }
    let now = Utc::now().to_rfc3339();
    let record = OfflineProfileOverride {
        account_id: account_id.to_string(),
        display_name: input.display_name,
        build_version: input.build_version,
        playlist_id: input.playlist_id,
        cosmetic_unlocks: input.cosmetic_unlocks.unwrap_or_default(),
        vbucks_override: input.vbucks_override,
        battle_pass_level_override: input.battle_pass_level_override,
        notes: input.notes.unwrap_or_default(),
        updated_at: now,
        updated_by: actor.to_string(),
    };
    let raw = serde_json::to_string(&record).map_err(|e| e.to_string())?;
    state
        .registry
        .kv_put(KvTable::OfflineProfiles, &offline_key(account_id), &raw)?;
    Ok(record)
}

pub fn load_online_profile(
    state: &AppState,
    account_id: &str,
) -> Result<Option<OnlineProfile>, String> {
    let Some(raw) = state
        .registry
        .kv_get(KvTable::OnlineProfiles, &online_key(account_id))?
    else {
        return Ok(None);
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|e| format!("Corrupt online profile for {account_id}: {e}"))
}

/// Build the online profile from a committed vault snapshot when no separate
/// online record exists yet.
pub fn online_profile_from_vault(vault: &AccountVault) -> OnlineProfile {
    OnlineProfile {
        account_id: vault.account_id.clone(),
        build_version: default_version(),
        xp: vault.xp,
        battle_pass_level: vault.battle_pass_level,
        vbucks: vault.vbucks,
        wins: 0,
        eliminations: 0,
        matches_played: 0,
        stw_missions_completed: 0,
        stw_hero_xp: vault.stw_hero_xp,
        stw_venture_xp: vault.stw_venture_xp,
        creative_minutes: 0,
        reward_ledger: Vec::new(),
        updated_at: Utc::now().to_rfc3339(),
    }
}

/// Append a server-authoritative reward commit to the online profile. This is
/// called only after the reward request passed HMAC verification.
#[allow(clippy::too_many_arguments)]
pub fn record_online_reward(
    state: &AppState,
    account_id: &str,
    req: &MatchRewardRequest,
    reward: &MatchRewardResponse,
    vault_after: &AccountVault,
    xp_gained: u64,
    body_sha256: String,
    signature: String,
) -> Result<OnlineProfile, String> {
    let mode = format!("{:?}", req.mode);
    let xp_awarded = xp_gained;
    let is_stw = mode.contains("SaveTheWorld");
    let is_creative = mode.contains("Creative");
    let mut updated_profile: Option<OnlineProfile> = None;
    state.registry.kv_update(
        KvTable::OnlineProfiles,
        &online_key(account_id),
        |existing_raw| {
            let mut profile = match existing_raw {
                Some(raw) => serde_json::from_str::<OnlineProfile>(raw)
                    .map_err(|e| format!("Corrupt online profile for {account_id}: {e}"))?,
                None => online_profile_from_vault(vault_after),
            };
            profile.account_id = account_id.to_string();
            profile.xp = vault_after.xp;
            profile.battle_pass_level = vault_after.battle_pass_level;
            profile.vbucks = reward.new_vbucks_balance;
            profile.stw_hero_xp = vault_after.stw_hero_xp;
            profile.stw_venture_xp = vault_after.stw_venture_xp;
            profile.matches_played = profile.matches_played.saturating_add(1);
            profile.eliminations = profile.eliminations.saturating_add(req.eliminations as u64);
            if req.victory_royale {
                profile.wins = profile.wins.saturating_add(1);
            }
            if is_stw && req.stw_mission_completed {
                profile.stw_missions_completed = profile.stw_missions_completed.saturating_add(1);
            }
            if is_creative && req.creative_minutes > 0 {
                profile.creative_minutes = profile
                    .creative_minutes
                    .saturating_add(req.creative_minutes as u64);
            }
            profile.updated_at = Utc::now().to_rfc3339();
            profile.reward_ledger.push(OnlineRewardRecord {
                reward_id: uuid::Uuid::new_v4().to_string(),
                mode: mode.clone(),
                xp_earned: req.xp_earned.unwrap_or(0),
                xp_awarded,
                vbucks_awarded: reward.vbucks_awarded,
                victory_royale: req.victory_royale,
                eliminations: req.eliminations,
                stw_mission_completed: req.stw_mission_completed,
                creative_minutes: req.creative_minutes,
                hero_xp: req.hero_xp.unwrap_or(0),
                venture_xp: req.venture_xp.unwrap_or(0),
                schematics: req.schematics.clone(),
                body_sha256: body_sha256.clone(),
                signature: signature.clone(),
                committed_at: profile.updated_at.clone(),
            });
            if profile.reward_ledger.len() > 500 {
                let drain = profile.reward_ledger.len() - 500;
                profile.reward_ledger.drain(0..drain);
            }
            let raw = serde_json::to_string(&profile).map_err(|e| e.to_string())?;
            updated_profile = Some(profile);
            Ok(raw)
        },
    )?;
    updated_profile.ok_or_else(|| "online profile update did not produce a profile".to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineOverrideInput {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub build_version: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub cosmetic_unlocks: Option<Vec<String>>,
    #[serde(default)]
    pub vbucks_override: Option<i64>,
    #[serde(default)]
    pub battle_pass_level_override: Option<u32>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// `GET /api/admin/progression/:account_id` — admin protected.
pub async fn get_profiles(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !valid_account_id(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    let offline = match load_offline_override(&state, &account_id) {
        Ok(v) => v,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let online = match load_online_profile(&state, &account_id) {
        Ok(Some(p)) => Some(p),
        Ok(None) => state
            .store
            .get_or_create_account(&account_id, "ProjectRUser")
            .ok()
            .map(|vault| online_profile_from_vault(&vault)),
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "offlineProfile": offline,
            "onlineProfile": online,
            "separation": {
                "offlineOverridesNeverTouchOnline": true,
                "onlineWrites": "HMAC-SHA256 signed /api/projectr/match/reward only",
            },
        })),
    )
        .into_response()
}

/// `PUT /api/admin/progression/:account_id/offline` — admin protected.
/// Writes only the offline override table; online progression is untouched.
pub async fn put_offline_override(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(input): Json<OfflineOverrideInput>,
) -> impl IntoResponse {
    if !valid_account_id(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    if let Some(level) = input.battle_pass_level_override {
        if !(1..=200).contains(&level) {
            return api_error(
                StatusCode::BAD_REQUEST,
                "battlePassLevelOverride must be 1-200.",
            )
            .into_response();
        }
    }
    if input
        .cosmetic_unlocks
        .as_ref()
        .map(|items| items.len() > 5000 || items.iter().any(|t| t.len() > 128))
        .unwrap_or(false)
    {
        return api_error(StatusCode::BAD_REQUEST, "cosmeticUnlocks is too large.").into_response();
    }
    let online_before = load_online_profile(&state, &account_id).ok().flatten();
    match save_offline_override(&state, &account_id, input, "admin") {
        Ok(record) => {
            let online_after = load_online_profile(&state, &account_id).ok().flatten();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "accountId": account_id,
                    "offlineProfile": record,
                    "onlineProfile": online_after,
                    "onlineUnchanged": online_before == online_after,
                })),
            )
                .into_response()
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// `DELETE /api/admin/progression/:account_id/offline` — admin protected.
pub async fn delete_offline_override(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !valid_account_id(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    match state
        .registry
        .kv_delete(KvTable::OfflineProfiles, &offline_key(&account_id))
    {
        Ok(removed) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "removed": removed, "accountId": account_id })),
        )
            .into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// Response helper used by admin tooling.
#[allow(dead_code)]
pub fn separation_summary() -> Value {
    json!({
        "offlineTable": "offline_profiles",
        "onlineTable": "online_profiles",
        "offlineOverridesNeverTouchOnline": true,
        "onlineCommit": "POST /api/projectr/match/reward with HMAC-SHA256 x-projectr-signature",
    })
}
