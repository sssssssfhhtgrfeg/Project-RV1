#![allow(dead_code)]

//! 1-per-month exclusive Community Cups + 7-day delayed shop release.
//!
//! - One Cup per calendar month (`cup_YYYY_MM`), 10-match cap.
//! - Top 10 human finishers OR 150+ points win the full exclusive bundle via
//!   `GiftBox:GB_TournamentReward` + XMPP refresh.
//! - Exclusive pool: hardware/promo exclusives (Galaxy, IKONIK, Wildcat, Eon,
//!   Wonder, Honor Guard, Dark Vertex, Glow, Double Helix, Royale Bomber,
//!   Neo Versa, Rogue Spider Knight, Merry Mint, World Cup Warrior), every FNCS
//!   & Creator Cup bundle, and verified backported `.pak`/`.utoc` bundles.
//! - After a 7-day (`604800s`) lockout the Cup bundle enters the Item Shop for
//!   V-Bucks with dynamic partial-ownership discounting.

use crate::cosmetics_sync::{self, dynamic_bundle_price, BUNDLE_KIND_CUP_EXCLUSIVE};
use crate::db::{DbPool, VaultStore};
use crate::season_timeline::load_server_state;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use project_r_shared::{AccountVault, McpItem, ShopAiEntry};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

pub const CUP_EXCLUSIVITY_SECONDS: i64 = 604_800;
pub const CUP_MAX_MATCHES: u32 = 10;
pub const CUP_MIN_POINTS_FOR_BUNDLE: i64 = 150;
pub const CUP_TOP_FINISHERS: usize = 10;
pub const GIFT_BOX_TOURNAMENT_REWARD: &str = "GiftBox:GB_TournamentReward";
pub const HARDWARE_PROMO_SOURCE: &str = "hardware_promo";

#[derive(Debug, Clone, Copy)]
pub struct PromoExclusive {
    pub bundle_id: &'static str,
    pub name: &'static str,
    pub template_ids: &'static [&'static str],
    pub aliases: &'static [&'static str],
}

/// Hardware / promotional exclusive bundles (real Fortnite template IDs).
pub const HARDWARE_PROMO_EXCLUSIVES: &[PromoExclusive] = &[
    PromoExclusive {
        bundle_id: "promo_galaxy",
        name: "Galaxy",
        template_ids: &[
            "AthenaCharacter:CID_175_Athena_Commando_M_Celestial",
            "AthenaBackpack:BID_138_Celestial",
            "AthenaGlider:Glider_ID_090_Celestial",
            "AthenaPickaxe:Pickaxe_ID_116_Celestial",
            "AthenaSpray:SPID_066_Llamalaxy",
            "AthenaSkyDiveContrail:Trails_ID_075_Celestial",
        ],
        aliases: &["Galaxy Set", "Samsung Galaxy", "Celestial"],
    },
    PromoExclusive {
        bundle_id: "promo_ikonik",
        name: "IKONIK",
        template_ids: &[
            "AthenaCharacter:CID_313_Athena_Commando_M_KpopFashion",
            "AthenaDance:EID_KPopDance03",
        ],
        aliases: &["Ikonik", "Scenario"],
    },
    PromoExclusive {
        bundle_id: "promo_wildcat",
        name: "Wildcat",
        template_ids: &[
            "AthenaCharacter:CID_757_Athena_Commando_F_WildCat",
            "AthenaBackpack:BID_521_WildCat",
            "AthenaGlider:Glider_ID_211_WildCatBlue",
            "AthenaPickaxe:Pickaxe_ID_398_WildCatFemale",
        ],
        aliases: &["Fleet Force", "Wildcat Bundle"],
    },
    PromoExclusive {
        bundle_id: "promo_eon",
        name: "Eon",
        template_ids: &[
            "AthenaCharacter:CID_174_Athena_Commando_F_CarbideWhite",
            "AthenaGlider:Glider_ID_056_CarbideWhite",
            "AthenaPickaxe:Pickaxe_ID_077_CarbideWhite",
        ],
        aliases: &["Eon Bundle", "Xbox Eon"],
    },
    PromoExclusive {
        bundle_id: "promo_wonder",
        name: "Wonder",
        template_ids: &["AthenaCharacter:CID_434_Athena_Commando_F_StealthHonor"],
        aliases: &["Wonder Skin", "Nintendo Wonder"],
    },
    PromoExclusive {
        bundle_id: "promo_honor_guard",
        name: "Honor Guard",
        template_ids: &["AthenaCharacter:CID_342_Athena_Commando_M_StreetRacerMetallic"],
        aliases: &["Honor Guard Skin", "PlayStation Honor Guard"],
    },
    PromoExclusive {
        bundle_id: "promo_dark_vertex",
        name: "Dark Vertex",
        template_ids: &[
            "AthenaCharacter:CID_371_Athena_Commando_M_SpeedyMidnight",
            "AthenaBackpack:BID_234_SpeedyMidnight",
            "AthenaGlider:Glider_ID_131_SpeedyMidnight",
            "AthenaPickaxe:Pickaxe_ID_178_SpeedyMidnight",
        ],
        aliases: &["Dark Apex", "Dark Vertex Bundle"],
    },
    PromoExclusive {
        bundle_id: "promo_glow",
        name: "Glow",
        template_ids: &[
            "AthenaCharacter:CID_479_Athena_Commando_F_Davinci",
            "AthenaDance:EID_Davinci",
        ],
        aliases: &["Glow Skin", "Samsung Glow"],
    },
    PromoExclusive {
        bundle_id: "promo_double_helix",
        name: "Double Helix",
        template_ids: &[
            "AthenaCharacter:CID_183_Athena_Commando_M_ModernMilitaryRed",
            "AthenaBackpack:BID_114_ModernMilitaryRed",
            "AthenaGlider:Glider_ID_075_ModernMilitaryRed",
            "AthenaPickaxe:Pickaxe_ID_099_ModernMilitaryRed",
        ],
        aliases: &["Double Helix Bundle", "Nintendo Switch Double Helix"],
    },
    PromoExclusive {
        bundle_id: "promo_royale_bomber",
        name: "Royale Bomber",
        template_ids: &["AthenaCharacter:CID_113_Athena_Commando_M_BlueAce"],
        aliases: &["Royale Bomber Skin", "PlayStation Royale Bomber"],
    },
    PromoExclusive {
        bundle_id: "promo_neo_versa",
        name: "Neo Versa",
        template_ids: &[
            "AthenaCharacter:CID_441_Athena_Commando_F_CyberScavengerBlue",
            "AthenaBackpack:BID_288_CyberScavengerFemaleBlue",
        ],
        aliases: &["Neochaser", "Neo Versa Bundle"],
    },
    PromoExclusive {
        bundle_id: "promo_rogue_spider_knight",
        name: "Rogue Spider Knight",
        template_ids: &[
            "AthenaCharacter:CID_516_Athena_Commando_M_BlackWidowRogue",
            "AthenaBackpack:BID_346_BlackWidowRogue",
        ],
        aliases: &["Rogue Spider Knight Bundle", "Arachnid"],
    },
    PromoExclusive {
        bundle_id: "promo_merry_mint_axe",
        name: "Merry Mint Axe",
        template_ids: &["AthenaPickaxe:Pickaxe_ID_294_CandyCane"],
        aliases: &["Merry Mint", "Merry Mint Pickaxe"],
    },
    PromoExclusive {
        bundle_id: "promo_world_cup_warrior",
        name: "World Cup Warrior",
        template_ids: &[
            "AthenaCharacter:CID_478_Athena_Commando_F_WorldCup",
            "AthenaBanner:BannerToken_003_2019WorldCup",
            "AthenaLoadingScreen:LSID_146_WorldCup2019",
            "AthenaSpray:SPID_126_WorldCup",
            "AthenaItemWrap:Wrap_102_WorldCup2019",
        ],
        aliases: &["World Warrior", "World Cup 2019"],
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExclusiveBundle {
    pub bundle_id: String,
    pub name: String,
    pub source: String,
    pub category: String,
    pub chapter: u32,
    pub template_ids: Vec<String>,
    pub aliases: Vec<String>,
    pub shop_sellable: bool,
}

impl ExclusiveBundle {
    /// Templates safe to sell/grant as a Cup reward. Permanent champion
    /// weapons (Axe/Blade of Champions) stay reserved for FNCS 1st place.
    pub fn cup_grant_template_ids(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.template_ids
            .iter()
            .filter(|tid| !cosmetics_sync::is_permanent_exclusive_template(tid))
            .filter(|tid| seen.insert(tid.to_ascii_lowercase()))
            .cloned()
            .collect()
    }

    pub fn shop_template_ids(&self) -> Vec<String> {
        cosmetics_sync::sellable_template_ids_list(&self.template_ids)
    }
}

/// Complete exclusive pool: hardware/promo + all FNCS/Creator Cup bundles +
/// verified backported bundles.
pub fn exclusive_pool(db: &DbPool) -> Vec<ExclusiveBundle> {
    let mut out = Vec::new();
    for promo in HARDWARE_PROMO_EXCLUSIVES {
        out.push(ExclusiveBundle {
            bundle_id: promo.bundle_id.to_string(),
            name: promo.name.to_string(),
            source: HARDWARE_PROMO_SOURCE.to_string(),
            category: "HardwarePromo".to_string(),
            chapter: 1,
            template_ids: promo
                .template_ids
                .iter()
                .map(|t| (*t).to_string())
                .collect(),
            aliases: promo.aliases.iter().map(|a| (*a).to_string()).collect(),
            shop_sellable: true,
        });
    }
    // Seeded and discovered FNCS Major / Creator Cup bundles for every chapter.
    let mut chapters: BTreeSet<u32> = (1..=12).collect();
    let discovered = cosmetics_sync::all_bundles();
    for bundle in &discovered {
        chapters.insert(bundle.chapter.max(1));
    }
    for chapter in chapters {
        for kind in [
            cosmetics_sync::BUNDLE_KIND_FNCS_MAJOR,
            BUNDLE_KIND_CUP_EXCLUSIVE,
        ] {
            if let Some(bundle) = cosmetics_sync::primary_bundle_for_chapter(chapter, kind) {
                if out
                    .iter()
                    .any(|existing| existing.bundle_id == bundle.bundle_id)
                {
                    continue;
                }
                out.push(ExclusiveBundle {
                    bundle_id: bundle.bundle_id.clone(),
                    name: bundle.name.clone(),
                    source: if kind == BUNDLE_KIND_CUP_EXCLUSIVE {
                        "creator_cup".to_string()
                    } else {
                        "fncs".to_string()
                    },
                    category: if kind == BUNDLE_KIND_CUP_EXCLUSIVE {
                        "CreatorCup".to_string()
                    } else {
                        "FNCS".to_string()
                    },
                    chapter: bundle.chapter.max(1),
                    template_ids: bundle.template_ids.clone(),
                    aliases: bundle.aliases.clone(),
                    shop_sellable: true,
                });
            }
        }
    }
    // Backported .pak/.utoc bundles that are verified for the active build.
    for bundle in crate::backport_scanner::pool_bundles(db) {
        let template_ids = bundle.template_ids.clone();
        out.push(ExclusiveBundle {
            bundle_id: bundle.bundle_id.clone(),
            name: bundle.name.clone(),
            source: "backport".to_string(),
            category: "Backport".to_string(),
            chapter: bundle.chapter.max(1),
            template_ids,
            aliases: vec![bundle.file_name.clone()],
            shop_sellable: true,
        });
    }
    out
}

pub fn find_pool_bundle(db: &DbPool, bundle_id: &str) -> Option<ExclusiveBundle> {
    exclusive_pool(db).into_iter().find(|bundle| {
        bundle.bundle_id.eq_ignore_ascii_case(bundle_id)
            || bundle.name.eq_ignore_ascii_case(bundle_id)
    })
}

/// Deterministic bundle rotation by calendar month (one Cup per month).
pub fn select_bundle_for_month(
    year: i32,
    month: u32,
    pool: &[ExclusiveBundle],
) -> Option<&ExclusiveBundle> {
    if pool.is_empty() {
        return None;
    }
    let month = month.clamp(1, 12) as i32;
    let key = year.saturating_mul(12).saturating_add(month - 1);
    let idx = key.rem_euclid(pool.len() as i32) as usize;
    pool.get(idx)
}

// ---------------------------------------------------------------------------
// Cup records & runs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CupRecord {
    pub cup_id: String,
    pub name: String,
    pub year: i32,
    pub month: u32,
    pub chapter: u32,
    pub bundle_id: String,
    pub bundle_name: String,
    pub status: String,
    pub max_matches: u32,
    pub min_points: i64,
    pub top_finishers: u32,
    pub starts_at: String,
    pub ends_at: String,
    pub concluded_at: Option<String>,
    pub shop_unlock_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl CupRecord {
    pub fn shop_unlocked(&self, now: DateTime<Utc>) -> bool {
        self.shop_unlock_at
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| now >= dt.with_timezone(&Utc))
            .unwrap_or(false)
    }

    pub fn lockout_remaining_seconds(&self, now: DateTime<Utc>) -> i64 {
        self.shop_unlock_at
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| (dt.with_timezone(&Utc) - now).num_seconds().max(0))
            .unwrap_or(0)
    }
}

const CUP_COLUMNS: &str = "cup_id, name, year, month, chapter, bundle_id, bundle_name, status, \
max_matches, min_points, top_finishers, starts_at, ends_at, concluded_at, shop_unlock_at, \
created_at, updated_at";

fn row_to_cup(row: &rusqlite::Row<'_>) -> rusqlite::Result<CupRecord> {
    Ok(CupRecord {
        cup_id: row.get(0)?,
        name: row.get(1)?,
        year: row.get::<_, i64>(2)? as i32,
        month: row.get::<_, i64>(3)? as u32,
        chapter: row.get::<_, i64>(4)? as u32,
        bundle_id: row.get(5)?,
        bundle_name: row.get(6)?,
        status: row.get(7)?,
        max_matches: row.get::<_, i64>(8)? as u32,
        min_points: row.get(9)?,
        top_finishers: row.get::<_, i64>(10)? as u32,
        starts_at: row.get(11)?,
        ends_at: row.get(12)?,
        concluded_at: row.get(13)?,
        shop_unlock_at: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}

pub fn cup_id_for_month(year: i32, month: u32) -> String {
    format!("cup_{year:04}_{month:02}")
}

fn month_start(year: i32, month: u32) -> DateTime<Utc> {
    let date = NaiveDate::from_ymd_opt(year.max(1970), month.clamp(1, 12), 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid fallback"));
    Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
}

fn add_months(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let month = month.clamp(1, 12) as i32;
    let total = year.saturating_mul(12).saturating_add(month - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

fn load_cup_by_id(db: &DbPool, cup_id: &str) -> Result<Option<CupRecord>, String> {
    db.with_read(|conn| {
        conn.query_row(
            &format!("SELECT {CUP_COLUMNS} FROM tournament_cups WHERE cup_id = ?1"),
            params![cup_id],
            row_to_cup,
        )
        .optional()
        .map_err(|e| format!("cup read failed: {e}"))
    })
}

pub fn get_cup(db: &DbPool, cup_id: &str) -> Result<CupRecord, String> {
    load_cup_by_id(db, cup_id)?.ok_or_else(|| format!("Monthly Cup '{cup_id}' not found."))
}

fn load_cup_by_month(db: &DbPool, year: i32, month: u32) -> Result<Option<CupRecord>, String> {
    db.with_read(|conn| {
        conn.query_row(
            &format!("SELECT {CUP_COLUMNS} FROM tournament_cups WHERE year = ?1 AND month = ?2"),
            params![year, month],
            row_to_cup,
        )
        .optional()
        .map_err(|e| format!("cup month read failed: {e}"))
    })
}

/// Ensure the single Cup for `(year, month)` exists. One Cup per month, always.
pub fn ensure_monthly_cup(
    db: &DbPool,
    year: i32,
    month: u32,
    now: DateTime<Utc>,
) -> Result<CupRecord, String> {
    let year = year.max(1970);
    let month = month.clamp(1, 12);
    if let Some(existing) = load_cup_by_month(db, year, month)? {
        return Ok(existing);
    }
    let pool = exclusive_pool(db);
    let bundle = select_bundle_for_month(year, month, &pool)
        .ok_or_else(|| "Exclusive tournament pool is empty.".to_string())?;
    let start = month_start(year, month);
    let (next_y, next_m) = add_months(year, month, 1);
    let end = month_start(next_y, next_m) - Duration::seconds(1);
    let status = if now < start {
        "scheduled"
    } else if now <= end {
        "live"
    } else {
        "scheduled"
    };
    let cup_id = cup_id_for_month(year, month);
    let chapter = load_server_state(db)
        .map(|state| state.active_chapter.max(1))
        .unwrap_or_else(|_| bundle.chapter.max(1));
    let name = format!("{year:04}-{month:02} Monthly Cup: {}", bundle.name);
    let ts = now.to_rfc3339();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO tournament_cups (cup_id, name, year, month, chapter, \
             bundle_id, bundle_name, status, max_matches, min_points, top_finishers, \
             starts_at, ends_at, concluded_at, shop_unlock_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, NULL, ?14, ?14)",
            params![
                cup_id,
                name,
                year as i64,
                month as i64,
                chapter as i64,
                bundle.bundle_id,
                bundle.name,
                status,
                CUP_MAX_MATCHES as i64,
                CUP_MIN_POINTS_FOR_BUNDLE,
                CUP_TOP_FINISHERS as i64,
                start.to_rfc3339(),
                end.to_rfc3339(),
                ts,
            ],
        )
        .map_err(|e| format!("cup insert failed: {e}"))?;
        Ok(())
    })?;
    load_cup_by_month(db, year, month)?
        .ok_or_else(|| "Monthly Cup insert did not persist.".to_string())
}

pub fn ensure_current_cup(db: &DbPool, now: DateTime<Utc>) -> Result<CupRecord, String> {
    ensure_monthly_cup(db, now.year(), now.month(), now)
}

pub fn list_cups(db: &DbPool, limit: usize) -> Result<Vec<CupRecord>, String> {
    let limit = limit.clamp(1, 120) as i64;
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {CUP_COLUMNS} FROM tournament_cups \
                 ORDER BY year DESC, month DESC LIMIT ?1"
            ))
            .map_err(|e| format!("cup list prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![limit], row_to_cup)
            .map_err(|e| format!("cup list query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("cup list row failed: {e}"))?);
        }
        Ok(out)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CupRun {
    pub cup_id: String,
    pub account_id: String,
    pub display_name: String,
    pub matches_played: u32,
    pub total_points: i64,
    pub eliminations: i64,
    pub wins: i64,
    pub best_placement: u32,
    pub is_bot: bool,
    pub qualified: bool,
    pub rank: Option<usize>,
    pub matches_remaining: u32,
    pub updated_at: String,
}

fn row_to_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<CupRun> {
    let matches_played = row.get::<_, i64>(2)? as u32;
    let qualified = row.get::<_, i64>(7)? != 0;
    Ok(CupRun {
        cup_id: row.get(0)?,
        account_id: row.get(1)?,
        display_name: row.get(8)?,
        matches_played,
        total_points: row.get(3)?,
        eliminations: row.get(4)?,
        wins: row.get(5)?,
        best_placement: row.get::<_, i64>(6).unwrap_or(100) as u32,
        is_bot: false,
        qualified,
        rank: None,
        matches_remaining: CUP_MAX_MATCHES.saturating_sub(matches_played),
        updated_at: row.get::<_, String>(9).unwrap_or_default(),
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CupMatchSubmission {
    #[serde(default, alias = "account_id")]
    pub account_id: String,
    #[serde(default, alias = "display_name")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub placement: u32,
    #[serde(default)]
    pub eliminations: u32,
    #[serde(default, alias = "is_bot")]
    pub is_bot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CupMatchOutcome {
    pub accepted: bool,
    pub blocked: bool,
    pub human_only: bool,
    pub reason: Option<String>,
    pub cup_id: String,
    pub account_id: String,
    pub placement: u32,
    pub eliminations: u32,
    pub placement_points: i64,
    pub elimination_points: i64,
    pub points_gained: i64,
    pub total_points: i64,
    pub matches_played: u32,
    pub matches_remaining: u32,
    pub max_matches: u32,
    pub qualified: bool,
    pub rank: Option<usize>,
}

fn validate_account(account_id: &str) -> Result<String, String> {
    let trimmed = account_id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("Invalid account id.".to_string());
    }
    Ok(trimmed.to_string())
}

fn cup_rank_for(db: &DbPool, cup_id: &str, account_id: &str) -> Result<Option<usize>, String> {
    let board = cup_leaderboard(db, cup_id, 1000)?;
    Ok(board
        .iter()
        .position(|run| run.account_id.eq_ignore_ascii_case(account_id))
        .map(|idx| idx + 1))
}

/// Submit one human Cup match. Bots are blocked from runs, leaderboards and
/// rewards. Enforces the 10-match cap per player per Cup.
pub fn submit_cup_match(
    db: &DbPool,
    cup_id: &str,
    submission: &CupMatchSubmission,
    now: DateTime<Utc>,
) -> Result<CupMatchOutcome, String> {
    let cup = get_cup(db, cup_id)?;
    let account_id = validate_account(&submission.account_id)?;
    if !(1..=100).contains(&submission.placement) {
        return Err("Placement must be between 1 and 100.".to_string());
    }
    let (placement_pts, elim_pts, total_pts) =
        crate::fncs::score_game(submission.placement, submission.eliminations);
    if submission.is_bot {
        return Ok(CupMatchOutcome {
            accepted: false,
            blocked: true,
            human_only: true,
            reason: Some("Bots are not allowed in Monthly Cups (human-only).".to_string()),
            cup_id: cup_id.to_string(),
            account_id,
            placement: submission.placement,
            eliminations: submission.eliminations,
            placement_points: 0,
            elimination_points: 0,
            points_gained: 0,
            total_points: 0,
            matches_played: 0,
            matches_remaining: cup.max_matches,
            max_matches: cup.max_matches,
            qualified: false,
            rank: None,
        });
    }
    if cup.status == "concluded" || cup.status == "finalized" {
        return Err("Monthly Cup is concluded; runs are locked.".to_string());
    }
    let display_name = submission
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&account_id)
        .to_string();
    let existing: Option<(u32, i64, i64, i64, u32)> = db.with_read(|conn| {
        conn.query_row(
            "SELECT matches_played, total_points, eliminations, wins, best_placement \
             FROM tournament_runs WHERE cup_id = ?1 AND account_id = ?2 AND is_bot = 0",
            params![cup_id, account_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)? as u32,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)? as u32,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("cup run read failed: {e}"))
    })?;
    let (played, points, elims, wins, best) = existing.unwrap_or((0, 0, 0, 0, 100));
    if played >= cup.max_matches {
        return Err(format!(
            "Monthly Cup match cap reached: {}/{} matches played.",
            played, cup.max_matches
        ));
    }
    let new_played = played + 1;
    let new_points = points.saturating_add(total_pts);
    let new_elims = elims.saturating_add(i64::from(submission.eliminations));
    let new_wins = wins.saturating_add(i64::from(submission.placement == 1));
    let new_best = best.min(submission.placement);
    let ts = now.to_rfc3339();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO tournament_runs (cup_id, account_id, display_name, matches_played, \
             total_points, eliminations, wins, best_placement, is_bot, qualified, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9) \
             ON CONFLICT(cup_id, account_id) DO UPDATE SET display_name = excluded.display_name, \
             matches_played = excluded.matches_played, total_points = excluded.total_points, \
             eliminations = excluded.eliminations, wins = excluded.wins, \
             best_placement = excluded.best_placement, is_bot = 0, updated_at = excluded.updated_at",
            params![
                cup_id,
                account_id,
                display_name,
                new_played as i64,
                new_points,
                new_elims,
                new_wins,
                new_best as i64,
                ts,
            ],
        )
        .map_err(|e| format!("cup run write failed: {e}"))?;
        Ok(())
    })?;
    let rank = cup_rank_for(db, cup_id, &account_id)?;
    let qualified = new_points >= cup.min_points
        || rank
            .map(|r| r <= cup.top_finishers as usize)
            .unwrap_or(false);
    db.with_tx(|tx| {
        tx.execute(
            "UPDATE tournament_runs SET qualified = ?3 WHERE cup_id = ?1 AND account_id = ?2",
            params![cup_id, account_id, i64::from(qualified)],
        )
        .map_err(|e| format!("cup qualification write failed: {e}"))?;
        Ok(())
    })?;
    Ok(CupMatchOutcome {
        accepted: true,
        blocked: false,
        human_only: true,
        reason: None,
        cup_id: cup_id.to_string(),
        account_id,
        placement: submission.placement,
        eliminations: submission.eliminations,
        placement_points: placement_pts,
        elimination_points: elim_pts,
        points_gained: total_pts,
        total_points: new_points,
        matches_played: new_played,
        matches_remaining: cup.max_matches.saturating_sub(new_played),
        max_matches: cup.max_matches,
        qualified,
        rank,
    })
}

/// Human-only Cup leaderboard (`is_bot = 0`).
pub fn cup_leaderboard(db: &DbPool, cup_id: &str, limit: usize) -> Result<Vec<CupRun>, String> {
    let limit = limit.clamp(1, 1000) as i64;
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT cup_id, account_id, matches_played, total_points, eliminations, wins, \
                 best_placement, qualified, display_name, updated_at \
                 FROM tournament_runs WHERE cup_id = ?1 AND is_bot = 0 AND matches_played > 0 \
                 ORDER BY total_points DESC, wins DESC, best_placement ASC, \
                 matches_played ASC, account_id ASC LIMIT ?2",
            )
            .map_err(|e| format!("cup leaderboard prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![cup_id, limit], row_to_run)
            .map_err(|e| format!("cup leaderboard query failed: {e}"))?;
        let mut out: Vec<CupRun> = Vec::new();
        for row in rows {
            let mut run = row.map_err(|e| format!("cup leaderboard row failed: {e}"))?;
            run.rank = Some(out.len() + 1);
            out.push(run);
        }
        Ok(out)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CupWinner {
    pub account_id: String,
    pub display_name: String,
    pub rank: usize,
    pub total_points: i64,
    pub matches_played: u32,
    pub qualified_by: String,
    pub gift_box: String,
    pub bundle_id: String,
    pub template_ids: Vec<String>,
    pub newly_granted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CupConcludeOutcome {
    pub cup_id: String,
    pub status: String,
    pub bundle_id: String,
    pub bundle_name: String,
    pub concluded_at: String,
    pub shop_unlock_at: String,
    pub exclusivity_seconds: i64,
    pub already_concluded: bool,
    pub winners: Vec<CupWinner>,
    pub human_only: bool,
    pub gift_box: String,
}

fn add_gift_templates(
    vault: &mut AccountVault,
    template_ids: &[String],
    gift_box: &str,
    cup_id: &str,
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
                            "granted_via": gift_box,
                            "tournament_cup_id": cup_id,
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
    vault.updated_at = now;
    added
}

/// Conclude the monthly Cup: qualify Top 10 human finishers OR any human with
/// 150+ points, grant the full exclusive bundle through
/// `GiftBox:GB_TournamentReward`, and start the 7-day (`604800s`) shop lockout.
pub fn conclude_cup(
    store: &VaultStore,
    cup_id: &str,
    now: DateTime<Utc>,
) -> Result<CupConcludeOutcome, String> {
    let db = store.db();
    let cup = get_cup(db, cup_id)?;
    let pool = exclusive_pool(db);
    let bundle = find_pool_bundle(db, &cup.bundle_id)
        .or_else(|| select_bundle_for_month(cup.year, cup.month, &pool).cloned())
        .ok_or_else(|| "No exclusive bundle is available for this Cup.".to_string())?;
    let already = cup.status == "concluded" || cup.status == "finalized";
    if already {
        let board = cup_leaderboard(db, cup_id, 1000)?;
        let winners = load_cup_winners(db, cup_id, &board, &bundle.bundle_id, false)?;
        return Ok(CupConcludeOutcome {
            cup_id: cup.cup_id.clone(),
            status: "concluded".to_string(),
            bundle_id: bundle.bundle_id.clone(),
            bundle_name: bundle.name.clone(),
            concluded_at: cup.concluded_at.clone().unwrap_or_else(|| now.to_rfc3339()),
            shop_unlock_at: cup
                .shop_unlock_at
                .clone()
                .unwrap_or_else(|| (now + Duration::seconds(CUP_EXCLUSIVITY_SECONDS)).to_rfc3339()),
            exclusivity_seconds: CUP_EXCLUSIVITY_SECONDS,
            already_concluded: true,
            winners,
            human_only: true,
            gift_box: GIFT_BOX_TOURNAMENT_REWARD.to_string(),
        });
    }
    let board = cup_leaderboard(db, cup_id, 1000)?;
    let grant_templates = bundle.cup_grant_template_ids();
    let mut winners = Vec::new();
    let ts = now.to_rfc3339();
    for run in &board {
        let rank = run.rank.unwrap_or(usize::MAX);
        let by_top = rank <= cup.top_finishers as usize;
        let by_points = run.total_points >= cup.min_points;
        if !by_top && !by_points {
            continue;
        }
        let qualified_by = if by_points && by_top {
            "top10_and_150_points".to_string()
        } else if by_points {
            "150_plus_points".to_string()
        } else {
            "top10_human_finisher".to_string()
        };
        let _ = store.get_or_create_account(&run.account_id, &run.display_name);
        let templates_for_vault = grant_templates.clone();
        let account_for_vault = run.account_id.clone();
        let cup_for_vault = cup_id.to_string();
        let _ = store.mutate_account(&account_for_vault, move |vault| {
            add_gift_templates(
                vault,
                &templates_for_vault,
                GIFT_BOX_TOURNAMENT_REWARD,
                &cup_for_vault,
                now,
            );
            Ok(())
        })?;
        let templates_json =
            serde_json::to_string(&grant_templates).unwrap_or_else(|_| "[]".to_string());
        let newly = db.with_tx(|tx| {
            let changed = tx
                .execute(
                    "INSERT OR IGNORE INTO tournament_grants (account_id, cup_id, bundle_id, \
                     grant_kind, template_ids_json, vbucks, gift_box, granted_at) \
                     VALUES (?1, ?2, ?3, 'winner', ?4, 0, ?5, ?6)",
                    params![
                        run.account_id,
                        cup_id,
                        bundle.bundle_id,
                        templates_json,
                        GIFT_BOX_TOURNAMENT_REWARD,
                        ts,
                    ],
                )
                .map_err(|e| format!("cup grant record failed: {e}"))?;
            Ok(changed > 0)
        })?;
        winners.push(CupWinner {
            account_id: run.account_id.clone(),
            display_name: run.display_name.clone(),
            rank,
            total_points: run.total_points,
            matches_played: run.matches_played,
            qualified_by,
            gift_box: GIFT_BOX_TOURNAMENT_REWARD.to_string(),
            bundle_id: bundle.bundle_id.clone(),
            template_ids: grant_templates.clone(),
            newly_granted: newly,
        });
    }
    let shop_unlock = now + Duration::seconds(CUP_EXCLUSIVITY_SECONDS);
    db.with_tx(|tx| {
        tx.execute(
            "UPDATE tournament_cups SET status = 'concluded', concluded_at = ?2, \
             shop_unlock_at = ?3, bundle_id = ?4, bundle_name = ?5, updated_at = ?2 \
             WHERE cup_id = ?1",
            params![
                cup_id,
                ts,
                shop_unlock.to_rfc3339(),
                bundle.bundle_id,
                bundle.name,
            ],
        )
        .map_err(|e| format!("cup conclude update failed: {e}"))?;
        Ok(())
    })?;
    Ok(CupConcludeOutcome {
        cup_id: cup.cup_id.clone(),
        status: "concluded".to_string(),
        bundle_id: bundle.bundle_id,
        bundle_name: bundle.name,
        concluded_at: ts,
        shop_unlock_at: shop_unlock.to_rfc3339(),
        exclusivity_seconds: CUP_EXCLUSIVITY_SECONDS,
        already_concluded: false,
        winners,
        human_only: true,
        gift_box: GIFT_BOX_TOURNAMENT_REWARD.to_string(),
    })
}

fn load_cup_winners(
    db: &DbPool,
    cup_id: &str,
    board: &[CupRun],
    bundle_id: &str,
    newly_granted: bool,
) -> Result<Vec<CupWinner>, String> {
    let granted_accounts: Vec<(String, String)> = db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT account_id, template_ids_json FROM tournament_grants \
                 WHERE cup_id = ?1 AND grant_kind = 'winner' ORDER BY granted_at ASC",
            )
            .map_err(|e| format!("cup winners prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![cup_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| format!("cup winners query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("cup winners row failed: {e}"))?);
        }
        Ok(out)
    })?;
    let mut winners = Vec::new();
    for (account_id, templates_raw) in granted_accounts {
        let run = board
            .iter()
            .find(|r| r.account_id.eq_ignore_ascii_case(&account_id));
        let template_ids: Vec<String> = serde_json::from_str(&templates_raw).unwrap_or_default();
        let rank = run.and_then(|r| r.rank).unwrap_or(usize::MAX);
        winners.push(CupWinner {
            account_id: account_id.clone(),
            display_name: run
                .map(|r| r.display_name.clone())
                .unwrap_or_else(|| account_id.clone()),
            rank,
            total_points: run.map(|r| r.total_points).unwrap_or(0),
            matches_played: run.map(|r| r.matches_played).unwrap_or(0),
            qualified_by: "already_granted".to_string(),
            gift_box: GIFT_BOX_TOURNAMENT_REWARD.to_string(),
            bundle_id: bundle_id.to_string(),
            template_ids,
            newly_granted,
        });
    }
    Ok(winners)
}

// ---------------------------------------------------------------------------
// 7-day delayed shop release + partial-ownership discounting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PartialOwnershipPrice {
    pub base_price: i64,
    pub price: i64,
    pub owned_count: usize,
    pub unowned_count: usize,
    pub owned_template_ids: Vec<String>,
    pub unowned_template_ids: Vec<String>,
    pub discount_vbucks: i64,
}

fn vault_owns_template(vault: &AccountVault, template_id: &str) -> bool {
    vault
        .profiles
        .get("athena")
        .map(|athena| athena.items.contains_key(template_id))
        .unwrap_or(false)
        || vault
            .profiles
            .get("common_core")
            .map(|cc| cc.items.contains_key(template_id))
            .unwrap_or(false)
}

/// Dynamic partial-ownership discounting: owned items are removed from the
/// bundle and the remaining items are priced with the dynamic bundle formula.
pub fn partial_ownership_price(
    vault: &AccountVault,
    template_ids: &[String],
) -> PartialOwnershipPrice {
    let sellable = cosmetics_sync::sellable_template_ids_list(template_ids);
    let mut owned = Vec::new();
    let mut unowned = Vec::new();
    for tid in &sellable {
        if vault_owns_template(vault, tid) {
            owned.push(tid.clone());
        } else {
            unowned.push(tid.clone());
        }
    }
    let base_price = if sellable.is_empty() {
        0
    } else {
        dynamic_bundle_price(&sellable)
    };
    let price = if unowned.is_empty() {
        0
    } else {
        dynamic_bundle_price(&unowned)
    };
    PartialOwnershipPrice {
        base_price,
        price,
        owned_count: owned.len(),
        unowned_count: unowned.len(),
        owned_template_ids: owned,
        unowned_template_ids: unowned,
        discount_vbucks: (base_price - price).max(0),
    }
}

/// Shop offers for concluded Cups whose 7-day (`604800s`) lockout has passed.
/// The Axe/Blade of Champions are stripped and never enter the shop.
pub fn db_cup_shop_entries(db: &DbPool, now: DateTime<Utc>, _build: &str) -> Vec<ShopAiEntry> {
    let cups = list_cups(db, 120).unwrap_or_default();
    let pool = exclusive_pool(db);
    let mut entries = Vec::new();
    for cup in cups {
        if cup.status != "concluded" && cup.status != "finalized" {
            continue;
        }
        let Some(unlock_at) = cup
            .shop_unlock_at
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc))
        else {
            continue;
        };
        if now < unlock_at {
            continue;
        }
        let bundle = pool
            .iter()
            .find(|b| b.bundle_id.eq_ignore_ascii_case(&cup.bundle_id))
            .or_else(|| select_bundle_for_month(cup.year, cup.month, &pool));
        let Some(bundle) = bundle else {
            continue;
        };
        let template_ids = bundle.shop_template_ids();
        if template_ids.is_empty() {
            continue;
        }
        let price = dynamic_bundle_price(&template_ids);
        entries.push(ShopAiEntry {
            offer_id: format!("cup_shop_{}", cup.cup_id),
            dev_name: format!("CupShop_{}", cup.cup_id),
            title: format!("{} (Monthly Cup Release)", bundle.name),
            description: format!(
                "Exclusive {} bundle released after the 7-day Monthly Cup lockout. Partial ownership discounts are applied at checkout.",
                bundle.name
            ),
            category: "MonthlyCup".to_string(),
            template_ids,
            price_vbucks: price,
            ai_affinity_score: 1.0,
            bundle: true,
            lego_compatible: true,
        });
    }
    entries
}

pub fn inject_cup_shop_entries(
    catalog: &mut project_r_shared::ShopAiCatalog,
    db: &DbPool,
    now: DateTime<Utc>,
    build: &str,
) {
    crate::fncs::inject_shop_entries(catalog, db_cup_shop_entries(db, now, build));
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

fn query_u32(query: &HashMap<String, String>, key: &str) -> Option<u32> {
    query.get(key).and_then(|v| v.trim().parse::<u32>().ok())
}

fn query_i32(query: &HashMap<String, String>, key: &str) -> Option<i32> {
    query.get(key).and_then(|v| v.trim().parse::<i32>().ok())
}

fn parse_body(body: &Bytes) -> Value {
    if body.is_empty() {
        return json!({});
    }
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    match crate::security::admin_access_for_runtime(&state.shield, headers, None) {
        Ok(()) => Ok(()),
        Err(status) => Err(api_error(
            status,
            if status == StatusCode::FORBIDDEN {
                "Forbidden: admin or dev role required."
            } else {
                "Admin authentication required."
            },
        )
        .into_response()),
    }
}

async fn http_pool(State(state): State<Arc<AppState>>) -> Response {
    let pool = exclusive_pool(state.store.db());
    let hardware = pool
        .iter()
        .filter(|b| b.source == HARDWARE_PROMO_SOURCE)
        .count();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "count": pool.len(),
            "hardwarePromoCount": hardware,
            "bundles": pool,
        })),
    )
        .into_response()
}

async fn http_list_cups(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let now = Utc::now();
    if let Err(err) = ensure_current_cup(state.store.db(), now) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let limit = query_u32(&query, "limit").unwrap_or(24) as usize;
    match list_cups(state.store.db(), limit) {
        Ok(cups) => {
            let current = cups
                .iter()
                .find(|c| c.year == now.year() && c.month == now.month())
                .cloned()
                .or_else(|| ensure_current_cup(state.store.db(), now).ok());
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "oneCupPerMonth": true,
                    "maxMatches": CUP_MAX_MATCHES,
                    "minPoints": CUP_MIN_POINTS_FOR_BUNDLE,
                    "topFinishers": CUP_TOP_FINISHERS,
                    "humanOnly": true,
                    "current": current,
                    "cups": cups,
                    "poolCount": exclusive_pool(state.store.db()).len(),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

async fn http_current_cup(State(state): State<Arc<AppState>>) -> Response {
    let now = Utc::now();
    match ensure_current_cup(state.store.db(), now) {
        Ok(cup) => {
            let board = cup_leaderboard(state.store.db(), &cup.cup_id, 100).unwrap_or_default();
            let bundle = find_pool_bundle(state.store.db(), &cup.bundle_id);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "cup": cup,
                    "bundle": bundle,
                    "leaderboard": board,
                    "humanOnly": true,
                    "lockoutRemainingSeconds": cup.lockout_remaining_seconds(now),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

async fn http_get_cup(State(state): State<Arc<AppState>>, Path(cup_id): Path<String>) -> Response {
    let now = Utc::now();
    let db = state.store.db();
    let cup = if cup_id.eq_ignore_ascii_case("current") {
        ensure_current_cup(db, now)
    } else {
        get_cup(db, &cup_id)
    };
    match cup {
        Ok(cup) => {
            let board = cup_leaderboard(db, &cup.cup_id, 100).unwrap_or_default();
            let bundle = find_pool_bundle(db, &cup.bundle_id);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "cup": cup,
                    "bundle": bundle,
                    "leaderboard": board,
                    "humanOnly": true,
                    "lockoutRemainingSeconds": cup.lockout_remaining_seconds(now),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::NOT_FOUND, err).into_response(),
    }
}

async fn http_leaderboard(
    State(state): State<Arc<AppState>>,
    Path(cup_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let limit = query_u32(&query, "limit").unwrap_or(100) as usize;
    match cup_leaderboard(state.store.db(), &cup_id, limit) {
        Ok(entries) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "cupId": cup_id,
                "humanOnly": true,
                "entries": entries,
                "count": entries.len(),
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_submit_match(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(cup_id): Path<String>,
    body: Bytes,
) -> Response {
    let mut payload = parse_body(&body);
    let mut submission: CupMatchSubmission = match serde_json::from_value(payload.clone()) {
        Ok(s) => s,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid Cup submission: {err}"),
            )
            .into_response()
        }
    };
    if submission.account_id.trim().is_empty() {
        if let Some(token) = crate::bearer_token(&headers) {
            if let Some(owner) = crate::token_owner(&state, token) {
                submission.account_id = owner;
            }
        }
    }
    if submission.account_id.trim().is_empty() {
        payload["error"] = json!("accountId is required");
        return api_error(StatusCode::BAD_REQUEST, "accountId is required").into_response();
    }
    let resolved_cup = if cup_id.eq_ignore_ascii_case("current") {
        match ensure_current_cup(state.store.db(), Utc::now()) {
            Ok(cup) => cup.cup_id,
            Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        }
    } else {
        cup_id
    };
    match submit_cup_match(state.store.db(), &resolved_cup, &submission, Utc::now()) {
        Ok(outcome) if outcome.blocked => (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": outcome.reason.clone().unwrap_or_else(|| "Bots are not allowed in Monthly Cups.".to_string()),
                "code": "BOT_NOT_ELIGIBLE",
                "humanOnly": true,
                "match": outcome,
            })),
        )
            .into_response(),
        Ok(outcome) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "humanOnly": true, "match": outcome })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_conclude_cup(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(cup_id): Path<String>,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_admin(&state, &headers) {
        return resp;
    }
    let now = Utc::now();
    let payload = parse_body(&body);
    let now = payload
        .get("now")
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(now);
    let db = state.store.db();
    let cup = if cup_id.eq_ignore_ascii_case("current") {
        ensure_current_cup(db, now)
    } else {
        get_cup(db, &cup_id)
    };
    let cup = match cup {
        Ok(cup) => cup,
        Err(err) => return api_error(StatusCode::NOT_FOUND, err).into_response(),
    };
    match conclude_cup(&state.store, &cup.cup_id, now) {
        Ok(outcome) => {
            for winner in &outcome.winners {
                let _ = state
                    .xmpp_tx
                    .send(crate::xmpp::build_profile_refresh_stanza(
                        &winner.account_id,
                        GIFT_BOX_TOURNAMENT_REWARD,
                    ));
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "outcome": outcome,
                    "xmppRefreshed": outcome.winners.iter().map(|w| w.account_id.clone()).collect::<Vec<_>>(),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_grants(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    let grants: Vec<Value> = state
        .store
        .db()
        .with_read(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT cup_id, bundle_id, grant_kind, template_ids_json, vbucks, \
                     gift_box, granted_at FROM tournament_grants WHERE account_id = ?1 \
                     ORDER BY granted_at DESC",
                )
                .map_err(|e| format!("cup grants prepare failed: {e}"))?;
            let rows = stmt
                .query_map(params![account_id], |row| {
                    let templates_raw: String = row.get(3)?;
                    Ok(json!({
                        "cupId": row.get::<_, String>(0)?,
                        "bundleId": row.get::<_, String>(1)?,
                        "grantKind": row.get::<_, String>(2)?,
                        "templateIds": serde_json::from_str::<Value>(&templates_raw).unwrap_or(json!([])),
                        "vbucks": row.get::<_, i64>(4)?,
                        "giftBox": row.get::<_, String>(5)?,
                        "grantedAt": row.get::<_, String>(6)?,
                    }))
                })
                .map_err(|e| format!("cup grants query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| format!("cup grants row failed: {e}"))?);
            }
            Ok(out)
        })
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "giftBox": GIFT_BOX_TOURNAMENT_REWARD,
            "grants": grants,
        })),
    )
        .into_response()
}

async fn http_cup_shop(State(state): State<Arc<AppState>>) -> Response {
    let now = Utc::now();
    let build = load_server_state(state.store.db())
        .map(|s| s.active_build_version)
        .unwrap_or_else(|_| state.config.project.build_version.clone());
    let entries = db_cup_shop_entries(state.store.db(), now, &build);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "exclusivitySeconds": CUP_EXCLUSIVITY_SECONDS,
            "count": entries.len(),
            "entries": entries,
        })),
    )
        .into_response()
}

/// `POST /api/projectr/cups/quote` — dynamic partial-ownership price quote.
async fn http_partial_quote(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = parse_body(&body);
    let account_id = payload
        .get("accountId")
        .or_else(|| payload.get("account_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let Some(account_id) = account_id else {
        return api_error(StatusCode::BAD_REQUEST, "accountId is required").into_response();
    };
    let template_ids: Vec<String> = payload
        .get("templateIds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut template_ids = template_ids;
    if template_ids.is_empty() {
        if let Some(bundle_id) = payload.get("bundleId").and_then(Value::as_str) {
            if let Some(bundle) = find_pool_bundle(state.store.db(), bundle_id) {
                template_ids = bundle.shop_template_ids();
            }
        }
    }
    let vault = state
        .store
        .get_account(account_id)
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let mut config = state.config.clone();
            config.project.build_version = state.config.project.build_version.clone();
            crate::catalog::build_default_vault(
                account_id,
                account_id,
                state.config.project.progression_mode,
                state.config.economy.starting_vbucks,
                state.config.economy.starting_return_tickets,
            )
        });
    let quote = partial_ownership_price(&vault, &template_ids);
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "accountId": account_id, "quote": quote })),
    )
        .into_response()
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/cups", get(http_list_cups))
        .route("/api/projectr/cups/current", get(http_current_cup))
        .route("/api/projectr/cups/pool", get(http_pool))
        .route("/api/projectr/cups/shop", get(http_cup_shop))
        .route("/api/projectr/cups/quote", post(http_partial_quote))
        .route("/api/projectr/cups/:cup_id", get(http_get_cup))
        .route(
            "/api/projectr/cups/:cup_id/leaderboard",
            get(http_leaderboard),
        )
        .route("/api/projectr/cups/:cup_id/match", post(http_submit_match))
        .route(
            "/api/projectr/cups/:cup_id/conclude",
            post(http_conclude_cup),
        )
        .route("/api/projectr/cups/grants/:account_id", get(http_grants))
        .route("/api/projectr/tournaments/cups", get(http_list_cups))
        .route("/api/projectr/tournaments/cups/pool", get(http_pool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProjectRConfig;

    fn temp_store() -> (Arc<VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_cups_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        let store = VaultStore::open(&config).expect("open store");
        (store, dir)
    }

    fn temp_db() -> (Arc<VaultStore>, std::path::PathBuf) {
        temp_store()
    }

    #[test]
    fn exclusive_pool_has_all_hardware_promos_fncs_and_cup_bundles() {
        let (store, dir) = temp_store();
        let pool = exclusive_pool(store.db());
        let names: Vec<String> = pool.iter().map(|b| b.name.to_ascii_lowercase()).collect();
        for needle in [
            "galaxy",
            "ikonik",
            "wildcat",
            "eon",
            "wonder",
            "honor guard",
            "dark vertex",
            "glow",
            "double helix",
            "royale bomber",
            "neo versa",
            "rogue spider knight",
            "merry mint",
            "world cup warrior",
        ] {
            assert!(
                names.iter().any(|n| n.contains(needle)),
                "pool missing hardware promo {needle}"
            );
        }
        let galaxy = pool.iter().find(|b| b.name == "Galaxy").unwrap();
        assert!(galaxy
            .template_ids
            .contains(&"AthenaCharacter:CID_175_Athena_Commando_M_Celestial".to_string()));
        assert!(pool.iter().any(|b| b.source == "fncs"));
        assert!(pool.iter().any(|b| b.source == "creator_cup"));
        assert_eq!(HARDWARE_PROMO_EXCLUSIVES.len(), 14);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_cup_per_month_ten_match_cap_and_top10_or_150_points_wins() {
        let (store, dir) = temp_store();
        let db = store.db();
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let cup = ensure_monthly_cup(db, 2026, 12, now).unwrap();
        assert_eq!(cup.cup_id, "cup_2026_12");
        assert_eq!(cup.max_matches, 10);
        assert_eq!(cup.min_points, 150);
        assert_eq!(cup.top_finishers, 10);
        assert_eq!(cup.status, "live");
        // Same month returns the exact same Cup (1 per month).
        let again = ensure_monthly_cup(db, 2026, 12, now).unwrap();
        assert_eq!(again.cup_id, cup.cup_id);
        assert_eq!(list_cups(db, 10).unwrap().len(), 1);

        // Human submits 10 matches; 11th is rejected.
        let mut last = None;
        for game in 1..=10u32 {
            let submission = CupMatchSubmission {
                account_id: "cup_human".to_string(),
                display_name: Some("Cup Human".to_string()),
                placement: 1,
                eliminations: 2,
                is_bot: false,
            };
            last = Some(submit_cup_match(db, &cup.cup_id, &submission, now).unwrap());
            assert_eq!(last.as_ref().unwrap().matches_played, game);
        }
        let final_outcome = last.unwrap();
        assert!(final_outcome.total_points >= 150);
        assert!(final_outcome.qualified);
        assert_eq!(final_outcome.matches_remaining, 0);
        let eleventh = CupMatchSubmission {
            account_id: "cup_human".to_string(),
            placement: 1,
            eliminations: 0,
            is_bot: false,
            ..Default::default()
        };
        assert!(submit_cup_match(db, &cup.cup_id, &eleventh, now).is_err());

        // Bot is blocked from runs and leaderboard.
        let bot = CupMatchSubmission {
            account_id: "cup_bot".to_string(),
            placement: 1,
            eliminations: 50,
            is_bot: true,
            ..Default::default()
        };
        let bot_outcome = submit_cup_match(db, &cup.cup_id, &bot, now).unwrap();
        assert!(!bot_outcome.accepted);
        assert!(bot_outcome.blocked);
        assert_eq!(bot_outcome.points_gained, 0);
        let board = cup_leaderboard(db, &cup.cup_id, 100).unwrap();
        assert_eq!(board.len(), 1);
        assert!(board.iter().all(|r| r.account_id != "cup_bot"));

        // An 11th human with fewer than 150 points outside top 10 does not qualify.
        for i in 0..11u32 {
            let submission = CupMatchSubmission {
                account_id: format!("filler_{i}"),
                placement: 20,
                eliminations: 0,
                ..Default::default()
            };
            submit_cup_match(db, &cup.cup_id, &submission, now).unwrap();
        }
        let low = CupMatchSubmission {
            account_id: "low_human".to_string(),
            placement: 99,
            eliminations: 0,
            ..Default::default()
        };
        let low_outcome = submit_cup_match(db, &cup.cup_id, &low, now).unwrap();
        assert_eq!(low_outcome.total_points, 0);
        assert!(low_outcome.rank.unwrap() > 10);
        assert!(!low_outcome.qualified);

        // Conclude: Top 10 + 150+ winners get GiftBox grants; low_human gets nothing.
        let outcome = conclude_cup(&store, &cup.cup_id, now + Duration::hours(1)).unwrap();
        assert!(!outcome.already_concluded);
        assert_eq!(outcome.gift_box, "GiftBox:GB_TournamentReward");
        assert_eq!(outcome.exclusivity_seconds, 604_800);
        assert!(outcome
            .winners
            .iter()
            .any(|w| w.account_id == "cup_human" && w.qualified_by == "top10_and_150_points"));
        // Top 10 human finishers: cup_human + 9 fillers.
        assert_eq!(outcome.winners.len(), 10);
        assert!(outcome.winners.iter().all(|w| w.account_id != "low_human"));
        assert!(outcome.winners.iter().all(|w| w.account_id != "cup_bot"));
        let vault = store.get_account("cup_human").unwrap().unwrap();
        let athena = vault.profiles.get("athena").unwrap();
        for winner in &outcome.winners {
            if winner.account_id == "cup_human" {
                for tid in &winner.template_ids {
                    assert!(athena.items.contains_key(tid), "missing {tid}");
                }
            }
        }
        // Idempotent conclusion does not re-grant.
        let second = conclude_cup(&store, &cup.cup_id, now + Duration::hours(2)).unwrap();
        assert!(second.already_concluded);
        assert!(second.winners.iter().all(|w| !w.newly_granted));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seven_day_lockout_then_shop_release_and_partial_ownership_discount() {
        let (store, dir) = temp_store();
        let db = store.db();
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let cup = ensure_monthly_cup(db, 2026, 12, now).unwrap();
        let sub = CupMatchSubmission {
            account_id: "cup_champ".to_string(),
            placement: 1,
            eliminations: 5,
            ..Default::default()
        };
        submit_cup_match(db, &cup.cup_id, &sub, now).unwrap();
        let concluded = now + Duration::hours(1);
        let outcome = conclude_cup(&store, &cup.cup_id, concluded).unwrap();
        assert_eq!(outcome.winners.len(), 1);

        // Locked for exactly 7 days.
        assert!(
            db_cup_shop_entries(db, concluded + Duration::seconds(604_799), "26.30").is_empty()
        );
        let entries = db_cup_shop_entries(db, concluded + Duration::seconds(604_800), "26.30");
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.offer_id, format!("cup_shop_{}", cup.cup_id));
        assert_eq!(entry.category, "MonthlyCup");
        assert!(entry.price_vbucks > 0);
        assert!(entry
            .template_ids
            .iter()
            .all(|t| !cosmetics_sync::is_permanent_exclusive_template(t)));

        // Partial ownership: owning one item yields a lower price for the rest.
        let _ = store
            .get_or_create_account("partial_buyer", "Partial")
            .unwrap();
        let full = partial_ownership_price(
            &store.get_account("partial_buyer").unwrap().unwrap(),
            &entry.template_ids,
        );
        assert_eq!(full.owned_count, 0);
        assert_eq!(full.price, full.base_price);
        let first_tid = entry.template_ids.first().cloned();
        store
            .mutate_account("partial_buyer", |vault| {
                if let (Some(athena), Some(tid)) = (vault.profiles.get_mut("athena"), first_tid) {
                    athena.items.insert(
                        tid.clone(),
                        McpItem {
                            template_id: tid,
                            attributes: json!({}),
                            quantity: 1,
                        },
                    );
                }
                Ok(())
            })
            .unwrap();
        let partial = partial_ownership_price(
            &store.get_account("partial_buyer").unwrap().unwrap(),
            &entry.template_ids,
        );
        assert_eq!(partial.owned_count, 1);
        assert!(partial.price < partial.base_price);
        assert_eq!(partial.discount_vbucks, partial.base_price - partial.price);
        assert_eq!(partial.unowned_count, entry.template_ids.len() - 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
