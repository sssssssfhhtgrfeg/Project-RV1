#![allow(dead_code)]

//! All-season Arena / Habanero Ranked rewards, division milestone grants,
//! repeatable Ranked Urgent Quests, and 1.5x V-Bucks / 1.25x XP match payouts.
//!
//! Ten divisions (`0` -> `15,000+` Hype, `Bronze` -> `Unreal`) each grant
//! multi-category cosmetic rewards (back blings, pickaxes, gliders/umbrellas,
//! wraps, contrails, emotes, music packs, sprays, loading screens, banner
//! icons, competitive skins, dynamic Bronze -> Unreal edit styles) plus
//! `+200` to `+2,500` V-Bucks.

use crate::arena::{
    division_for_hype, track_for_chapter, ArenaMatchOutcome, ArenaTrack, ARENA_SIPHON_PER_ELIM,
    ARENA_VBUCKS_MULTIPLIER, ARENA_XP_MULTIPLIER,
};
use crate::db::{DbPool, VaultStore};
use crate::season_timeline::load_server_state;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use project_r_shared::{AccountVault, McpItem};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

pub const DIVISION_VBUCKS: [i64; 10] = [200, 300, 400, 600, 800, 1000, 1250, 1500, 2000, 2500];
pub const ARENA_MATCH_BASE_VBUCKS_WIN: i64 = 100;
pub const ARENA_MATCH_BASE_VBUCKS_TOP10: i64 = 60;
pub const ARENA_MATCH_BASE_VBUCKS_TOP25: i64 = 40;
pub const ARENA_MATCH_BASE_VBUCKS_DEFAULT: i64 = 20;
pub const ARENA_MATCH_BASE_XP_WIN: i64 = 200;
pub const ARENA_MATCH_BASE_XP_TOP10: i64 = 120;
pub const ARENA_MATCH_BASE_XP_TOP25: i64 = 80;
pub const ARENA_MATCH_BASE_XP_DEFAULT: i64 = 40;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaEditStyle {
    pub style_name: String,
    pub division: String,
    pub template_id: String,
    pub variant_tag: String,
    pub tier: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaRewardTemplate {
    pub category: String,
    pub template_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaDivisionReward {
    pub tier: u32,
    pub division: String,
    pub min_hype: i64,
    pub max_hype: Option<i64>,
    pub vbucks: i64,
    pub categories: Vec<String>,
    pub templates: Vec<ArenaRewardTemplate>,
    pub template_ids: Vec<String>,
    pub dynamic_edit_style: ArenaEditStyle,
}

/// Dynamic Bronze -> Unreal edit styles for the progressive Ranked outfit.
pub fn dynamic_ranked_styles() -> Vec<ArenaEditStyle> {
    let track = track_for_chapter(4);
    track
        .divisions
        .iter()
        .map(|division| ArenaEditStyle {
            style_name: division.name.clone(),
            division: division.name.clone(),
            template_id: "AthenaCharacter:CID_Arena_Ranked_Progressive".to_string(),
            variant_tag: format!("Arena.Tier{}", division.tier),
            tier: division.tier,
        })
        .collect()
}

/// All ten division reward packages. Every division grants at least one item
/// in each required category plus its V-Bucks bonus and dynamic edit style.
pub fn division_rewards() -> Vec<ArenaDivisionReward> {
    let track = track_for_chapter(4);
    let styles = dynamic_ranked_styles();
    track
        .divisions
        .iter()
        .enumerate()
        .map(|(idx, division)| {
            let tier = division.tier;
            let key = division.name.replace(' ', "");
            let templates = vec![
                ArenaRewardTemplate {
                    category: "BackBling".to_string(),
                    template_id: format!("AthenaBackpack:CID_Arena_{key}_BackBling"),
                    name: format!("{} Ranked Back Bling", division.name),
                },
                ArenaRewardTemplate {
                    category: "Pickaxe".to_string(),
                    template_id: format!("AthenaPickaxe:Pickaxe_ID_Arena_{key}"),
                    name: format!("{} Ranked Pickaxe", division.name),
                },
                ArenaRewardTemplate {
                    category: "Umbrella/Glider".to_string(),
                    template_id: format!("AthenaGlider:Glider_ID_Arena_{key}"),
                    name: format!("{} Ranked Umbrella", division.name),
                },
                ArenaRewardTemplate {
                    category: "Glider".to_string(),
                    template_id: format!("AthenaGlider:Glider_ID_Arena_{key}_Glider"),
                    name: format!("{} Ranked Glider", division.name),
                },
                ArenaRewardTemplate {
                    category: "Wrap".to_string(),
                    template_id: format!("AthenaItemWrap:Wrap_Arena_{key}"),
                    name: format!("{} Ranked Wrap", division.name),
                },
                ArenaRewardTemplate {
                    category: "Contrail".to_string(),
                    template_id: format!("AthenaSkyDiveContrail:Trails_ID_Arena_{key}"),
                    name: format!("{} Ranked Contrail", division.name),
                },
                ArenaRewardTemplate {
                    category: "Emote".to_string(),
                    template_id: format!("AthenaDance:EID_Arena_{key}"),
                    name: format!("{} Ranked Emote", division.name),
                },
                ArenaRewardTemplate {
                    category: "MusicPack".to_string(),
                    template_id: format!("AthenaMusicPack:MusicPack_Arena_{key}"),
                    name: format!("{} Ranked Music Pack", division.name),
                },
                ArenaRewardTemplate {
                    category: "Spray".to_string(),
                    template_id: format!("AthenaSpray:SPID_Arena_{key}"),
                    name: format!("{} Ranked Spray", division.name),
                },
                ArenaRewardTemplate {
                    category: "LoadingScreen".to_string(),
                    template_id: format!("AthenaLoadingScreen:LSID_Arena_{key}"),
                    name: format!("{} Ranked Loading Screen", division.name),
                },
                ArenaRewardTemplate {
                    category: "BannerIcon".to_string(),
                    template_id: format!("AthenaBanner:BID_Arena_{key}"),
                    name: format!("{} Ranked Banner Icon", division.name),
                },
                ArenaRewardTemplate {
                    category: "CompetitiveSkin".to_string(),
                    template_id: format!("AthenaCharacter:CID_Arena_{key}"),
                    name: format!("{} Competitive Skin", division.name),
                },
                ArenaRewardTemplate {
                    category: "EditStyle".to_string(),
                    template_id: styles[idx].template_id.clone(),
                    name: format!("{} Dynamic Edit Style", division.name),
                },
            ];
            let mut categories: Vec<String> = Vec::new();
            for tpl in &templates {
                if !categories.contains(&tpl.category) {
                    categories.push(tpl.category.clone());
                }
            }
            let template_ids = templates
                .iter()
                .map(|tpl| tpl.template_id.clone())
                .collect();
            ArenaDivisionReward {
                tier,
                division: division.name.clone(),
                min_hype: division.min_hype,
                max_hype: division.max_hype,
                vbucks: DIVISION_VBUCKS[idx.min(DIVISION_VBUCKS.len() - 1)],
                categories,
                templates,
                template_ids,
                dynamic_edit_style: styles[idx].clone(),
            }
        })
        .collect()
}

pub fn reward_for_division_name(name: &str) -> Option<ArenaDivisionReward> {
    division_rewards()
        .into_iter()
        .find(|reward| reward.division.eq_ignore_ascii_case(name))
}

pub fn reward_for_tier(tier: u32) -> Option<ArenaDivisionReward> {
    division_rewards()
        .into_iter()
        .find(|reward| reward.tier == tier)
}

/// Base (pre-multiplier) match V-Bucks for arena/ranked placement + elims.
fn base_match_vbucks(placement: u32, eliminations: u32) -> i64 {
    let placement_vb = match placement {
        1 => ARENA_MATCH_BASE_VBUCKS_WIN,
        2..=10 => ARENA_MATCH_BASE_VBUCKS_TOP10,
        11..=25 => ARENA_MATCH_BASE_VBUCKS_TOP25,
        _ => ARENA_MATCH_BASE_VBUCKS_DEFAULT,
    };
    placement_vb + i64::from(eliminations) * 5
}

fn base_match_xp(placement: u32, eliminations: u32) -> i64 {
    let placement_xp = match placement {
        1 => ARENA_MATCH_BASE_XP_WIN,
        2..=10 => ARENA_MATCH_BASE_XP_TOP10,
        11..=25 => ARENA_MATCH_BASE_XP_TOP25,
        _ => ARENA_MATCH_BASE_XP_DEFAULT,
    };
    placement_xp + i64::from(eliminations) * 10
}

/// 1.5x Arena/Ranked match V-Bucks payout.
pub fn arena_match_vbucks(placement: u32, eliminations: u32) -> i64 {
    ((base_match_vbucks(placement, eliminations) as f64) * ARENA_VBUCKS_MULTIPLIER).round() as i64
}

/// 1.25x Arena/Ranked match XP payout.
pub fn arena_match_xp(placement: u32, eliminations: u32) -> i64 {
    ((base_match_xp(placement, eliminations) as f64) * ARENA_XP_MULTIPLIER).round() as i64
}

fn validate_account(account_id: &str) -> Result<String, String> {
    let trimmed = account_id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("Invalid account id.".to_string());
    }
    Ok(trimmed.to_string())
}

fn add_reward_items(
    vault: &mut AccountVault,
    template_ids: &[String],
    category: &str,
    now: DateTime<Utc>,
) -> Vec<String> {
    let mut added = Vec::new();
    if let Some(athena) = vault.profiles.get_mut("athena") {
        for tid in template_ids {
            if !athena.items.contains_key(tid) {
                athena.items.insert(
                    tid.clone(),
                    McpItem {
                        template_id: tid.clone(),
                        attributes: json!({
                            "item_seen": false,
                            "granted_via": category,
                            "granted_at": now.to_rfc3339(),
                        }),
                        quantity: 1,
                    },
                );
                added.push(tid.clone());
            }
        }
        if !added.is_empty() {
            athena.rvn += 1;
            athena.command_revision += 1;
            athena.updated = now;
        }
    }
    added
}

fn add_vbucks_and_xp(vault: &mut AccountVault, vbucks: i64, xp: i64, now: DateTime<Utc>) {
    if vbucks > 0 {
        vault.vbucks = vault.vbucks.saturating_add(vbucks);
    }
    if xp > 0 {
        vault.xp = vault.xp.saturating_add(xp as u64);
    }
    if let Some(cc) = vault.profiles.get_mut("common_core") {
        if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
            mtx.quantity = vault.vbucks;
        }
        cc.rvn += 1;
        cc.command_revision += 1;
        cc.updated = now;
    }
    vault.updated_at = now;
}

fn ensure_account(store: &VaultStore, account_id: &str) -> Result<(), String> {
    store
        .get_or_create_account(account_id, account_id)
        .map(|_| ())
        .map_err(|e| format!("account vault unavailable: {e}"))
}

// ---------------------------------------------------------------------------
// Repeatable Ranked Urgent Quests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UrgentQuestDefinition {
    pub quest_id: &'static str,
    pub name: &'static str,
    pub metric: &'static str,
    pub target: i64,
    pub reward_vbucks: i64,
    pub reward_xp: i64,
}

pub const URGENT_QUEST_DEFINITIONS: [UrgentQuestDefinition; 3] = [
    UrgentQuestDefinition {
        quest_id: "ranked_urgent_play",
        name: "Ranked Urgent: Play 3 Arena/Ranked matches",
        metric: "matches",
        target: 3,
        reward_vbucks: 150,
        reward_xp: 1_500,
    },
    UrgentQuestDefinition {
        quest_id: "ranked_urgent_elims",
        name: "Ranked Urgent: Eliminate 15 opponents",
        metric: "eliminations",
        target: 15,
        reward_vbucks: 200,
        reward_xp: 2_000,
    },
    UrgentQuestDefinition {
        quest_id: "ranked_urgent_top10",
        name: "Ranked Urgent: Place Top 10 in 3 matches",
        metric: "top10",
        target: 3,
        reward_vbucks: 250,
        reward_xp: 2_500,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UrgentQuestProgress {
    pub quest_id: String,
    pub name: String,
    pub metric: String,
    pub progress: i64,
    pub target: i64,
    pub cycle: i64,
    pub completed: bool,
    pub claimed: bool,
    pub repeatable: bool,
    pub reward_vbucks: i64,
    pub reward_xp: i64,
}

pub fn ensure_urgent_quests(
    db: &DbPool,
    account_id: &str,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let account_id = validate_account(account_id)?;
    let ts = now.to_rfc3339();
    db.with_tx(|tx| {
        for def in &URGENT_QUEST_DEFINITIONS {
            tx.execute(
                "INSERT OR IGNORE INTO arena_urgent_quests (account_id, quest_id, progress, \
                 target, cycle, completed, claimed, reward_vbucks, reward_xp, updated_at) \
                 VALUES (?1, ?2, 0, ?3, 0, 0, 0, ?4, ?5, ?6)",
                params![
                    account_id,
                    def.quest_id,
                    def.target,
                    def.reward_vbucks,
                    def.reward_xp,
                    ts,
                ],
            )
            .map_err(|e| format!("urgent quest seed failed: {e}"))?;
        }
        Ok(())
    })
}

pub fn list_urgent_quests(
    db: &DbPool,
    account_id: &str,
) -> Result<Vec<UrgentQuestProgress>, String> {
    let account_id = validate_account(account_id)?;
    ensure_urgent_quests(db, &account_id, Utc::now())?;
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT quest_id, progress, target, cycle, completed, claimed, \
                 reward_vbucks, reward_xp FROM arena_urgent_quests \
                 WHERE account_id = ?1 ORDER BY quest_id ASC",
            )
            .map_err(|e| format!("urgent quest list prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![account_id], |row| {
                let quest_id: String = row.get(0)?;
                let progress: i64 = row.get(1)?;
                let target: i64 = row.get(2)?;
                let cycle: i64 = row.get(3)?;
                let completed: i64 = row.get(4)?;
                let claimed: i64 = row.get(5)?;
                let reward_vbucks: i64 = row.get(6)?;
                let reward_xp: i64 = row.get(7)?;
                let def = URGENT_QUEST_DEFINITIONS
                    .iter()
                    .find(|d| d.quest_id == quest_id);
                Ok(UrgentQuestProgress {
                    name: def
                        .map(|d| d.name.to_string())
                        .unwrap_or_else(|| quest_id.clone()),
                    metric: def.map(|d| d.metric.to_string()).unwrap_or_default(),
                    quest_id,
                    progress,
                    target,
                    cycle,
                    completed: completed != 0 || progress >= target,
                    claimed: claimed != 0,
                    repeatable: true,
                    reward_vbucks,
                    reward_xp,
                })
            })
            .map_err(|e| format!("urgent quest list query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("urgent quest row failed: {e}"))?);
        }
        Ok(out)
    })
}

/// Advance repeatable Ranked Urgent Quests from one human Arena/Ranked match.
pub fn update_urgent_quest_progress(
    db: &DbPool,
    account_id: &str,
    placement: u32,
    eliminations: u32,
    now: DateTime<Utc>,
) -> Result<Vec<UrgentQuestProgress>, String> {
    let account_id = validate_account(account_id)?;
    ensure_urgent_quests(db, &account_id, now)?;
    let ts = now.to_rfc3339();
    db.with_tx(|tx| {
        for def in &URGENT_QUEST_DEFINITIONS {
            let delta: i64 = match def.metric {
                "matches" => 1,
                "eliminations" => i64::from(eliminations),
                "top10" => i64::from(placement <= 10),
                _ => 0,
            };
            if delta <= 0 {
                continue;
            }
            let current: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT progress, target FROM arena_urgent_quests \
                     WHERE account_id = ?1 AND quest_id = ?2",
                    params![account_id, def.quest_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("urgent quest progress read failed: {e}"))?;
            let (progress, target) = current.unwrap_or((0, def.target));
            let new_progress = (progress + delta).min(target);
            let completed = i64::from(new_progress >= target);
            tx.execute(
                "UPDATE arena_urgent_quests SET progress = ?3, completed = ?4, \
                 claimed = CASE WHEN ?4 = 1 THEN claimed ELSE 0 END, updated_at = ?5 \
                 WHERE account_id = ?1 AND quest_id = ?2",
                params![account_id, def.quest_id, new_progress, completed, ts],
            )
            .map_err(|e| format!("urgent quest progress write failed: {e}"))?;
        }
        Ok(())
    })?;
    list_urgent_quests(db, &account_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UrgentQuestClaimOutcome {
    pub account_id: String,
    pub claimed: Vec<UrgentQuestProgress>,
    pub vbucks: i64,
    pub xp: i64,
    pub quests: Vec<UrgentQuestProgress>,
}

/// Claim completed Ranked Urgent Quests and immediately re-arm them for the
/// next cycle (repeatable forever).
pub fn claim_urgent_quests(
    store: &VaultStore,
    account_id: &str,
    quest_id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<UrgentQuestClaimOutcome, String> {
    let account_id = validate_account(account_id)?;
    let db = store.db();
    ensure_urgent_quests(db, &account_id, now)?;
    let candidates: Vec<(String, i64, i64)> = db.with_read(|conn| {
        let sql = if quest_id.is_some() {
            "SELECT quest_id, reward_vbucks, reward_xp FROM arena_urgent_quests \
             WHERE account_id = ?1 AND quest_id = ?2 AND completed = 1 AND claimed = 0"
        } else {
            "SELECT quest_id, reward_vbucks, reward_xp FROM arena_urgent_quests \
             WHERE account_id = ?1 AND completed = 1 AND claimed = 0"
        };
        let map_row = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        };
        let mut out = Vec::new();
        if let Some(qid) = quest_id {
            let mut stmt = conn
                .prepare(sql)
                .map_err(|e| format!("urgent quest claim prepare failed: {e}"))?;
            let rows = stmt
                .query_map(params![account_id, qid], map_row)
                .map_err(|e| format!("urgent quest claim query failed: {e}"))?;
            for row in rows {
                out.push(row.map_err(|e| format!("urgent quest claim row failed: {e}"))?);
            }
        } else {
            let mut stmt = conn
                .prepare(sql)
                .map_err(|e| format!("urgent quest claim prepare failed: {e}"))?;
            let rows = stmt
                .query_map(params![account_id], map_row)
                .map_err(|e| format!("urgent quest claim query failed: {e}"))?;
            for row in rows {
                out.push(row.map_err(|e| format!("urgent quest claim row failed: {e}"))?);
            }
        }
        Ok(out)
    })?;
    if candidates.is_empty() {
        return Ok(UrgentQuestClaimOutcome {
            account_id: account_id.clone(),
            claimed: Vec::new(),
            vbucks: 0,
            xp: 0,
            quests: list_urgent_quests(db, &account_id)?,
        });
    }
    // Atomically mark claimed and reset progress for the next repeatable cycle.
    let ts = now.to_rfc3339();
    let mut claimed_ids: BTreeSet<String> = BTreeSet::new();
    let mut total_vbucks = 0i64;
    let mut total_xp = 0i64;
    db.with_tx(|tx| {
        for (qid, vbucks, xp) in &candidates {
            let changed = tx
                .execute(
                    "UPDATE arena_urgent_quests SET claimed = 0, completed = 0, progress = 0, \
                     cycle = cycle + 1, updated_at = ?3 \
                     WHERE account_id = ?1 AND quest_id = ?2 AND completed = 1 AND claimed = 0",
                    params![account_id, qid, ts],
                )
                .map_err(|e| format!("urgent quest reset failed: {e}"))?;
            if changed > 0 {
                claimed_ids.insert(qid.clone());
                total_vbucks = total_vbucks.saturating_add(*vbucks);
                total_xp = total_xp.saturating_add(*xp);
            }
        }
        Ok(())
    })?;
    let claimed: Vec<UrgentQuestProgress> = candidates
        .iter()
        .filter(|(qid, _, _)| claimed_ids.contains(qid))
        .filter_map(|(qid, vbucks, xp)| {
            let def = URGENT_QUEST_DEFINITIONS
                .iter()
                .find(|d| d.quest_id == qid)?;
            Some(UrgentQuestProgress {
                quest_id: qid.clone(),
                name: def.name.to_string(),
                metric: def.metric.to_string(),
                progress: def.target,
                target: def.target,
                cycle: 0,
                completed: true,
                claimed: true,
                repeatable: true,
                reward_vbucks: *vbucks,
                reward_xp: *xp,
            })
        })
        .collect();
    let claimed_for_vault: Vec<UrgentQuestProgress> = claimed.clone();
    if total_vbucks > 0 || total_xp > 0 {
        ensure_account(store, &account_id)?;
        let items = claimed_for_vault
            .iter()
            .map(|q| format!("ArenaUrgentQuest:{}", q.quest_id))
            .collect::<Vec<_>>();
        store.mutate_account(&account_id, move |vault| {
            add_vbucks_and_xp(vault, total_vbucks, total_xp, now);
            add_reward_items(vault, &items, "arena_urgent_quest", now);
            Ok(())
        })?;
    }
    Ok(UrgentQuestClaimOutcome {
        account_id: account_id.clone(),
        claimed,
        vbucks: total_vbucks,
        xp: total_xp,
        quests: list_urgent_quests(db, &account_id)?,
    })
}

// ---------------------------------------------------------------------------
// Division milestone grants + match rewards
// ---------------------------------------------------------------------------

fn division_tier_already_granted(
    db: &DbPool,
    account_id: &str,
    chapter: u32,
    tier: u32,
    season_key: &str,
) -> Result<bool, String> {
    db.with_read(|conn| {
        conn.query_row(
            "SELECT 1 FROM arena_rewards WHERE account_id = ?1 AND chapter = ?2 \
             AND division_tier = ?3 AND season_key = ?4",
            params![account_id, chapter as i64, tier as i64, season_key],
            |_| Ok(true),
        )
        .optional()
        .map(|v| v.unwrap_or(false))
        .map_err(|e| format!("arena reward lookup failed: {e}"))
    })
}

fn record_division_grant(
    db: &DbPool,
    account_id: &str,
    chapter: u32,
    reward: &ArenaDivisionReward,
    season_key: &str,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let templates =
        serde_json::to_string(&reward.template_ids).unwrap_or_else(|_| "[]".to_string());
    db.with_tx(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO arena_rewards (account_id, chapter, division_tier, \
             division_name, season_key, granted_at, template_ids_json, vbucks) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                account_id,
                chapter as i64,
                reward.tier as i64,
                reward.division,
                season_key,
                now.to_rfc3339(),
                templates,
                reward.vbucks,
            ],
        )
        .map_err(|e| format!("arena reward record failed: {e}"))?;
        Ok(())
    })
}

/// Grant every newly reached division milestone reward (idempotent per
/// account/chapter/tier/season). Returns `(templates_added, vbucks_added)`
/// without mutating the vault; callers apply the values in one transaction.
pub fn collect_unclaimed_division_rewards(
    db: &DbPool,
    account_id: &str,
    chapter: u32,
    reached_tier: u32,
) -> Result<Vec<ArenaDivisionReward>, String> {
    let mut out = Vec::new();
    for reward in division_rewards() {
        if reward.tier > reached_tier {
            break;
        }
        if !division_tier_already_granted(db, account_id, chapter, reward.tier, "")? {
            out.push(reward);
        }
    }
    Ok(out)
}

/// Apply one human Arena/Ranked match to the shared vault: 1.5x V-Bucks,
/// 1.25x XP, any newly unlocked division rewards (cosmetics + V-Bucks), and
/// repeatable Ranked Urgent Quest progress. Idempotent for division rewards.
pub fn apply_arena_match_rewards(
    store: &VaultStore,
    account_id: &str,
    outcome: &ArenaMatchOutcome,
    _submission_mode: &Option<String>,
    now: DateTime<Utc>,
) -> Result<Value, String> {
    if !outcome.accepted {
        return Ok(json!({ "granted": false, "reason": "match not accepted" }));
    }
    let account_id = validate_account(account_id)?;
    let db = store.db();
    ensure_account(store, &account_id)?;
    let state = load_server_state(db)?;
    let season_key = format!("archive_{}", state.archive_sequence);
    let chapter = outcome.chapter.max(1);

    // Collect newly reached division tiers for this season (lookup includes
    // the archive sequence so a fresh season re-grants milestones).
    let tier = outcome.progress.tier.max(1);
    let mut fresh_rewards = Vec::new();
    for reward in division_rewards() {
        if reward.tier > tier {
            break;
        }
        if !division_tier_already_granted(db, &account_id, chapter, reward.tier, &season_key)? {
            fresh_rewards.push(reward);
        }
    }
    let match_vbucks = arena_match_vbucks(outcome.placement, outcome.eliminations);
    let match_xp = arena_match_xp(outcome.placement, outcome.eliminations);
    let division_vbucks: i64 = fresh_rewards.iter().map(|r| r.vbucks).sum();
    let mut fresh_templates = Vec::new();
    for reward in &fresh_rewards {
        for tid in &reward.template_ids {
            if !fresh_templates.contains(tid) {
                fresh_templates.push(tid.clone());
            }
        }
    }
    let total_vbucks = match_vbucks.saturating_add(division_vbucks);
    let owned_before: BTreeSet<String> = store
        .get_account(&account_id)
        .ok()
        .flatten()
        .and_then(|v| v.profiles.get("athena").cloned())
        .map(|athena| athena.items.keys().cloned().collect())
        .unwrap_or_default();
    let granted_templates: Vec<String> = fresh_templates
        .iter()
        .filter(|tid| !owned_before.contains(*tid))
        .cloned()
        .collect();
    let templates_for_vault = fresh_templates.clone();
    store.mutate_account(&account_id, move |vault| {
        add_reward_items(vault, &templates_for_vault, "arena_match", now);
        add_vbucks_and_xp(vault, total_vbucks, match_xp, now);
        Ok(())
    })?;
    for reward in &fresh_rewards {
        record_division_grant(db, &account_id, chapter, reward, &season_key, now)?;
    }
    let quests = update_urgent_quest_progress(
        db,
        &account_id,
        outcome.placement,
        outcome.eliminations,
        now,
    )
    .unwrap_or_default();
    let completed_quests: Vec<&UrgentQuestProgress> =
        quests.iter().filter(|q| q.completed).collect();
    let vault_after = store.get_account(&account_id).ok().flatten();
    Ok(json!({
        "granted": true,
        "accountId": account_id,
        "chapter": chapter,
        "division": outcome.division_after,
        "divisionTier": tier,
        "matchVbucks": match_vbucks,
        "matchXp": match_xp,
        "divisionVbucks": division_vbucks,
        "divisionRewardsUnlocked": fresh_rewards.iter().map(|r| json!({
            "tier": r.tier,
            "division": r.division,
            "vbucks": r.vbucks,
            "templateIds": r.template_ids,
            "dynamicEditStyle": r.dynamic_edit_style,
        })).collect::<Vec<_>>(),
        "grantedTemplateIds": granted_templates,
        "totalVbucks": total_vbucks,
        "vaultVbucks": vault_after.as_ref().map(|v| v.vbucks),
        "vaultXp": vault_after.as_ref().map(|v| v.xp),
        "vbucksMultiplier": ARENA_VBUCKS_MULTIPLIER,
        "xpMultiplier": ARENA_XP_MULTIPLIER,
        "siphonPerElim": ARENA_SIPHON_PER_ELIM,
        "urgentQuests": quests,
        "urgentQuestsCompleted": completed_quests.len(),
    }))
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

fn active_chapter(db: &DbPool) -> u32 {
    load_server_state(db)
        .map(|state| state.active_chapter)
        .unwrap_or(1)
}

fn query_chapter(query: &HashMap<String, String>, db: &DbPool) -> u32 {
    query
        .get("chapter")
        .or_else(|| query.get("chapterCode"))
        .and_then(|value| {
            value
                .trim()
                .trim_start_matches("chapter")
                .trim_start_matches("CH")
                .trim_start_matches("ch")
                .trim_start_matches('#')
                .parse::<u32>()
                .ok()
        })
        .map(|c| c.max(1))
        .unwrap_or_else(|| active_chapter(db))
}

pub async fn http_rewards_catalog(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let chapter = query_chapter(&query, state.store.db());
    let track: ArenaTrack = track_for_chapter(chapter);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "chapter": chapter,
            "track": track,
            "divisionCount": 10,
            "divisions": division_rewards(),
            "dynamicEditStyles": dynamic_ranked_styles(),
            "multipliers": {
                "vbucks": ARENA_VBUCKS_MULTIPLIER,
                "xp": ARENA_XP_MULTIPLIER,
            },
            "siphonPerElim": ARENA_SIPHON_PER_ELIM,
            "materialCaps": { "wood": 500, "stone": 500, "metal": 500 },
            "urgentQuestDefinitions": URGENT_QUEST_DEFINITIONS,
            "humanOnly": true,
        })),
    )
        .into_response()
}

pub async fn http_account_rewards(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let chapter = query_chapter(&query, state.store.db());
    let db = state.store.db();
    let tier = crate::arena::get_arena_progress(db, &account_id, chapter)
        .map(|p| p.tier)
        .unwrap_or(1);
    let awarded: Vec<Value> = db
        .with_read(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT division_tier, division_name, season_key, granted_at, \
                     template_ids_json, vbucks FROM arena_rewards \
                     WHERE account_id = ?1 AND chapter = ?2 ORDER BY division_tier ASC",
                )
                .map_err(|e| format!("arena rewards account prepare failed: {e}"))?;
            let rows = stmt
                .query_map(params![account_id, chapter as i64], |row| {
                    let templates_raw: String = row.get(4)?;
                    Ok(json!({
                        "tier": row.get::<_, i64>(0)?,
                        "division": row.get::<_, String>(1)?,
                        "seasonKey": row.get::<_, String>(2)?,
                        "grantedAt": row.get::<_, String>(3)?,
                        "templateIds": serde_json::from_str::<Value>(&templates_raw).unwrap_or(json!([])),
                        "vbucks": row.get::<_, i64>(5)?,
                    }))
                })
                .map_err(|e| format!("arena rewards account query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| format!("arena rewards account row failed: {e}"))?);
            }
            Ok(out)
        })
        .unwrap_or_default();
    let rewards = division_rewards();
    let next_reward = rewards.iter().find(|r| r.tier > tier).cloned();
    let quests = list_urgent_quests(db, &account_id).unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "chapter": chapter,
            "tier": tier,
            "division": division_for_hype(&track_for_chapter(chapter), crate::arena::get_arena_progress(db, &account_id, chapter).map(|p| p.hype).unwrap_or(0)).name,
            "awarded": awarded,
            "nextReward": next_reward,
            "divisions": rewards,
            "urgentQuests": quests,
            "humanOnly": true,
        })),
    )
        .into_response()
}

pub async fn http_urgent_quests(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    match list_urgent_quests(state.store.db(), &account_id) {
        Ok(quests) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accountId": account_id,
                "repeatable": true,
                "quests": quests,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub async fn http_urgent_progress(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
    body: Bytes,
) -> Response {
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    let placement = payload
        .get("placement")
        .and_then(Value::as_u64)
        .unwrap_or(100) as u32;
    let eliminations = payload
        .get("eliminations")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    match update_urgent_quest_progress(
        state.store.db(),
        &account_id,
        placement,
        eliminations,
        Utc::now(),
    ) {
        Ok(quests) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "accountId": account_id, "quests": quests })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub async fn http_urgent_claim(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
    body: Bytes,
) -> Response {
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    let quest_id = payload
        .get("questId")
        .or_else(|| payload.get("quest_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty());
    match claim_urgent_quests(&state.store, &account_id, quest_id, Utc::now()) {
        Ok(outcome) => {
            let _ = state
                .xmpp_tx
                .send(crate::xmpp::build_profile_refresh_stanza(
                    &account_id,
                    "ArenaUrgentQuestClaimed",
                ));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "claim": outcome })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/arena/rewards", get(http_rewards_catalog))
        .route("/api/projectr/ranked/rewards", get(http_rewards_catalog))
        .route(
            "/api/projectr/arena/rewards/:account_id",
            get(http_account_rewards),
        )
        .route(
            "/api/projectr/ranked/rewards/:account_id",
            get(http_account_rewards),
        )
        .route(
            "/api/projectr/arena/urgent-quests/:account_id",
            get(http_urgent_quests),
        )
        .route(
            "/api/projectr/arena/urgent-quests/:account_id/progress",
            post(http_urgent_progress),
        )
        .route(
            "/api/projectr/arena/urgent-quests/:account_id/claim",
            post(http_urgent_claim),
        )
        .route(
            "/api/projectr/ranked/urgent-quests/:account_id",
            get(http_urgent_quests),
        )
        .route(
            "/api/projectr/ranked/urgent-quests/:account_id/claim",
            post(http_urgent_claim),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::{record_arena_match, ArenaMatchSubmission};
    use project_r_shared::ProjectRConfig;

    fn temp_store() -> (Arc<VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_arena_rewards_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        let store = VaultStore::open(&config).expect("open store");
        (store, dir)
    }

    #[test]
    fn ten_divisions_have_multi_category_rewards_and_dynamic_styles() {
        let rewards = division_rewards();
        assert_eq!(rewards.len(), 10);
        assert_eq!(rewards[0].division, "Bronze");
        assert_eq!(rewards[0].tier, 1);
        assert_eq!(rewards[0].min_hype, 0);
        assert_eq!(rewards[0].vbucks, 200);
        assert_eq!(rewards[9].division, "Unreal");
        assert_eq!(rewards[9].tier, 10);
        assert_eq!(rewards[9].min_hype, 15_000);
        assert_eq!(rewards[9].max_hype, None);
        assert_eq!(rewards[9].vbucks, 2_500);
        for (idx, reward) in rewards.iter().enumerate() {
            assert_eq!(reward.tier as usize, idx + 1);
            assert!((200..=2500).contains(&reward.vbucks));
            for category in [
                "BackBling",
                "Pickaxe",
                "Umbrella/Glider",
                "Glider",
                "Wrap",
                "Contrail",
                "Emote",
                "MusicPack",
                "Spray",
                "LoadingScreen",
                "BannerIcon",
                "CompetitiveSkin",
                "EditStyle",
            ] {
                assert!(
                    reward.categories.iter().any(|c| c == category),
                    "{} missing {category}",
                    reward.division
                );
            }
            assert!(reward.template_ids.len() >= 12);
            assert_eq!(reward.dynamic_edit_style.style_name, reward.division);
            assert_eq!(reward.dynamic_edit_style.tier, reward.tier);
        }
        let styles = dynamic_ranked_styles();
        let names: Vec<&str> = styles.iter().map(|s| s.style_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Bronze",
                "Silver",
                "Gold",
                "Platinum",
                "Diamond",
                "Elite",
                "Champion",
                "Master",
                "Grand Champion",
                "Unreal"
            ]
        );
        let mut unique = BTreeSet::new();
        for reward in &rewards {
            for tid in &reward.template_ids {
                if tid.contains("CID_Arena_Ranked_Progressive") {
                    // All ten tiers share one progressive outfit for dynamic
                    // Bronze -> Unreal edit styles.
                    continue;
                }
                assert!(unique.insert(tid.clone()), "duplicate template {tid}");
            }
        }
    }

    #[test]
    fn match_multipliers_are_1_5x_vbucks_and_1_25x_xp() {
        assert_eq!(arena_match_vbucks(1, 0), 150);
        assert_eq!(arena_match_xp(1, 0), 250);
        assert_eq!(arena_match_vbucks(5, 4), 120);
        assert_eq!(arena_match_vbucks(50, 0), 30);
        assert_eq!(arena_match_xp(50, 0), 50);
    }

    #[test]
    fn arena_match_grants_vault_rewards_and_repeatable_urgent_quests() {
        let (store, dir) = temp_store();
        let db = store.db();
        let now = Utc::now();
        store
            .get_or_create_account("arena_vault_human", "ArenaHuman")
            .unwrap();
        let before = store.get_account("arena_vault_human").unwrap().unwrap();
        let submission = ArenaMatchSubmission {
            account_id: "arena_vault_human".to_string(),
            chapter: Some(4),
            placement: 1,
            eliminations: 5,
            is_bot: false,
            ..Default::default()
        };
        let outcome = record_arena_match(db, &submission, now).unwrap();
        let rewards =
            apply_arena_match_rewards(&store, "arena_vault_human", &outcome, &None, now).unwrap();
        assert_eq!(rewards["granted"], json!(true));
        assert_eq!(rewards["matchVbucks"], json!(188));
        assert_eq!(rewards["matchXp"], json!(313));
        assert_eq!(rewards["divisionVbucks"], json!(200));
        let after = store.get_account("arena_vault_human").unwrap().unwrap();
        assert_eq!(after.vbucks, before.vbucks + 188 + 200);
        assert!(after.xp >= before.xp + 313);
        let athena = after.profiles.get("athena").unwrap();
        assert!(athena
            .items
            .contains_key("AthenaBackpack:CID_Arena_Bronze_BackBling"));
        assert!(athena
            .items
            .contains_key("AthenaCharacter:CID_Arena_Bronze"));
        assert!(athena
            .items
            .contains_key("AthenaCharacter:CID_Arena_Ranked_Progressive"));
        // Second match at the same tier does not re-grant division rewards.
        let submission2 = ArenaMatchSubmission {
            account_id: "arena_vault_human".to_string(),
            chapter: Some(4),
            placement: 1,
            eliminations: 0,
            is_bot: false,
            ..Default::default()
        };
        let outcome2 = record_arena_match(db, &submission2, now).unwrap();
        let rewards2 =
            apply_arena_match_rewards(&store, "arena_vault_human", &outcome2, &None, now).unwrap();
        assert_eq!(rewards2["divisionVbucks"], json!(0));
        assert_eq!(rewards2["matchVbucks"], json!(150));
        let after2 = store.get_account("arena_vault_human").unwrap().unwrap();
        assert_eq!(after2.vbucks, after.vbucks + 150);

        // Third match completes the repeatable "play 3" urgent quest.
        update_urgent_quest_progress(db, "arena_vault_human", 1, 0, now).unwrap();
        let list = list_urgent_quests(db, "arena_vault_human").unwrap();
        assert!(
            list.iter()
                .find(|q| q.quest_id == "ranked_urgent_play")
                .unwrap()
                .completed
        );
        let claim =
            claim_urgent_quests(&store, "arena_vault_human", Some("ranked_urgent_play"), now)
                .unwrap();
        assert_eq!(claim.claimed.len(), 1);
        assert_eq!(claim.vbucks, 150);
        let after_claim = store.get_account("arena_vault_human").unwrap().unwrap();
        assert_eq!(after_claim.vbucks, after2.vbucks + 150);
        let rearmed = list_urgent_quests(db, "arena_vault_human").unwrap();
        let play = rearmed
            .iter()
            .find(|q| q.quest_id == "ranked_urgent_play")
            .unwrap();
        assert!(!play.completed);
        assert_eq!(play.progress, 0);
        assert_eq!(play.cycle, 1);
        // Repeatable: completing it again grants the reward again.
        update_urgent_quest_progress(db, "arena_vault_human", 1, 0, now).unwrap();
        update_urgent_quest_progress(db, "arena_vault_human", 1, 0, now).unwrap();
        update_urgent_quest_progress(db, "arena_vault_human", 1, 0, now).unwrap();
        let claim2 =
            claim_urgent_quests(&store, "arena_vault_human", Some("ranked_urgent_play"), now)
                .unwrap();
        assert_eq!(claim2.claimed.len(), 1);
        assert_eq!(claim2.vbucks, 150);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
