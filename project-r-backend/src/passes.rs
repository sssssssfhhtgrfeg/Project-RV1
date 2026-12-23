//! Four simultaneous progression passes (Battle Pass, OG Pass, Music Pass,
//! LEGO Pass) plus Gold Bars for NPC vendors. Stored per account in redb.

use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::universe::{PassKind, LOCKER_SLOTS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

/// XP needed per pass tier.
pub const XP_PER_TIER: u64 = 10_000;
/// Maximum tier for every pass track.
pub const MAX_TIER: u32 = 100;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PassTrack {
    pub xp: u64,
    pub level: u32,
    #[serde(default)]
    pub claimed_tiers: Vec<u32>,
}

impl PassTrack {
    pub fn grant_xp(&mut self, xp: u64) {
        self.xp = self.xp.saturating_add(xp);
        self.level = ((self.xp / XP_PER_TIER) as u32 + 1).min(MAX_TIER);
    }

    pub fn claim(&mut self, tier: u32) -> Result<Value, String> {
        if tier == 0 || tier > MAX_TIER {
            return Err(format!("Tier must be between 1 and {MAX_TIER}."));
        }
        if tier > self.level {
            return Err(format!(
                "Tier {tier} is locked. Current level is {}.",
                self.level
            ));
        }
        if self.claimed_tiers.contains(&tier) {
            return Err(format!("Tier {tier} is already claimed."));
        }
        self.claimed_tiers.push(tier);
        self.claimed_tiers.sort_unstable();
        Ok(json!({
            "tier": tier,
            "claimed": true,
            "claimedTiers": self.claimed_tiers,
        }))
    }

    fn view(&self, kind: PassKind) -> Value {
        let xp_into_level = if self.level >= MAX_TIER {
            XP_PER_TIER
        } else {
            self.xp % XP_PER_TIER
        };
        let claimable: Vec<u32> = (1..=self.level)
            .filter(|t| !self.claimed_tiers.contains(t))
            .collect();
        json!({
            "kind": kind.as_str(),
            "displayName": kind.display_name(),
            "level": self.level,
            "maxLevel": MAX_TIER,
            "xp": self.xp,
            "xpPerTier": XP_PER_TIER,
            "xpIntoLevel": xp_into_level,
            "claimableTiers": claimable,
            "claimedTiers": self.claimed_tiers,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PassProgress {
    pub account_id: String,
    pub xp_total: u64,
    pub battle: PassTrack,
    pub og: PassTrack,
    pub music: PassTrack,
    pub lego: PassTrack,
    pub gold_bars: i64,
    pub updated_at: String,
}

impl PassProgress {
    fn new(account_id: &str) -> Self {
        Self {
            account_id: account_id.to_string(),
            xp_total: 0,
            battle: PassTrack::default(),
            og: PassTrack::default(),
            music: PassTrack::default(),
            lego: PassTrack::default(),
            gold_bars: 1_500,
            updated_at: Utc::now().to_rfc3339(),
        }
    }

    /// Grant the same XP to all four passes at once.
    pub fn grant_xp(&mut self, xp: u64) {
        if xp == 0 {
            return;
        }
        self.xp_total = self.xp_total.saturating_add(xp);
        self.battle.grant_xp(xp);
        self.og.grant_xp(xp);
        self.music.grant_xp(xp);
        self.lego.grant_xp(xp);
        self.updated_at = Utc::now().to_rfc3339();
    }

    pub fn track_mut(&mut self, kind: PassKind) -> &mut PassTrack {
        match kind {
            PassKind::Battle => &mut self.battle,
            PassKind::Og => &mut self.og,
            PassKind::Music => &mut self.music,
            PassKind::Lego => &mut self.lego,
        }
    }

    fn track(&self, kind: PassKind) -> &PassTrack {
        match kind {
            PassKind::Battle => &self.battle,
            PassKind::Og => &self.og,
            PassKind::Music => &self.music,
            PassKind::Lego => &self.lego,
        }
    }

    pub fn view(&self) -> Value {
        json!({
            "accountId": self.account_id,
            "xpTotal": self.xp_total,
            "goldBars": self.gold_bars,
            "updatedAt": self.updated_at,
            "tracks": PassKind::all().iter().map(|k| self.track(*k).view(*k)).collect::<Vec<_>>(),
            "lockerSlots": LOCKER_SLOTS,
        })
    }
}

/// Offline sandbox claim: raises the track level/XP to at least `tier` and
/// records the tier as claimed. Used by MCP PurchaseCatalogEntry /
/// ClaimMfaEnabled so tiers can be claimed without grinding XP.
pub fn offline_claim_tier_on(
    progress: &mut PassProgress,
    kind: PassKind,
    tier: u32,
) -> Result<(), String> {
    if tier == 0 || tier > MAX_TIER {
        return Err(format!("Tier must be between 1 and {MAX_TIER}."));
    }
    let track = progress.track_mut(kind);
    if !track.claimed_tiers.contains(&tier) {
        track.claimed_tiers.push(tier);
        track.claimed_tiers.sort_unstable();
    }
    let needed_xp = u64::from(tier.saturating_sub(1)) * XP_PER_TIER;
    if track.xp < needed_xp {
        track.xp = needed_xp;
    }
    track.level = track.level.max(tier).min(MAX_TIER);
    let track_xp = track.xp;
    progress.xp_total = progress.xp_total.max(track_xp);
    progress.updated_at = Utc::now().to_rfc3339();
    Ok(())
}

pub fn track_level(progress: &PassProgress, kind: PassKind) -> u32 {
    progress.track(kind).level
}

pub fn load_passes(state: &AppState, account_id: &str) -> PassProgress {
    if let Ok(Some(raw)) = state.registry.kv_get(KvTable::Passes, account_id) {
        if let Ok(progress) = serde_json::from_str::<PassProgress>(&raw) {
            return progress;
        }
    }
    let progress = PassProgress::new(account_id);
    let _ = save_passes(state, &progress);
    progress
}

pub fn save_passes(state: &AppState, progress: &PassProgress) -> Result<(), String> {
    let raw = serde_json::to_string(progress)
        .map_err(|e| format!("Failed to serialize pass progress: {e}"))?;
    state
        .registry
        .kv_put(KvTable::Passes, &progress.account_id, &raw)
}

/// `GET /api/projectr/passes/:account_id`
pub async fn get_passes(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let progress = load_passes(&state, &account_id);
    (StatusCode::OK, Json(progress.view()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantXpRequest {
    pub xp: u64,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /api/projectr/passes/:account_id/xp`
pub async fn post_pass_xp(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<GrantXpRequest>,
) -> impl IntoResponse {
    if req.xp == 0 || req.xp > 1_000_000 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "XP must be between 1 and 1,000,000.",
        );
    }
    let mut progress = load_passes(&state, &account_id);
    progress.grant_xp(req.xp.min(1_000_000));
    if let Err(e) = save_passes(&state, &progress) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let mut view = progress.view();
    if let Some(obj) = view.as_object_mut() {
        obj.insert("grantedXp".to_string(), json!(req.xp));
        if let Some(reason) = req.reason {
            obj.insert("reason".to_string(), json!(reason));
        }
    }
    (StatusCode::OK, Json(view))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimTierRequest {
    pub pass: String,
    pub tier: u32,
}

/// `POST /api/projectr/passes/:account_id/claim`
pub async fn post_pass_claim(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<ClaimTierRequest>,
) -> impl IntoResponse {
    let Some(kind) = PassKind::parse(&req.pass) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "pass must be one of: battle, og, music, lego.",
        );
    };
    let mut progress = load_passes(&state, &account_id);
    let claim_result = progress.track_mut(kind).claim(req.tier);
    match claim_result {
        Ok(result) => {
            progress.updated_at = Utc::now().to_rfc3339();
            if let Err(e) = save_passes(&state, &progress) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "pass": kind.as_str(),
                    "result": result,
                    "progress": progress.view(),
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoldBarsRequest {
    pub delta: i64,
}

/// `POST /api/projectr/passes/:account_id/gold-bars` — vendor validation/deduction.
pub async fn post_gold_bars(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<GoldBarsRequest>,
) -> impl IntoResponse {
    let mut progress = load_passes(&state, &account_id);
    let next = progress.gold_bars.saturating_add(req.delta);
    if next < 0 {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!(
                "Not enough Gold Bars (balance {}, needed {}).",
                progress.gold_bars,
                req.delta.unsigned_abs()
            ),
        );
    }
    progress.gold_bars = next.min(9_999_999);
    progress.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_passes(&state, &progress) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "goldBars": progress.gold_bars,
            "delta": req.delta,
        })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_advances_all_four_passes_together() {
        let mut p = PassProgress::new("tester");
        p.grant_xp(25_000);
        assert_eq!(p.battle.level, 3);
        assert_eq!(p.og.level, 3);
        assert_eq!(p.music.level, 3);
        assert_eq!(p.lego.level, 3);
        assert_eq!(p.xp_total, 25_000);
    }

    #[test]
    fn tier_claim_requires_level_and_is_one_time() {
        let mut p = PassProgress::new("tester");
        p.grant_xp(20_000); // level 3
        assert!(p.track_mut(PassKind::Battle).claim(4).is_err());
        assert!(p.track_mut(PassKind::Battle).claim(2).is_ok());
        assert!(p.track_mut(PassKind::Battle).claim(2).is_err());
        // Claiming Battle does not claim OG.
        assert!(p.track_mut(PassKind::Og).claim(2).is_ok());
    }
}
