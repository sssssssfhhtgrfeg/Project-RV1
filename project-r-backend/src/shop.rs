//! Automated daily Item Shop rotation (local 8 PM / configurable hour) and
//! daily/weekly quest progression persisted in redb (universe registry + account vaults).

use crate::registry::KvTable;
use crate::{api_error, shop_ai, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use project_r_shared::{
    AccountVault, ProjectRConfig, QuestCategory, QuestProgress, ShopAiCatalog, ShopAiEntry,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

const META_LAST: &str = "shop_last_rotation_utc";
const META_NEXT: &str = "shop_next_rotation_utc";
const META_COUNT: &str = "shop_rotation_count";
const META_MANIFEST_NONCE: &str = "shop_manifest_manual_nonce";
const META_MANIFEST_NONCE_SLOT: &str = "shop_manifest_manual_nonce_slot";
const STOREFRONT_CATALOG_KEY: &str = "storefront_catalog";
const STOREFRONT_CUSTOM_NAME_KEY: &str = "storefront_custom_name";

/// Default local hour for automatic shop rotation: 20 = 8 PM.
#[allow(dead_code)]
pub const DEFAULT_ROTATION_HOUR: u32 = 20;

/// Seven-day exclusivity for FNCS Champion / Monthly Cup bundles before they
/// rotate into the Item Shop for V-Bucks.
#[allow(dead_code)]
pub const COMPETITIVE_SHOP_EXCLUSIVITY_SECONDS: i64 =
    crate::fncs::FNCS_EXCLUSIVITY_SECONDS;

/// Delayed competitive bundle offers unlocked for `now`/`build` after their
/// 7-day exclusivity window. Axe/Blade of Champions templates are stripped and
/// never enter the shop.
pub fn delayed_competitive_offers(now: DateTime<Utc>, build: &str) -> Vec<ShopAiEntry> {
    crate::fncs::delayed_shop_entries(now, build)
}

/// Inject eligible delayed FNCS Champion and Monthly Cup bundles into a shop
/// catalog with dynamic bundle discounting.
pub fn apply_delayed_competitive_drops(
    catalog: &mut ShopAiCatalog,
    now: DateTime<Utc>,
    build: &str,
) {
    crate::fncs::inject_shop_entries(catalog, delayed_competitive_offers(now, build));
}

/// True only for permanently champion-exclusive items (Axe/Blade of Champions).
#[allow(dead_code)]
pub fn is_permanently_champion_exclusive(template_id: &str) -> bool {
    crate::cosmetics_sync::is_permanent_exclusive_template(template_id)
}

/// (slug, title, target, xp reward, vbucks reward)
const DAILY_QUESTS: &[(&str, &str, u32, u32, i64)] = &[
    ("play_match", "Play 3 matches", 3, 10_000, 0),
    ("eliminations", "Eliminate 10 opponents", 10, 10_000, 0),
    ("creative", "Spend 15 minutes in Creative", 15, 10_000, 0),
    (
        "stw_mission",
        "Complete a Save the World mission",
        1,
        10_000,
        0,
    ),
];

const WEEKLY_QUESTS: &[(&str, &str, u32, u32, i64)] = &[
    ("play_match", "Play 25 matches this week", 25, 35_000, 0),
    (
        "eliminations",
        "Eliminate 75 opponents this week",
        75,
        35_000,
        0,
    ),
    ("victory", "Win 5 matches this week", 5, 50_000, 0),
    (
        "creative",
        "Spend 120 minutes in Creative this week",
        120,
        35_000,
        0,
    ),
    (
        "stw_mission",
        "Complete 10 Save the World missions this week",
        10,
        35_000,
        0,
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationReport {
    pub rotation_id: String,
    pub rotated_at: String,
    pub next_rotation_utc: String,
    pub accounts_seeded: usize,
    pub daily_quests: usize,
    pub weekly_quests: usize,
    pub forced: bool,
}

/// Next 00:00 UTC boundary strictly after `now` (daily quest reset).
pub fn next_utc_midnight(now: DateTime<Utc>) -> DateTime<Utc> {
    let tomorrow = now.date_naive() + Duration::days(1);
    let naive = tomorrow.and_hms_opt(0, 0, 0).expect("valid midnight");
    Utc.from_utc_datetime(&naive)
}

fn configured_rotation_hour(config: &ProjectRConfig) -> u32 {
    config.shop_ai.rotation_hour.min(23)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopSlot {
    pub slot_key: String,
    pub rotation_hour_local: u32,
    pub opens_at_utc: DateTime<Utc>,
    pub next_rotation_utc: DateTime<Utc>,
}

fn local_boundary<Tz: TimeZone>(tz: &Tz, date: NaiveDate, hour: u32) -> Option<DateTime<Tz>>
where
    Tz::Offset: std::fmt::Display,
{
    let naive = date.and_hms_opt(hour.min(23), 0, 0)?;
    if let Some(exact) = tz.from_local_datetime(&naive).earliest() {
        return Some(exact);
    }
    // DST spring-forward gap: resolve to the first valid local instant after
    // the gap instead of returning a boundary that moves on every call.
    let mut shifted = naive;
    for _ in 0..3 {
        shifted += Duration::hours(1);
        if let Some(exact) = tz.from_local_datetime(&shifted).earliest() {
            return Some(exact);
        }
    }
    None
}

/// Automatic shop slot in a given timezone: the shop opens at `rotation_hour`
/// local time and stays active until the same hour the next day.
pub fn shop_slot_in_timezone<Tz: TimeZone>(now_utc: DateTime<Utc>, hour: u32, tz: &Tz) -> ShopSlot
where
    Tz::Offset: std::fmt::Display,
{
    let hour = hour.min(23);
    let local_now = now_utc.with_timezone(tz);
    let today = local_now.date_naive();
    let tomorrow = today + Duration::days(1);
    let yesterday = today - Duration::days(1);
    let (shop_date, opens_at, next_at) = match local_boundary(tz, today, hour) {
        Some(start) if local_now >= start => {
            let next = local_boundary(tz, tomorrow, hour)
                .unwrap_or_else(|| start.clone() + Duration::hours(24));
            (today, start, next)
        }
        Some(start) => {
            let prev = local_boundary(tz, yesterday, hour)
                .unwrap_or_else(|| start.clone() - Duration::hours(24));
            (yesterday, prev, start)
        }
        None => {
            // Unresolvable boundary (should not happen with the gap fallback):
            // anchor to local midnight so the slot stays stable for the day.
            let fallback = tz
                .from_local_datetime(&today.and_hms_opt(0, 0, 0).expect("valid midnight"))
                .earliest()
                .unwrap_or_else(|| local_now.clone());
            (today, fallback.clone(), fallback + Duration::hours(24))
        }
    };
    ShopSlot {
        slot_key: shop_date.format("%Y-%m-%d").to_string(),
        rotation_hour_local: hour,
        opens_at_utc: opens_at.with_timezone(&Utc),
        next_rotation_utc: next_at.with_timezone(&Utc),
    }
}

/// Shop slot with a fixed UTC offset (used by tests and callers with a known offset).
#[allow(dead_code)]
pub fn shop_slot_with_offset(now_utc: DateTime<Utc>, hour: u32, offset_seconds: i32) -> ShopSlot {
    let tz = chrono::FixedOffset::east_opt(offset_seconds)
        .unwrap_or_else(|| chrono::FixedOffset::east_opt(0).expect("valid UTC offset"));
    shop_slot_in_timezone(now_utc, hour, &tz)
}

/// Canonical shop slot anchored to 01:00:00 UTC (8:00 PM EST). The legacy
/// `hour` argument is ignored so every caller flips at the exact same reset.
pub fn shop_slot(now_utc: DateTime<Utc>, _hour: u32) -> ShopSlot {
    let slot = crate::shop_engine::shop_slot_utc(now_utc);
    ShopSlot {
        slot_key: slot.slot_key,
        rotation_hour_local: 1,
        opens_at_utc: slot.opens_at_utc,
        next_rotation_utc: slot.expires_at_utc,
    }
}

fn day_seed(now: DateTime<Utc>) -> String {
    now.format("%Y-%m-%d").to_string()
}

fn week_seed(now: DateTime<Utc>) -> String {
    format!("{}-W{:02}", now.iso_week().year(), now.iso_week().week())
}

/// Ensure the vault has today's daily quests and this ISO week's weekly quests.
/// Old daily quests are dropped at the UTC day boundary; weekly quests roll
/// over on Monday 00:00 UTC. Returns true when the quest list changed.
pub fn ensure_quests(vault: &mut AccountVault, now: DateTime<Utc>) -> bool {
    let mut changed = false;
    let day = day_seed(now);
    let week = week_seed(now);
    let daily_prefix = format!("daily_{day}_");
    let weekly_prefix = format!("weekly_{week}_");

    let has_current_daily = vault
        .quests
        .iter()
        .any(|q| q.category == QuestCategory::Daily && q.quest_id.starts_with(&daily_prefix));
    if !has_current_daily {
        vault.quests.retain(|q| q.category != QuestCategory::Daily);
        for (slug, title, target, xp, vb) in DAILY_QUESTS {
            vault.quests.push(QuestProgress {
                quest_id: format!("{daily_prefix}{slug}"),
                category: QuestCategory::Daily,
                title: (*title).to_string(),
                current: 0,
                target: *target,
                xp_reward: *xp,
                vbucks_reward: *vb,
                completed: false,
            });
        }
        changed = true;
    }

    let has_current_weekly = vault
        .quests
        .iter()
        .any(|q| q.category == QuestCategory::Weekly && q.quest_id.starts_with(&weekly_prefix));
    if !has_current_weekly {
        vault.quests.retain(|q| q.category != QuestCategory::Weekly);
        for (slug, title, target, xp, vb) in WEEKLY_QUESTS {
            vault.quests.push(QuestProgress {
                quest_id: format!("{weekly_prefix}{slug}"),
                category: QuestCategory::Weekly,
                title: (*title).to_string(),
                current: 0,
                target: *target,
                xp_reward: *xp,
                vbucks_reward: *vb,
                completed: false,
            });
        }
        changed = true;
    }
    changed
}

fn apply_progress(quest: &mut QuestProgress, amount: u32) -> bool {
    if quest.completed || amount == 0 {
        return false;
    }
    quest.current = quest.current.saturating_add(amount).min(quest.target);
    if quest.current >= quest.target {
        quest.completed = true;
        return true;
    }
    false
}

fn grant_rewards(vault: &mut AccountVault, done: Vec<(String, u32, i64)>) -> Vec<String> {
    let mut ids = Vec::with_capacity(done.len());
    for (id, xp, vb) in done {
        vault.xp = vault.xp.saturating_add(u64::from(xp));
        vault.vbucks = vault.vbucks.saturating_add(vb);
        ids.push(id);
    }
    ids
}

/// Advance daily/weekly quests from a finished match or mode session.
pub fn progress_match_quests(
    vault: &mut AccountVault,
    now: DateTime<Utc>,
    eliminations: u32,
    victory: bool,
    creative_minutes: u32,
    stw_mission_completed: bool,
) -> Vec<String> {
    ensure_quests(vault, now);
    let mut done: Vec<(String, u32, i64)> = Vec::new();
    for quest in vault.quests.iter_mut() {
        if quest.completed
            || !(quest.category == QuestCategory::Daily || quest.category == QuestCategory::Weekly)
        {
            continue;
        }
        let qid = quest.quest_id.clone();
        let amount = if qid.ends_with("_play_match") {
            1
        } else if qid.ends_with("_eliminations") {
            eliminations
        } else if qid.ends_with("_victory") {
            u32::from(victory)
        } else if qid.ends_with("_creative") {
            creative_minutes
        } else if qid.ends_with("_stw_mission") {
            u32::from(stw_mission_completed)
        } else {
            0
        };
        if apply_progress(quest, amount) {
            done.push((qid, quest.xp_reward, quest.vbucks_reward));
        }
    }
    grant_rewards(vault, done)
}

/// Direct admin/API quest progress by quest id (or suffix match).
pub fn progress_quest_by_id(
    vault: &mut AccountVault,
    now: DateTime<Utc>,
    quest_id: &str,
    amount: u32,
) -> Option<bool> {
    ensure_quests(vault, now);
    let mut done: Vec<(String, u32, i64)> = Vec::new();
    let mut found = false;
    for quest in vault.quests.iter_mut() {
        if quest.quest_id == quest_id || quest.quest_id.ends_with(&format!("_{quest_id}")) {
            found = true;
            if apply_progress(quest, amount) {
                done.push((quest.quest_id.clone(), quest.xp_reward, quest.vbucks_reward));
            }
        }
    }
    if found {
        let completed = grant_rewards(vault, done);
        Some(!completed.is_empty())
    } else {
        None
    }
}

fn meta_get(state: &AppState, key: &str) -> Option<String> {
    state
        .registry
        .kv_get(KvTable::RuntimeMeta, key)
        .ok()
        .flatten()
}

fn rotation_count(state: &AppState) -> u64 {
    meta_get(state, META_COUNT)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// Manual rotation counter for the manifest/custom storefront in the current
/// shop slot. It resets automatically when the 8 PM slot changes.
pub fn manifest_manual_nonce(state: &AppState, slot_key: &str) -> u64 {
    if meta_get(state, META_MANIFEST_NONCE_SLOT).as_deref() != Some(slot_key) {
        return 0;
    }
    meta_get(state, META_MANIFEST_NONCE)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// Increment the manual rotation counter. Callers must hold the storefront
/// lock (`AppState::storefront_lock`) so concurrent rotates cannot read the
/// same counter or interleave with custom-shop writes.
pub fn bump_manifest_manual_nonce(state: &AppState, slot_key: &str) -> Result<u64, String> {
    let next = manifest_manual_nonce(state, slot_key).saturating_add(1);
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_MANIFEST_NONCE_SLOT, slot_key)?;
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_MANIFEST_NONCE, &next.to_string())?;
    Ok(next)
}

pub fn reset_manifest_manual_nonce(state: &AppState) -> Result<(), String> {
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_MANIFEST_NONCE_SLOT, "")?;
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_MANIFEST_NONCE, "0")?;
    Ok(())
}

/// Rotate the Item Shop and reseed quests for every account at `now`.
/// The rotation slot is the local 8 PM (configurable) shop day.
pub fn rotate_shop(
    state: &AppState,
    now: DateTime<Utc>,
    forced: bool,
) -> Result<RotationReport, String> {
    let vault = state
        .store
        .get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")?;
    let hour = configured_rotation_hour(&state.config);
    let slot = shop_slot(now, hour);
    let count = rotation_count(state).saturating_add(1);
    let mut catalog = shop_ai::generate_shop_rotation_at(
        &state.config,
        &vault,
        now,
        &slot.slot_key,
        count,
        slot.next_rotation_utc,
    );
    catalog.rotation_id = format!("shopai_{}_r{}", slot.slot_key, count);
    catalog.generated_at = now;
    catalog.expires_at = slot.next_rotation_utc;
    let build = state.config.project.build_version.clone();
    apply_delayed_competitive_drops(&mut catalog, now, &build);
    crate::fncs::inject_shop_entries(
        &mut catalog,
        crate::fncs::db_delayed_shop_entries(state.store.db(), now, &build),
    );
    crate::tournaments::inject_cup_shop_entries(&mut catalog, state.store.db(), now, &build);
    state.store.save_shop_catalog(&catalog)?;

    let mut seeded = 0usize;
    for account_id in state.store.list_account_ids().unwrap_or_default() {
        let result = state.store.mutate_account(&account_id, |v| {
            ensure_quests(v, now);
            Ok(())
        });
        if result.is_ok() {
            seeded += 1;
        }
    }
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_LAST, &now.to_rfc3339())?;
    state.registry.kv_put(
        KvTable::RuntimeMeta,
        META_NEXT,
        &slot.next_rotation_utc.to_rfc3339(),
    )?;
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, META_COUNT, &count.to_string())?;
    Ok(RotationReport {
        rotation_id: catalog.rotation_id,
        rotated_at: now.to_rfc3339(),
        next_rotation_utc: slot.next_rotation_utc.to_rfc3339(),
        accounts_seeded: seeded,
        daily_quests: DAILY_QUESTS.len(),
        weekly_quests: WEEKLY_QUESTS.len(),
        forced,
    })
}

/// Called by the scheduler and on startup. Rotates when the next local shop
/// boundary has passed, or when the current slot opened after the last rotation.
pub fn scheduler_tick(
    state: &AppState,
    now: DateTime<Utc>,
) -> Result<Option<RotationReport>, String> {
    // Pre-generate the next shop 5 seconds before 01:00 UTC and push the XMPP
    // catalog_outdated stanza so clients refresh live at 8:00 PM EST.
    if crate::shop_engine::pregeneration_window_open(now) {
        if let Err(err) = crate::pregenerate_next_procedural_shop(state, now) {
            tracing::warn!("[ProjectR-Shop] Pre-generation failed: {err}");
        }
    }
    let hour = configured_rotation_hour(&state.config);
    let slot = shop_slot(now, hour);
    let stored_next = meta_get(state, META_NEXT)
        .and_then(|raw| DateTime::parse_from_rfc3339(&raw).ok())
        .map(|d| d.with_timezone(&Utc));
    let last = meta_get(state, META_LAST)
        .and_then(|raw| DateTime::parse_from_rfc3339(&raw).ok())
        .map(|d| d.with_timezone(&Utc));
    let due = match stored_next {
        Some(next) => {
            now >= next
                || last
                    .map(|last_at| last_at < slot.opens_at_utc)
                    .unwrap_or(true)
        }
        None => true,
    };
    if due {
        rotate_shop(state, now, false).map(Some)
    } else {
        Ok(None)
    }
}

pub fn status(state: &AppState) -> Value {
    let pool_catalog = state.store.load_shop_catalog().ok().flatten();
    let storefront = state
        .store
        .state_get(STOREFRONT_CATALOG_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<project_r_shared::ShopAiCatalog>(v).ok());
    let custom_mode = storefront
        .as_ref()
        .map(|c| c.rotation_id.starts_with("custom_"))
        .unwrap_or(false);
    let custom_name = if custom_mode {
        state
            .store
            .state_get(STOREFRONT_CUSTOM_NAME_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(ToString::to_string))
    } else {
        None
    };
    let now = Utc::now();
    let hour = configured_rotation_hour(&state.config);
    let slot = shop_slot(now, hour);
    let next = slot.next_rotation_utc;
    let offer_count = storefront
        .as_ref()
        .map(|c| c.featured.len() + c.daily.len() + c.curated_bundles.len());
    json!({
        "lastRotationUtc": meta_get(state, META_LAST),
        "nextRotationUtc": next.to_rfc3339(),
        "rotationCount": rotation_count(state),
        "secondsUntilRotation": (next - now).num_seconds().max(0),
        "rotationHourLocal": hour,
        "resetHourUtc": crate::shop_engine::SHOP_RESET_UTC_HOUR,
        "resetLocalTime": "8:00 PM EST",
        "resetTimezone": "UTC",
        "slotKey": slot.slot_key,
        "opensAtUtc": slot.opens_at_utc.to_rfc3339(),
        "mode": if custom_mode { "custom" } else { "auto" },
        "customShop": custom_mode,
        "customName": custom_name,
        "rotationId": pool_catalog.as_ref().map(|c| c.rotation_id.clone()),
        "offerCount": pool_catalog.as_ref().map(|c| c.featured.len() + c.daily.len() + c.curated_bundles.len()).unwrap_or(0),
        "storefrontRotationId": storefront.as_ref().map(|c| c.rotation_id.clone()),
        "storefrontOfferCount": offer_count,
        "expiresAt": storefront.as_ref().map(|c| c.expires_at.to_rfc3339()),
        "dailyQuests": DAILY_QUESTS.len(),
        "weeklyQuests": WEEKLY_QUESTS.len(),
        "questResetUtc": next_utc_midnight(now).to_rfc3339(),
    })
}

/// Start the background scheduler loop (checks every 15 seconds against the
/// local 8 PM / configured rotation boundary).
pub fn spawn_scheduler(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Startup pass: rotate immediately if the stored boundary already passed.
        match scheduler_tick(&state, Utc::now()) {
            Ok(Some(report)) => tracing::info!(
                "[ProjectR-Shop] Startup rotation {} ({} accounts seeded), next {}",
                report.rotation_id,
                report.accounts_seeded,
                report.next_rotation_utc
            ),
            Ok(None) => {}
            Err(err) => tracing::warn!("[ProjectR-Shop] Startup rotation failed: {err}"),
        }
        // 1-second ticks guarantee the 5-second pre-generation window before
        // 01:00 UTC is never skipped.
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match scheduler_tick(&state, Utc::now()) {
                Ok(Some(report)) => tracing::info!(
                    "[ProjectR-Shop] Scheduled rotation {} complete, next {}",
                    report.rotation_id,
                    report.next_rotation_utc
                ),
                Ok(None) => {}
                Err(err) => tracing::warn!("[ProjectR-Shop] scheduled rotation failed: {err}"),
            }
        }
    })
}

// ---------------------------------------------------------------------------
// HTTP handlers
// ---------------------------------------------------------------------------

/// `GET /api/projectr/shop/rotation/status`
pub async fn get_rotation_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(status(&state))
}

/// `POST /api/projectr/shop/rotation/tick` — admin; rotates if due unless `{"force":true}`.
pub async fn post_rotation_tick(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let force = payload
        .get("force")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let now = payload
        .get("at")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(Utc::now);
    let result = if force {
        rotate_shop(&state, now, true).map(Some)
    } else {
        scheduler_tick(&state, now)
    };
    match result {
        Ok(Some(report)) => (
            StatusCode::OK,
            Json(json!({ "rotated": true, "report": report, "status": status(&state) })),
        )
            .into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(json!({ "rotated": false, "status": status(&state) })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `GET /api/projectr/quests/:account_id`
pub async fn get_quests(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let now = Utc::now();
    match state
        .store
        .mutate_account_changed(&account_id, |vault| Ok(ensure_quests(vault, now)))
    {
        Ok(vault) => {
            let completed = vault.quests.iter().filter(|q| q.completed).count();
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": vault.account_id,
                    "quests": vault.quests,
                    "completed": completed,
                    "total": vault.quests.len(),
                    "daySeed": day_seed(now),
                    "weekSeed": week_seed(now),
                    "xp": vault.xp,
                    "vbucks": vault.vbucks,
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestProgressRequest {
    #[serde(default)]
    pub quest_id: Option<String>,
    #[serde(default)]
    pub amount: u32,
    #[serde(default)]
    pub eliminations: u32,
    #[serde(default)]
    pub victory: bool,
    #[serde(default)]
    pub creative_minutes: u32,
    #[serde(default)]
    pub stw_mission_completed: bool,
}

/// `POST /api/projectr/quests/:account_id/progress`
pub async fn post_quest_progress(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<QuestProgressRequest>,
) -> impl IntoResponse {
    let now = Utc::now();
    let mut completed: Vec<String> = Vec::new();
    let mut direct_result: Option<bool> = None;
    let result = state.store.mutate_account(&account_id, |vault| {
        if let Some(qid) = &req.quest_id {
            direct_result = progress_quest_by_id(vault, now, qid, req.amount.max(1));
        } else {
            completed = progress_match_quests(
                vault,
                now,
                req.eliminations,
                req.victory,
                req.creative_minutes,
                req.stw_mission_completed,
            );
        }
        Ok(())
    });
    match result {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "accountId": vault.account_id,
                "quests": vault.quests,
                "completedNow": completed,
                "directApplied": direct_result,
                "xp": vault.xp,
                "vbucks": vault.vbucks,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vault() -> AccountVault {
        let mut v = crate::catalog::build_default_vault(
            "q1",
            "q1",
            project_r_shared::ProgressionMode::UnlockAll,
            0,
            0,
        );
        v.quests = Vec::new();
        v
    }

    #[test]
    fn next_midnight_is_utc_zero_hundred() {
        let now = Utc.with_ymd_and_hms(2026, 12, 23, 15, 30, 0).unwrap();
        let next = next_utc_midnight(now);
        assert_eq!(next.to_rfc3339(), "2026-12-24T00:00:00+00:00");
        let exact = Utc.with_ymd_and_hms(2026, 12, 24, 0, 0, 0).unwrap();
        assert_eq!(
            next_utc_midnight(exact).to_rfc3339(),
            "2026-12-25T00:00:00+00:00"
        );
    }

    #[test]
    fn shop_changes_at_configured_local_hour() {
        let utc = chrono::FixedOffset::east_opt(0).unwrap();
        let before = shop_slot_in_timezone(
            Utc.with_ymd_and_hms(2026, 12, 23, 19, 59, 59).unwrap(),
            20,
            &utc,
        );
        assert_eq!(before.slot_key, "2026-12-22");
        assert_eq!(
            before.opens_at_utc.to_rfc3339(),
            "2026-12-22T20:00:00+00:00"
        );
        assert_eq!(
            before.next_rotation_utc.to_rfc3339(),
            "2026-12-23T20:00:00+00:00"
        );

        let at_boundary = shop_slot_in_timezone(
            Utc.with_ymd_and_hms(2026, 12, 23, 20, 0, 0).unwrap(),
            20,
            &utc,
        );
        assert_eq!(at_boundary.slot_key, "2026-12-23");
        assert_eq!(
            at_boundary.opens_at_utc.to_rfc3339(),
            "2026-12-23T20:00:00+00:00"
        );
        assert_eq!(
            at_boundary.next_rotation_utc.to_rfc3339(),
            "2026-12-24T20:00:00+00:00"
        );

        // UTC+2: 20:00 local is 18:00 UTC.
        let offset = shop_slot_with_offset(
            Utc.with_ymd_and_hms(2026, 12, 23, 18, 30, 0).unwrap(),
            20,
            2 * 3600,
        );
        assert_eq!(offset.slot_key, "2026-12-23");
        assert_eq!(
            offset.next_rotation_utc.to_rfc3339(),
            "2026-12-24T18:00:00+00:00"
        );
        assert_eq!(DEFAULT_ROTATION_HOUR, 20);
    }

    #[test]
    fn daily_and_weekly_quests_roll_over_and_progress() {
        let mut vault = test_vault();
        let day1 = Utc.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap();
        assert!(ensure_quests(&mut vault, day1));
        assert!(!ensure_quests(&mut vault, day1));
        let daily1 = vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Daily)
            .count();
        let weekly1 = vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Weekly)
            .count();
        assert_eq!(daily1, DAILY_QUESTS.len());
        assert_eq!(weekly1, WEEKLY_QUESTS.len());

        // Complete one daily + advance weekly with a victory and 10 eliminations.
        let completed = progress_match_quests(&mut vault, day1, 10, true, 15, false);
        assert!(completed.iter().any(|id| id.ends_with("_eliminations")));
        assert!(completed.iter().any(|id| id.ends_with("_creative")));
        assert!(!completed.iter().any(|id| id.ends_with("_play_match")));
        assert!(vault.xp >= 20_000);
        // Matching the same match again does not double-award finished quests.
        let repeat = progress_match_quests(&mut vault, day1, 10, true, 15, false);
        assert!(repeat.is_empty(), "{repeat:?}");

        // Next UTC day: daily quests roll over, weekly quests keep progress.
        let day2 = Utc.with_ymd_and_hms(2026, 12, 24, 0, 0, 5).unwrap();
        let weekly_before: Vec<(String, u32)> = vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Weekly)
            .map(|q| (q.quest_id.clone(), q.current))
            .collect();
        assert!(ensure_quests(&mut vault, day2));
        let daily_ids: Vec<&str> = vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Daily)
            .map(|q| q.quest_id.as_str())
            .collect();
        assert!(daily_ids
            .iter()
            .all(|id| id.starts_with("daily_2026-12-24_")));
        let weekly_after: Vec<(String, u32)> = vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Weekly)
            .map(|q| (q.quest_id.clone(), q.current))
            .collect();
        assert_eq!(weekly_before, weekly_after);

        // Next ISO week rolls weekly quests over.
        let next_week = Utc.with_ymd_and_hms(2026, 12, 28, 0, 0, 1).unwrap();
        assert!(ensure_quests(&mut vault, next_week));
        let week_id = week_seed(next_week);
        assert!(vault
            .quests
            .iter()
            .filter(|q| q.category == QuestCategory::Weekly)
            .all(|q| q.quest_id.starts_with(&format!("weekly_{week_id}_")) && q.current == 0));
    }

    #[test]
    fn direct_quest_progress_by_id() {
        let mut vault = test_vault();
        let day = Utc.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap();
        assert_eq!(
            progress_quest_by_id(&mut vault, day, "play_match", 2),
            Some(false)
        );
        let q = vault
            .quests
            .iter()
            .find(|q| q.quest_id.ends_with("_play_match"))
            .unwrap();
        assert_eq!(q.current, 2);
        assert_eq!(
            progress_quest_by_id(&mut vault, day, "play_match", 1),
            Some(true)
        );
        assert_eq!(
            progress_quest_by_id(&mut vault, day, "unknown_quest", 1),
            None
        );
    }
}
