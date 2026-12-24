#![allow(dead_code)]

//! Evergreen All-Chapter FNCS & Monthly Cup circuit.
//!
//! - Recurring monthly FNCS Majors (`fncs_major_YYYY_MM`) with Open Qualifiers
//!   -> Semifinals -> 6-Game Grand Finals.
//! - Top-15-only placement scoring (`+65` win down to `+22` for 13th-15th,
//!   `0` for 16th-100th, `+2` per elimination).
//! - Human-only leaderboards (`is_bot = 0` in every query).
//! - 50,000 V-Bucks 1st-place FNCS Grand Finals prize pool.
//! - Per-chapter featured bundles with `/fncs select-chapter <1..7|auto>`
//!   selection and true item-ID grants into the SQLite vault.
//! - 7-day (`604800s`) exclusivity after conclusion, then automatic Item Shop
//!   rotation with dynamic bundle discounting. The Axe / Blade of Champions
//!   remain permanently exclusive to 1st-place FNCS Grand Finals Champions.

use crate::cosmetics_sync::{
    self, dynamic_bundle_price, is_permanent_exclusive_template, sellable_template_ids, FncsBundle,
    BUNDLE_KIND_CUP_EXCLUSIVE, BUNDLE_KIND_FNCS_MAJOR,
};
use crate::db::{DbPool, VaultStore};
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use project_r_shared::era::{chapter_for_build, parse_build_version};
use project_r_shared::{McpItem, ShopAiCatalog, ShopAiEntry};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

pub const EVENT_KIND_FNCS_MAJOR: &str = "fncs_major";
pub const EVENT_KIND_MONTHLY_CUP: &str = "monthly_cup";
pub const STAGE_OPEN_QUALIFIERS: &str = "open_qualifiers";
pub const STAGE_SEMIFINALS: &str = "semifinals";
pub const STAGE_GRAND_FINALS: &str = "grand_finals";
pub const FNCS_OPEN_QUALIFIERS_MAX_GAMES: u32 = 10;
pub const FNCS_SEMIFINALS_MAX_GAMES: u32 = 8;
pub const FNCS_GRAND_FINALS_MAX_GAMES: u32 = 6;
pub const FNCS_GRAND_FINALS_PRIZE_VBUCKS: i64 = 50_000;
pub const MONTHLY_CUP_PRIZE_VBUCKS: i64 = 10_000;
/// Exactly seven days (seconds) of shop exclusivity after a tournament ends.
pub const FNCS_EXCLUSIVITY_SECONDS: i64 = 604_800;

/// Official Top-15-only placement table:
/// 1st=65, 2nd=56, 3rd=52, 4th=48, 5th=44, 6th-8th=38, 9th-12th=30,
/// 13th-15th=22, 16th-100th=0.
pub const FNCS_PLACEMENT_POINTS: [i64; 15] =
    [65, 56, 52, 48, 44, 38, 38, 38, 30, 30, 30, 30, 22, 22, 22];
pub const FNCS_ELIMINATION_POINTS: i64 = 2;

/// Game cap for a stage: Open Qualifiers 10, Semifinals 8, Grand Finals 6.
pub fn stage_max_games(stage: &str) -> u32 {
    match normalize_stage(stage).unwrap_or(STAGE_OPEN_QUALIFIERS) {
        STAGE_OPEN_QUALIFIERS => FNCS_OPEN_QUALIFIERS_MAX_GAMES,
        STAGE_SEMIFINALS => FNCS_SEMIFINALS_MAX_GAMES,
        STAGE_GRAND_FINALS => FNCS_GRAND_FINALS_MAX_GAMES,
        _ => FNCS_OPEN_QUALIFIERS_MAX_GAMES,
    }
}

/// Grand Finals V-Bucks payouts: 1st 50k, 2nd 25k, 3rd 15k, 4th-5th 10k,
/// 6th-10th 7.5k, 11th-25th 5k, 26th+ 0.
pub fn grand_finals_placement_vbucks(placement: u32) -> i64 {
    match placement {
        1 => 50_000,
        2 => 25_000,
        3 => 15_000,
        4 | 5 => 10_000,
        6..=10 => 7_500,
        11..=25 => 5_000,
        _ => 0,
    }
}

/// Open Qualifier milestone V-Bucks (`500`..`5,000`).
pub fn open_qualifier_milestone_vbucks(placement: u32) -> i64 {
    match placement {
        1 => 1_000,
        2 => 750,
        3..=10 => 500,
        _ => 0,
    }
}

/// Semifinal milestone V-Bucks (`500`..`5,000`).
pub fn semifinal_milestone_vbucks(placement: u32) -> i64 {
    match placement {
        1 => 5_000,
        2 => 3_500,
        3 => 2_500,
        4 | 5 => 2_000,
        6..=10 => 1_500,
        11..=25 => 1_000,
        _ => 0,
    }
}

/// Milestone V-Bucks for Qualifier/Semifinal standings; Grand Finals use the
/// full placement table.
pub fn stage_milestone_vbucks(stage: &str, placement: u32) -> i64 {
    match normalize_stage(stage) {
        Some(STAGE_OPEN_QUALIFIERS) => open_qualifier_milestone_vbucks(placement),
        Some(STAGE_SEMIFINALS) => semifinal_milestone_vbucks(placement),
        Some(STAGE_GRAND_FINALS) => grand_finals_placement_vbucks(placement),
        _ => 0,
    }
}

/// Alias used by clients/reward screens.
pub fn grand_finals_prize_vbucks(placement: u32) -> i64 {
    grand_finals_placement_vbucks(placement)
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

/// Placement points only: 1st = 65 down to 13th-15th = 22; 16th-100th = 0.
pub fn placement_points(placement: u32) -> i64 {
    if (1..=15).contains(&placement) {
        FNCS_PLACEMENT_POINTS[(placement - 1) as usize]
    } else {
        0
    }
}

/// Elimination points: +2 per elimination.
pub fn elimination_points(eliminations: u32) -> i64 {
    i64::from(eliminations).saturating_mul(FNCS_ELIMINATION_POINTS)
}

/// Compute `(placement_points, elimination_points, total)` for one game.
pub fn score_game(placement: u32, eliminations: u32) -> (i64, i64, i64) {
    let placement_pts = placement_points(placement);
    let elim_pts = elimination_points(eliminations);
    (placement_pts, elim_pts, placement_pts + elim_pts)
}

pub fn compute_score(placement: u32, eliminations: u32) -> i64 {
    score_game(placement, eliminations).2
}

pub fn normalize_stage(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "open_qualifiers" | "open_qualifier" | "qualifiers" | "open" | "oq" => {
            Some(STAGE_OPEN_QUALIFIERS)
        }
        "semifinals" | "semifinal" | "semis" | "semi" => Some(STAGE_SEMIFINALS),
        "grand_finals" | "grand_final" | "finals" | "final" | "gf" => Some(STAGE_GRAND_FINALS),
        _ => None,
    }
}

pub fn stage_display_name(stage: &str) -> &'static str {
    match stage {
        STAGE_OPEN_QUALIFIERS => "Open Qualifiers",
        STAGE_SEMIFINALS => "Semifinals",
        STAGE_GRAND_FINALS => "Grand Finals",
        _ => "Unknown",
    }
}

pub fn phase_display_name(phase: &str) -> &'static str {
    match phase {
        "upcoming" => "Upcoming",
        STAGE_OPEN_QUALIFIERS => "Open Qualifiers",
        STAGE_SEMIFINALS => "Semifinals",
        STAGE_GRAND_FINALS => "Grand Finals",
        "concluded" => "Concluded",
        _ => "Unknown",
    }
}

// ---------------------------------------------------------------------------
// Calendar and events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FncsEvent {
    pub event_id: String,
    pub kind: String,
    pub chapter: u32,
    pub name: String,
    pub season_key: String,
    pub bundle_id: String,
    pub prize_vbucks: i64,
    pub status: String,
    pub phase: String,
    pub starts_at: DateTime<Utc>,
    pub open_qualifiers_start: DateTime<Utc>,
    pub open_qualifiers_end: DateTime<Utc>,
    pub semifinals_start: DateTime<Utc>,
    pub semifinals_end: DateTime<Utc>,
    pub grand_finals_start: DateTime<Utc>,
    pub grand_finals_end: DateTime<Utc>,
    pub concluded_at: Option<DateTime<Utc>>,
    pub shop_unlock_at: Option<DateTime<Utc>>,
}

pub fn fncs_major_event_id(year: i32, month: u32) -> String {
    format!("fncs_major_{year:04}_{month:02}")
}

pub fn monthly_cup_event_id(year: i32, month: u32) -> String {
    format!("monthly_cup_{year:04}_{month:02}")
}

fn month_start_utc(year: i32, month: u32) -> DateTime<Utc> {
    let year = year.max(1970);
    let month = month.clamp(1, 12);
    let date = NaiveDate::from_ymd_opt(year, month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid fallback date"));
    Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
}

fn add_months(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let month = month.clamp(1, 12) as i32;
    let total = year.saturating_mul(12).saturating_add(month - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

fn schedule_event(kind: &str, year: i32, month: u32, chapter: u32) -> FncsEvent {
    let year = year.max(1970);
    let month = month.clamp(1, 12);
    let start = month_start_utc(year, month);
    let open_qualifiers_end = start + Duration::days(7);
    let semifinals_end = start + Duration::days(14);
    let grand_finals_end = start + Duration::days(17);
    let unlock = grand_finals_end + Duration::seconds(FNCS_EXCLUSIVITY_SECONDS);
    let season_key = format!("{year:04}_{month:02}");
    let is_major = kind == EVENT_KIND_FNCS_MAJOR;
    let event_id = if is_major {
        fncs_major_event_id(year, month)
    } else {
        monthly_cup_event_id(year, month)
    };
    let (name, prize_vbucks, bundle_id) = if is_major {
        (
            format!("FNCS Major {year:04}-{month:02}"),
            FNCS_GRAND_FINALS_PRIZE_VBUCKS,
            if chapter > 0 {
                format!("fncs_major_ch{chapter}")
            } else {
                "fncs_major_selectable".to_string()
            },
        )
    } else {
        (
            format!("Monthly Cup {year:04}-{month:02}"),
            MONTHLY_CUP_PRIZE_VBUCKS,
            if chapter > 0 {
                format!("cup_exclusive_ch{chapter}")
            } else {
                "cup_exclusive_selectable".to_string()
            },
        )
    };
    FncsEvent {
        event_id,
        kind: kind.to_string(),
        chapter,
        name,
        season_key,
        bundle_id,
        prize_vbucks,
        status: "scheduled".to_string(),
        phase: "upcoming".to_string(),
        starts_at: start,
        open_qualifiers_start: start,
        open_qualifiers_end,
        semifinals_start: open_qualifiers_end,
        semifinals_end,
        grand_finals_start: semifinals_end,
        grand_finals_end,
        concluded_at: Some(grand_finals_end),
        shop_unlock_at: Some(unlock),
    }
}

/// Schedule for one FNCS Major month (cross-chapter / bundle resolved per
/// client). `chapter == 0` means selectable by build or chapter preference.
pub fn fncs_major_event(year: i32, month: u32, chapter: u32) -> FncsEvent {
    schedule_event(EVENT_KIND_FNCS_MAJOR, year, month, chapter)
}

pub fn monthly_cup_event(year: i32, month: u32, chapter: u32) -> FncsEvent {
    schedule_event(EVENT_KIND_MONTHLY_CUP, year, month, chapter)
}

pub fn fncs_major_schedule(year: i32, month: u32) -> FncsEvent {
    fncs_major_event(year, month, 0)
}

pub fn monthly_cup_schedule(year: i32, month: u32) -> FncsEvent {
    monthly_cup_event(year, month, 0)
}

/// Current phase at `now`.
pub fn phase_at(event: &FncsEvent, now: DateTime<Utc>) -> &'static str {
    if now < event.open_qualifiers_start {
        "upcoming"
    } else if now < event.open_qualifiers_end {
        STAGE_OPEN_QUALIFIERS
    } else if now < event.semifinals_end {
        STAGE_SEMIFINALS
    } else if now <= event.grand_finals_end {
        STAGE_GRAND_FINALS
    } else {
        "concluded"
    }
}

/// Return a copy with live phase/status fields for API output.
pub fn event_with_live_phase(mut event: FncsEvent, now: DateTime<Utc>) -> FncsEvent {
    let phase = phase_at(&event, now);
    event.phase = phase.to_string();
    if event.status != "finalized" {
        event.status = match phase {
            "upcoming" => "scheduled".to_string(),
            "concluded" => "concluded".to_string(),
            _ => "live".to_string(),
        };
    }
    event
}

pub fn fncs_major_event_for_time(now: DateTime<Utc>, chapter: u32) -> FncsEvent {
    fncs_major_event(now.year(), now.month(), chapter)
}

pub fn monthly_cup_event_for_time(now: DateTime<Utc>, chapter: u32) -> FncsEvent {
    monthly_cup_event(now.year(), now.month(), chapter)
}

pub fn next_fncs_major(now: DateTime<Utc>, chapter: u32) -> FncsEvent {
    let (y, m) = add_months(now.year(), now.month(), 1);
    fncs_major_event(y, m, chapter)
}

pub fn upcoming_fncs_majors(now: DateTime<Utc>, count: u32, chapter: u32) -> Vec<FncsEvent> {
    let mut out = Vec::new();
    for i in 0..count.max(1) {
        let (y, m) = add_months(now.year(), now.month(), i as i32);
        out.push(fncs_major_event(y, m, chapter));
    }
    out
}

pub fn major_calendar(
    now: DateTime<Utc>,
    months_before: i32,
    months_after: u32,
    chapter: u32,
) -> Vec<FncsEvent> {
    let mut out = Vec::new();
    for delta in -months_before.max(0)..=months_after as i32 {
        let (y, m) = add_months(now.year(), now.month(), delta);
        out.push(fncs_major_event(y, m, chapter));
    }
    out.sort_by_key(|e| e.starts_at);
    out
}

/// All FNCS Major + Monthly Cup calendar events around `now`, with persisted
/// database rows taking precedence so finalized/prize-locked events win.
pub fn events_for_calendar(db: &DbPool, now: DateTime<Utc>, chapter: u32) -> Vec<FncsEvent> {
    let stored = load_all_events(db).unwrap_or_default();
    let by_id: HashMap<String, FncsEvent> = stored
        .into_iter()
        .map(|event| (event.event_id.clone(), event))
        .collect();
    let mut out = Vec::new();
    for delta in -1..=2_i32 {
        let (y, m) = add_months(now.year(), now.month(), delta);
        for event in [
            fncs_major_event(y, m, chapter),
            monthly_cup_event(y, m, chapter),
        ] {
            let chosen = by_id.get(&event.event_id).cloned().unwrap_or(event);
            out.push(event_with_live_phase(chosen, now));
        }
    }
    out.sort_by(|a, b| {
        b.starts_at
            .cmp(&a.starts_at)
            .then_with(|| a.kind.cmp(&b.kind))
    });
    out
}

/// Parse `fncs_major_YYYY_MM` or `monthly_cup_YYYY_MM`.
pub fn parse_event_id(event_id: &str) -> Result<(String, i32, u32), String> {
    let trimmed = event_id.trim();
    let (kind, rest) = if let Some(rest) = trimmed.strip_prefix("fncs_major_") {
        (EVENT_KIND_FNCS_MAJOR, rest)
    } else if let Some(rest) = trimmed.strip_prefix("monthly_cup_") {
        (EVENT_KIND_MONTHLY_CUP, rest)
    } else {
        return Err(format!(
            "Invalid event id '{event_id}': expected fncs_major_YYYY_MM or monthly_cup_YYYY_MM"
        ));
    };
    let (year_raw, month_raw) = rest
        .split_once('_')
        .ok_or_else(|| format!("Invalid event id '{event_id}': expected YYYY_MM"))?;
    if year_raw.len() != 4 || month_raw.len() != 2 {
        return Err(format!(
            "Invalid event id '{event_id}': expected zero-padded YYYY_MM"
        ));
    }
    let year: i32 = year_raw
        .parse()
        .map_err(|_| format!("Invalid year in event id '{event_id}'"))?;
    let month: u32 = month_raw
        .parse()
        .map_err(|_| format!("Invalid month in event id '{event_id}'"))?;
    if year < 1970 || !(1..=12).contains(&month) {
        return Err(format!(
            "Event id '{event_id}' is outside the valid calendar"
        ));
    }
    Ok((kind.to_string(), year, month))
}

pub fn event_id_for(kind: &str, year: i32, month: u32) -> String {
    if kind == EVENT_KIND_MONTHLY_CUP {
        monthly_cup_event_id(year, month)
    } else {
        fncs_major_event_id(year, month)
    }
}

// ---------------------------------------------------------------------------
// Chapter selection
// ---------------------------------------------------------------------------

/// Parse a chapter preference (`auto` or a 1-based chapter number). Any
/// positive chapter is accepted so future chapters need no code change.
pub fn parse_chapter_preference(raw: &str) -> Result<Option<u32>, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "auto" || trimmed == "default" {
        return Ok(None);
    }
    let cleaned = trimmed
        .trim_start_matches("chapter")
        .trim_start_matches("ch")
        .trim_start_matches('#')
        .trim();
    let chapter: u32 = cleaned.parse().map_err(|_| {
        format!("Invalid chapter '{raw}'. Use auto or a chapter number (1..7 or newer).")
    })?;
    if chapter == 0 {
        return Err("Chapter must be 1 or newer.".to_string());
    }
    Ok(Some(chapter))
}

/// Parse the lobby/Discord command `/fncs select-chapter <1..7|auto>`.
pub fn parse_select_chapter_command(input: &str) -> Result<Option<u32>, String> {
    let trimmed = input.trim().trim_start_matches('/');
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let argument = match tokens.as_slice() {
        [cmd, selector, arg]
            if cmd.eq_ignore_ascii_case("fncs")
                && selector.eq_ignore_ascii_case("select-chapter") =>
        {
            *arg
        }
        [cmd, selector, arg]
            if cmd.eq_ignore_ascii_case("fncs")
                && selector.eq_ignore_ascii_case("select_chapter") =>
        {
            *arg
        }
        [selector, arg]
            if selector.eq_ignore_ascii_case("select-chapter")
                || selector.eq_ignore_ascii_case("select_chapter") =>
        {
            *arg
        }
        _ => return Err("Invalid command. Use /fncs select-chapter <1..7|auto>.".to_string()),
    };
    parse_chapter_preference(argument)
}

pub fn chapter_from_build_or_default(build: Option<&str>) -> u32 {
    build.and_then(chapter_for_build).unwrap_or(1).max(1)
}

pub fn resolve_chapter_selection(build: Option<&str>, preference: &str) -> Result<u32, String> {
    match parse_chapter_preference(preference)? {
        Some(chapter) => Ok(chapter),
        None => Ok(chapter_from_build_or_default(build)),
    }
}

pub fn preference_storage_string(preference: Option<u32>) -> String {
    preference
        .map(|c| c.to_string())
        .unwrap_or_else(|| "auto".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterPreference {
    pub account_id: String,
    pub preference: String,
    pub chapter: Option<u32>,
}

fn validate_player_account(account_id: &str) -> Result<String, String> {
    let trimmed = account_id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("Invalid account id.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@' | '+'))
    {
        return Err("Invalid account id characters.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn set_chapter_preference(
    db: &DbPool,
    account_id: &str,
    preference: &str,
) -> Result<ChapterPreference, String> {
    let account_id = validate_player_account(account_id)?;
    let parsed = parse_chapter_preference(preference)?;
    let stored = preference_storage_string(parsed);
    let now = Utc::now().to_rfc3339();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO fncs_chapter_prefs (account_id, chapter_preference, updated_at) \
             VALUES (?1, ?2, ?3) ON CONFLICT(account_id) DO UPDATE SET \
             chapter_preference = excluded.chapter_preference, updated_at = excluded.updated_at",
            params![account_id, stored, now],
        )
        .map_err(|e| format!("chapter preference write failed: {e}"))?;
        Ok(())
    })?;
    Ok(ChapterPreference {
        account_id,
        preference: stored,
        chapter: parsed,
    })
}

pub fn get_chapter_preference(db: &DbPool, account_id: &str) -> Result<String, String> {
    let account_id = validate_player_account(account_id)?;
    db.with_read(|conn| {
        let raw: Option<String> = conn
            .query_row(
                "SELECT chapter_preference FROM fncs_chapter_prefs WHERE account_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("chapter preference read failed: {e}"))?;
        Ok(raw.unwrap_or_else(|| "auto".to_string()))
    })
}

pub fn effective_chapter(
    db: &DbPool,
    account_id: &str,
    build: Option<&str>,
) -> Result<u32, String> {
    let pref = get_chapter_preference(db, account_id)?;
    resolve_chapter_selection(build, &pref)
}

// ---------------------------------------------------------------------------
// SQLite event persistence
// ---------------------------------------------------------------------------

const EVENT_COLUMNS: &str = "event_id, kind, chapter, name, season_key, bundle_id, prize_vbucks, \
status, phase, starts_at, open_qualifiers_start, open_qualifiers_end, semifinals_start, \
semifinals_end, grand_finals_start, grand_finals_end, concluded_at, shop_unlock_at";

fn parse_utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_optional_utc(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.map(|s| parse_utc(&s))
}

fn event_from_row(row: &Row<'_>) -> rusqlite::Result<FncsEvent> {
    let chapter: i64 = row.get(2)?;
    let prize_vbucks: i64 = row.get(6)?;
    let concluded_raw: Option<String> = row.get(16)?;
    let unlock_raw: Option<String> = row.get(17)?;
    Ok(FncsEvent {
        event_id: row.get(0)?,
        kind: row.get(1)?,
        chapter: chapter.max(0) as u32,
        name: row.get(3)?,
        season_key: row.get(4)?,
        bundle_id: row.get(5)?,
        prize_vbucks,
        status: row.get(7)?,
        phase: row.get(8)?,
        starts_at: parse_utc(&row.get::<_, String>(9)?),
        open_qualifiers_start: parse_utc(&row.get::<_, String>(10)?),
        open_qualifiers_end: parse_utc(&row.get::<_, String>(11)?),
        semifinals_start: parse_utc(&row.get::<_, String>(12)?),
        semifinals_end: parse_utc(&row.get::<_, String>(13)?),
        grand_finals_start: parse_utc(&row.get::<_, String>(14)?),
        grand_finals_end: parse_utc(&row.get::<_, String>(15)?),
        concluded_at: parse_optional_utc(concluded_raw),
        shop_unlock_at: parse_optional_utc(unlock_raw),
    })
}

fn save_event(db: &DbPool, event: &FncsEvent) -> Result<(), String> {
    let now = Utc::now().to_rfc3339();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO fncs_events (event_id, kind, chapter, name, season_key, bundle_id, \
             prize_vbucks, status, phase, starts_at, open_qualifiers_start, open_qualifiers_end, \
             semifinals_start, semifinals_end, grand_finals_start, grand_finals_end, \
             concluded_at, shop_unlock_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, \
             ?17, ?18, ?19, ?19) \
             ON CONFLICT(event_id) DO UPDATE SET kind = excluded.kind, chapter = excluded.chapter, \
             name = excluded.name, season_key = excluded.season_key, bundle_id = excluded.bundle_id, \
             prize_vbucks = excluded.prize_vbucks, status = excluded.status, phase = excluded.phase, \
             starts_at = excluded.starts_at, open_qualifiers_start = excluded.open_qualifiers_start, \
             open_qualifiers_end = excluded.open_qualifiers_end, \
             semifinals_start = excluded.semifinals_start, semifinals_end = excluded.semifinals_end, \
             grand_finals_start = excluded.grand_finals_start, \
             grand_finals_end = excluded.grand_finals_end, concluded_at = excluded.concluded_at, \
             shop_unlock_at = excluded.shop_unlock_at, updated_at = excluded.updated_at",
            params![
                event.event_id,
                event.kind,
                event.chapter as i64,
                event.name,
                event.season_key,
                event.bundle_id,
                event.prize_vbucks,
                event.status,
                event.phase,
                event.starts_at.to_rfc3339(),
                event.open_qualifiers_start.to_rfc3339(),
                event.open_qualifiers_end.to_rfc3339(),
                event.semifinals_start.to_rfc3339(),
                event.semifinals_end.to_rfc3339(),
                event.grand_finals_start.to_rfc3339(),
                event.grand_finals_end.to_rfc3339(),
                event.concluded_at.map(|d| d.to_rfc3339()),
                event.shop_unlock_at.map(|d| d.to_rfc3339()),
                now,
            ],
        )
        .map_err(|e| format!("event save failed: {e}"))?;
        Ok(())
    })
}

pub fn load_event(db: &DbPool, event_id: &str) -> Result<Option<FncsEvent>, String> {
    db.with_read(|conn| {
        let sql = format!("SELECT {EVENT_COLUMNS} FROM fncs_events WHERE event_id = ?1");
        conn.query_row(&sql, params![event_id], event_from_row)
            .optional()
            .map_err(|e| format!("event read failed: {e}"))
    })
}

pub fn load_all_events(db: &DbPool) -> Result<Vec<FncsEvent>, String> {
    db.with_read(|conn| {
        let sql = format!("SELECT {EVENT_COLUMNS} FROM fncs_events ORDER BY starts_at ASC");
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("event list prepare failed: {e}"))?;
        let rows = stmt
            .query_map([], event_from_row)
            .map_err(|e| format!("event list query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("event row failed: {e}"))?);
        }
        Ok(out)
    })
}

/// Load an event row, or create its deterministic calendar row on first use.
pub fn get_or_create_event(db: &DbPool, event_id: &str) -> Result<FncsEvent, String> {
    if let Some(event) = load_event(db, event_id)? {
        return Ok(event);
    }
    let (kind, year, month) = parse_event_id(event_id)?;
    let event = if kind == EVENT_KIND_MONTHLY_CUP {
        monthly_cup_event(year, month, 0)
    } else {
        fncs_major_event(year, month, 0)
    };
    save_event(db, &event)?;
    Ok(event)
}

// ---------------------------------------------------------------------------
// Score submission and human-only leaderboards
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScoreSubmission {
    #[serde(default)]
    pub event_id: String,
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub game_index: Option<u32>,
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
    #[serde(default)]
    pub chapter: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreResponse {
    pub accepted: bool,
    pub event_id: String,
    pub stage: String,
    pub stage_display_name: String,
    pub game_index: u32,
    pub max_games: u32,
    pub placement: u32,
    pub eliminations: u32,
    pub placement_points: i64,
    pub elimination_points: i64,
    pub total_points: i64,
    pub is_bot: bool,
    pub human_only_leaderboard: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardEntry {
    pub rank: usize,
    pub account_id: String,
    pub display_name: String,
    pub total_points: i64,
    pub placement_points: i64,
    pub elimination_points: i64,
    pub eliminations: i64,
    pub games_played: i64,
    pub best_placement: i64,
    pub wins: i64,
}

pub fn submit_score(
    db: &DbPool,
    event_id: &str,
    submission: &ScoreSubmission,
    _now: DateTime<Utc>,
) -> Result<ScoreResponse, String> {
    let event = get_or_create_event(db, event_id)?;
    if event.status == "finalized" {
        return Err("Event is finalized; scores are locked.".to_string());
    }
    let stage = if submission.stage.trim().is_empty() {
        STAGE_OPEN_QUALIFIERS
    } else {
        normalize_stage(&submission.stage)
            .ok_or_else(|| format!("Unknown stage '{}'.", submission.stage))?
    };
    let account_id = validate_player_account(&submission.account_id)?;
    if !(1..=100).contains(&submission.placement) {
        return Err("Placement must be between 1 and 100.".to_string());
    }
    let game_index = submission.game_index.unwrap_or(1).max(1);
    let max_games = stage_max_games(stage);
    if game_index > max_games {
        return Err(format!(
            "{} are limited to {max_games} games.",
            stage_display_name(stage)
        ));
    }
    if game_index > 100 {
        return Err("Game index is too large.".to_string());
    }
    let eliminations = submission.eliminations;
    let (placement_pts, elim_pts, total_pts) = score_game(submission.placement, eliminations);
    let display_name = submission
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&account_id)
        .to_string();
    let now = Utc::now().to_rfc3339();
    let is_bot_int = i64::from(submission.is_bot);
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO fncs_standings (event_id, stage, game_index, game_count, account_id, \
             display_name, placement, eliminations, placement_points, elimination_points, \
             total_points, is_bot, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13) \
             ON CONFLICT(event_id, stage, account_id, game_index) DO UPDATE SET \
             display_name = excluded.display_name, placement = excluded.placement, \
             eliminations = excluded.eliminations, placement_points = excluded.placement_points, \
             elimination_points = excluded.elimination_points, total_points = excluded.total_points, \
             is_bot = excluded.is_bot, game_count = excluded.game_count, \
             updated_at = excluded.updated_at",
            params![
                event_id,
                stage,
                game_index as i64,
                max_games as i64,
                account_id,
                display_name,
                submission.placement as i64,
                eliminations as i64,
                placement_pts,
                elim_pts,
                total_pts,
                is_bot_int,
                now,
            ],
        )
        .map_err(|e| format!("score write failed: {e}"))?;
        Ok(())
    })?;
    Ok(ScoreResponse {
        accepted: true,
        event_id: event_id.to_string(),
        stage: stage.to_string(),
        stage_display_name: stage_display_name(stage).to_string(),
        game_index,
        max_games,
        placement: submission.placement,
        eliminations,
        placement_points: placement_pts,
        elimination_points: elim_pts,
        total_points: total_pts,
        is_bot: submission.is_bot,
        human_only_leaderboard: true,
    })
}

/// Human-only leaderboard. Bots are stored with `is_bot = 1` for auditability
/// but are filtered out of every query and can never win prizes.
pub fn leaderboard(
    db: &DbPool,
    event_id: &str,
    stage: &str,
    limit: usize,
) -> Result<Vec<LeaderboardEntry>, String> {
    let stage = normalize_stage(stage).ok_or_else(|| format!("Unknown stage '{stage}'."))?;
    let limit = limit.clamp(1, 1000) as i64;
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT account_id, MAX(display_name), SUM(total_points), SUM(placement_points), \
                 SUM(elimination_points), SUM(eliminations), COUNT(*), MIN(placement), \
                 SUM(CASE WHEN placement = 1 THEN 1 ELSE 0 END) \
                 FROM fncs_standings WHERE event_id = ?1 AND stage = ?2 AND is_bot = 0 \
                 GROUP BY account_id \
                 ORDER BY SUM(total_points) DESC, SUM(eliminations) DESC, \
                 MIN(placement) ASC, account_id ASC LIMIT ?3",
            )
            .map_err(|e| format!("leaderboard prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![event_id, stage, limit], |row| {
                let total: i64 = row.get(2)?;
                let placement_pts: i64 = row.get(3)?;
                let elim_pts: i64 = row.get(4)?;
                let eliminations: i64 = row.get(5)?;
                let games: i64 = row.get(6)?;
                let best_placement: i64 = row.get(7)?;
                let wins: i64 = row.get(8)?;
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    total,
                    placement_pts,
                    elim_pts,
                    eliminations,
                    games,
                    best_placement,
                    wins,
                ))
            })
            .map_err(|e| format!("leaderboard query failed: {e}"))?;
        let mut out: Vec<LeaderboardEntry> = Vec::new();
        for row in rows {
            let (
                account_id,
                display_name,
                total_points,
                placement_points,
                elimination_points,
                eliminations,
                games_played,
                best_placement,
                wins,
            ) = row.map_err(|e| format!("leaderboard row failed: {e}"))?;
            out.push(LeaderboardEntry {
                rank: out.len() + 1,
                account_id,
                display_name,
                total_points,
                placement_points,
                elimination_points,
                eliminations,
                games_played,
                best_placement,
                wins,
            });
        }
        Ok(out)
    })
}

pub fn grand_finals_leaderboard(
    db: &DbPool,
    event_id: &str,
    limit: usize,
) -> Result<Vec<LeaderboardEntry>, String> {
    leaderboard(db, event_id, STAGE_GRAND_FINALS, limit)
}

// ---------------------------------------------------------------------------
// Exclusivity, vault grants, and finalization
// ---------------------------------------------------------------------------

pub fn shop_unlock_time(concluded_at: DateTime<Utc>) -> DateTime<Utc> {
    concluded_at + Duration::seconds(FNCS_EXCLUSIVITY_SECONDS)
}

/// Scheduled or finalized shop unlock instant for an event.
pub fn event_shop_unlock_at(event: &FncsEvent) -> DateTime<Utc> {
    event
        .shop_unlock_at
        .or_else(|| event.concluded_at.map(shop_unlock_time))
        .unwrap_or_else(|| shop_unlock_time(event.grand_finals_end))
}

/// Scheduled or finalized conclusion instant for an event.
pub fn event_concluded_at(event: &FncsEvent) -> DateTime<Utc> {
    event.concluded_at.unwrap_or(event.grand_finals_end)
}

pub fn is_event_shop_unlocked(event: &FncsEvent, now: DateTime<Utc>) -> bool {
    now >= event_shop_unlock_at(event)
}

pub fn exclusivity_remaining_seconds(event: &FncsEvent, now: DateTime<Utc>) -> i64 {
    (event_shop_unlock_at(event) - now).num_seconds().max(0)
}

fn timestamp_plus_7d(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::seconds(FNCS_EXCLUSIVITY_SECONDS)
}

fn has_grant(
    db: &DbPool,
    account_id: &str,
    event_id: &str,
    bundle_id: &str,
    grant_kind: &str,
) -> Result<bool, String> {
    db.with_read(|conn| {
        conn.query_row(
            "SELECT 1 FROM fncs_grants WHERE account_id = ?1 AND event_id = ?2 \
             AND bundle_id = ?3 AND grant_kind = ?4",
            params![account_id, event_id, bundle_id, grant_kind],
            |_| Ok(true),
        )
        .optional()
        .map(|v| v.unwrap_or(false))
        .map_err(|e| format!("grant lookup failed: {e}"))
    })
}

#[allow(clippy::too_many_arguments)]
fn record_grant(
    db: &DbPool,
    account_id: &str,
    event_id: &str,
    bundle_id: &str,
    grant_kind: &str,
    template_ids: &[String],
    vbucks: i64,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let templates_json = serde_json::to_string(template_ids)
        .map_err(|e| format!("grant templates serialize failed: {e}"))?;
    db.with_tx(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO fncs_grants (account_id, event_id, bundle_id, grant_kind, \
             template_ids_json, vbucks, granted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                account_id,
                event_id,
                bundle_id,
                grant_kind,
                templates_json,
                vbucks,
                now.to_rfc3339(),
            ],
        )
        .map_err(|e| format!("grant record failed: {e}"))?;
        Ok(())
    })
}

fn add_templates_to_vault(
    vault: &mut project_r_shared::AccountVault,
    template_ids: &[String],
    attributes: &Value,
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
                        attributes: attributes.clone(),
                        quantity: 1,
                    },
                );
                added.push(tid.clone());
            }
        }
        if !added.is_empty() || !template_ids.is_empty() {
            athena.rvn += 1;
            athena.command_revision += 1;
            athena.updated = now;
        }
    }
    added
}

/// Grant a bundle's true item IDs (and optional V-Bucks) into the SQLite
/// account vault. Idempotent per `(account_id, event_id, bundle_id, kind)`.
#[allow(clippy::too_many_arguments)]
pub fn grant_bundle_to_vault(
    store: &VaultStore,
    account_id: &str,
    event_id: &str,
    bundle: &FncsBundle,
    grant_kind: &str,
    include_champion_exclusives: bool,
    vbucks: i64,
    now: DateTime<Utc>,
) -> Result<(Vec<String>, i64, bool), String> {
    let account_id = validate_player_account(account_id)?;
    let db = store.db();
    if has_grant(db, &account_id, event_id, &bundle.bundle_id, grant_kind)? {
        return Ok((Vec::new(), 0, true));
    }
    let mut templates: Vec<String> = if include_champion_exclusives {
        bundle.template_ids.clone()
    } else {
        sellable_template_ids(bundle)
    };
    if include_champion_exclusives {
        for tid in &bundle.champion_exclusive_template_ids {
            if !templates.contains(tid) {
                templates.push(tid.clone());
            }
        }
        // 1st-place FNCS Grand Finals champions receive every Axe/Blade of
        // Champions variant; these templates are never sold in the shop.
        for tid in cosmetics_sync::PERMANENT_CHAMPION_EXCLUSIVE_TEMPLATES {
            if !templates.iter().any(|t| t.eq_ignore_ascii_case(tid)) {
                templates.push((*tid).to_string());
            }
        }
    }
    let mut seen = BTreeSet::new();
    templates.retain(|t| seen.insert(t.to_ascii_lowercase()));
    let attributes = json!({
        "item_seen": false,
        "granted_via": grant_kind,
        "fncs_event_id": event_id,
        "granted_at": now.to_rfc3339(),
    });
    let templates_for_closure = templates.clone();
    let attributes_for_closure = attributes.clone();
    store.mutate_account(&account_id, move |vault| {
        add_templates_to_vault(vault, &templates_for_closure, &attributes_for_closure, now);
        if vbucks > 0 {
            vault.vbucks = vault.vbucks.saturating_add(vbucks);
            if let Some(cc) = vault.profiles.get_mut("common_core") {
                if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                    mtx.quantity = vault.vbucks;
                }
                cc.rvn += 1;
                cc.command_revision += 1;
                cc.updated = now;
            }
        }
        Ok(())
    })?;
    record_grant(
        db,
        &account_id,
        event_id,
        &bundle.bundle_id,
        grant_kind,
        &templates,
        vbucks,
        now,
    )?;
    Ok((templates, vbucks, false))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinalizeOutcome {
    pub event_id: String,
    pub kind: String,
    pub chapter: u32,
    pub bundle_id: String,
    pub bundle_name: String,
    pub champion_account_id: Option<String>,
    pub champion_display_name: Option<String>,
    pub prize_vbucks: i64,
    pub granted_template_ids: Vec<String>,
    pub exclusive_template_ids: Vec<String>,
    pub already_finalized: bool,
    #[serde(default)]
    pub prize_payouts: Vec<PlacementPrizePayout>,
    pub concluded_at: DateTime<Utc>,
    pub shop_unlock_at: DateTime<Utc>,
    pub exclusivity_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlacementPrizePayout {
    pub account_id: String,
    pub display_name: String,
    pub stage: String,
    pub placement: u32,
    pub grant_kind: String,
    pub prize_key: String,
    pub vbucks: i64,
}

/// Grant V-Bucks-only placement/milestone prize idempotently.
fn grant_placement_prize(
    store: &VaultStore,
    account_id: &str,
    event_id: &str,
    prize_key: &str,
    grant_kind: &str,
    vbucks: i64,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    if vbucks <= 0 {
        return Ok(false);
    }
    let db = store.db();
    if has_grant(db, account_id, event_id, prize_key, grant_kind)? {
        return Ok(false);
    }
    let _ = store.get_or_create_account(account_id, account_id);
    store.mutate_account(account_id, move |vault| {
        vault.vbucks = vault.vbucks.saturating_add(vbucks);
        if let Some(cc) = vault.profiles.get_mut("common_core") {
            if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                mtx.quantity = vault.vbucks;
            }
            cc.rvn += 1;
            cc.command_revision += 1;
            cc.updated = now;
        }
        vault.updated_at = now;
        Ok(())
    })?;
    record_grant(
        db,
        account_id,
        event_id,
        prize_key,
        grant_kind,
        &[],
        vbucks,
        now,
    )?;
    Ok(true)
}

/// Pay Grand Finals placements 2nd-25th and Qualifier/Semifinal milestone
/// prizes to human players only. Returns the list of newly paid payouts.
fn pay_placement_prizes(
    store: &VaultStore,
    event: &FncsEvent,
    now: DateTime<Utc>,
) -> Result<Vec<PlacementPrizePayout>, String> {
    let db = store.db();
    let mut payouts = Vec::new();
    // Grand Finals: 1st is paid through the champion bundle grant; pay 2..25.
    let gf_board = grand_finals_leaderboard(db, &event.event_id, 25)?;
    for (idx, entry) in gf_board.iter().enumerate() {
        let placement = (idx + 1) as u32;
        if placement == 1 {
            continue;
        }
        let vbucks = grand_finals_placement_vbucks(placement);
        if vbucks <= 0 {
            continue;
        }
        let prize_key = format!("gf_place_{placement}");
        if grant_placement_prize(
            store,
            &entry.account_id,
            &event.event_id,
            &prize_key,
            "placement_prize",
            vbucks,
            now,
        )? {
            payouts.push(PlacementPrizePayout {
                account_id: entry.account_id.clone(),
                display_name: entry.display_name.clone(),
                stage: STAGE_GRAND_FINALS.to_string(),
                placement,
                grant_kind: "placement_prize".to_string(),
                prize_key,
                vbucks,
            });
        }
    }
    for (stage, prefix) in [(STAGE_OPEN_QUALIFIERS, "oq"), (STAGE_SEMIFINALS, "sf")] {
        let board = leaderboard(db, &event.event_id, stage, 25)?;
        for (idx, entry) in board.iter().enumerate() {
            let placement = (idx + 1) as u32;
            let vbucks = stage_milestone_vbucks(stage, placement);
            if vbucks <= 0 {
                continue;
            }
            let prize_key = format!("{prefix}_place_{placement}");
            if grant_placement_prize(
                store,
                &entry.account_id,
                &event.event_id,
                &prize_key,
                "stage_milestone",
                vbucks,
                now,
            )? {
                payouts.push(PlacementPrizePayout {
                    account_id: entry.account_id.clone(),
                    display_name: entry.display_name.clone(),
                    stage: stage.to_string(),
                    placement,
                    grant_kind: "stage_milestone".to_string(),
                    prize_key,
                    vbucks,
                });
            }
        }
    }
    Ok(payouts)
}

type ExistingGrantOutcome = (Option<String>, Vec<String>, i64);

fn existing_grant_outcome(
    db: &DbPool,
    event: &FncsEvent,
) -> Result<Option<ExistingGrantOutcome>, String> {
    db.with_read(|conn| {
        let grant = conn
            .query_row(
                "SELECT account_id, template_ids_json, vbucks FROM fncs_grants \
                 WHERE event_id = ?1 AND grant_kind IN ('champion', 'monthly_cup') \
                 ORDER BY granted_at ASC LIMIT 1",
                params![event.event_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("grant outcome read failed: {e}"))?;
        Ok(grant.map(|(account, tpl, vb)| {
            let templates: Vec<String> = serde_json::from_str(&tpl).unwrap_or_default();
            (Some(account), templates, vb)
        }))
    })
}

fn finalize_chapter(
    db: &DbPool,
    event: &FncsEvent,
    champion_account: Option<&str>,
    chapter_override: Option<u32>,
) -> u32 {
    if let Some(c) = chapter_override {
        return c.max(1);
    }
    if let Some(account) = champion_account {
        if let Ok(pref) = get_chapter_preference(db, account) {
            if let Ok(Some(c)) = parse_chapter_preference(&pref) {
                return c.max(1);
            }
        }
    }
    if event.chapter > 0 {
        event.chapter
    } else {
        1
    }
}

/// Finalize an event: lock in the human champion, grant the 1st-place prize
/// (50,000 V-Bucks + all bundle items, and Axe/Blade of Champions for FNCS
/// Majors), and start the exact 7-day (`604800s`) shop exclusivity window.
pub fn finalize_event(
    store: &VaultStore,
    event_id: &str,
    now: DateTime<Utc>,
    chapter_override: Option<u32>,
) -> Result<FinalizeOutcome, String> {
    let db = store.db();
    let mut event = get_or_create_event(db, event_id)?;
    let was_previously_finalized = event.status == "finalized"
        && event.concluded_at.is_some()
        && event.shop_unlock_at.is_some();
    let (champion_account, champion_display, granted_templates, prize_paid, mut prize_payouts) =
        if was_previously_finalized {
            let existing = existing_grant_outcome(db, &event)?;
            match existing {
                Some((account, templates, vb)) => {
                    let display = account.as_ref().and_then(|a| {
                        db.with_read(|conn| {
                            conn.query_row(
                                "SELECT display_name FROM fncs_standings WHERE event_id = ?1 \
                                 AND account_id = ?2 ORDER BY total_points DESC LIMIT 1",
                                params![event.event_id, a],
                                |row| row.get::<_, String>(0),
                            )
                            .optional()
                            .map_err(|e| format!("champion display read failed: {e}"))
                        })
                        .ok()
                        .flatten()
                    });
                    (account, display, templates, vb, Vec::new())
                }
                None => (None, None, Vec::new(), 0, Vec::new()),
            }
        } else {
            let board = grand_finals_leaderboard(db, event_id, 1)?;
            let champion = board.first().cloned();
            let resolved_chapter = finalize_chapter(
                db,
                &event,
                champion.as_ref().map(|c| c.account_id.as_str()),
                chapter_override,
            );
            let bundle_kind = if event.kind == EVENT_KIND_MONTHLY_CUP {
                BUNDLE_KIND_CUP_EXCLUSIVE
            } else {
                BUNDLE_KIND_FNCS_MAJOR
            };
            let mut bundle =
                cosmetics_sync::primary_bundle_for_chapter(resolved_chapter, bundle_kind)
                    .ok_or_else(|| "No FNCS bundle available for this chapter.".to_string())?;
            bundle.chapter = resolved_chapter;
            let is_major = event.kind == EVENT_KIND_FNCS_MAJOR;
            let mut granted = Vec::new();
            let mut paid = 0i64;
            if let Some(champ) = &champion {
                let grant_kind = if is_major { "champion" } else { "monthly_cup" };
                let (templates, vbucks, already) = grant_bundle_to_vault(
                    store,
                    &champ.account_id,
                    event_id,
                    &bundle,
                    grant_kind,
                    is_major,
                    event.prize_vbucks,
                    now,
                )?;
                if !already {
                    granted = templates;
                    paid = vbucks;
                }
            }
            event.chapter = resolved_chapter;
            event.status = "finalized".to_string();
            event.phase = "concluded".to_string();
            event.concluded_at = Some(now);
            event.shop_unlock_at = Some(timestamp_plus_7d(now));
            event.bundle_id = bundle.bundle_id.clone();
            save_event(db, &event)?;
            // Pay 2nd-25th Grand Finals prizes and Qualifier/Semifinal
            // milestone V-Bucks to human players only (idempotent).
            let payouts = pay_placement_prizes(store, &event, now)?;
            (
                champion.as_ref().map(|c| c.account_id.clone()),
                champion.as_ref().map(|c| c.display_name.clone()),
                granted,
                paid,
                payouts,
            )
        };

    let resolved_chapter =
        finalize_chapter(db, &event, champion_account.as_deref(), chapter_override);
    let bundle_kind = if event.kind == EVENT_KIND_MONTHLY_CUP {
        BUNDLE_KIND_CUP_EXCLUSIVE
    } else {
        BUNDLE_KIND_FNCS_MAJOR
    };
    let bundle = cosmetics_sync::primary_bundle_for_chapter(resolved_chapter, bundle_kind)
        .unwrap_or(FncsBundle {
            bundle_id: format!("bundle_ch{resolved_chapter}"),
            kind: bundle_kind.to_string(),
            chapter: resolved_chapter,
            name: format!("Chapter {resolved_chapter} FNCS Bundle"),
            set_backend_value: "FNCS".to_string(),
            template_ids: Vec::new(),
            champion_exclusive_template_ids: Vec::new(),
            aliases: Vec::new(),
            source: "fallback".to_string(),
            items: Vec::new(),
        });
    let exclusive_templates: Vec<String> = if event.kind == EVENT_KIND_FNCS_MAJOR {
        let mut list: Vec<String> = bundle.champion_exclusive_template_ids.clone();
        for tid in bundle.template_ids.iter() {
            if is_permanent_exclusive_template(tid) && !list.contains(tid) {
                list.push(tid.clone());
            }
        }
        list
    } else {
        Vec::new()
    };
    let already_finalized = was_previously_finalized;
    if let (Some(account), Some(display)) = (&champion_account, &champion_display) {
        if prize_paid > 0 {
            prize_payouts.insert(
                0,
                PlacementPrizePayout {
                    account_id: account.clone(),
                    display_name: display.clone(),
                    stage: STAGE_GRAND_FINALS.to_string(),
                    placement: 1,
                    grant_kind: "champion".to_string(),
                    prize_key: "champion".to_string(),
                    vbucks: prize_paid,
                },
            );
        }
    }
    let champion_display_name = champion_display.or_else(|| champion_account.clone());
    Ok(FinalizeOutcome {
        event_id: event.event_id.clone(),
        kind: event.kind.clone(),
        chapter: resolved_chapter,
        bundle_id: bundle.bundle_id.clone(),
        bundle_name: bundle.name.clone(),
        champion_account_id: champion_account,
        champion_display_name,
        prize_vbucks: if prize_paid > 0 {
            prize_paid
        } else {
            event.prize_vbucks
        },
        granted_template_ids: granted_templates,
        exclusive_template_ids: exclusive_templates,
        already_finalized,
        prize_payouts,
        concluded_at: event.concluded_at.unwrap_or(now),
        shop_unlock_at: event
            .shop_unlock_at
            .unwrap_or_else(|| timestamp_plus_7d(now)),
        exclusivity_seconds: FNCS_EXCLUSIVITY_SECONDS,
    })
}

/// Featured prize bundle for a client build / account chapter preference.
pub fn featured_prize_bundle(
    db: &DbPool,
    event_id: &str,
    account_id: &str,
    build: Option<&str>,
) -> Result<(FncsEvent, u32, FncsBundle), String> {
    let event = get_or_create_event(db, event_id)?;
    let chapter = effective_chapter(db, account_id, build)?;
    let kind = if event.kind == EVENT_KIND_MONTHLY_CUP {
        BUNDLE_KIND_CUP_EXCLUSIVE
    } else {
        BUNDLE_KIND_FNCS_MAJOR
    };
    let bundle = cosmetics_sync::primary_bundle_for_chapter(chapter, kind)
        .ok_or_else(|| format!("No bundle available for chapter {chapter} ({kind})"))?;
    Ok((event, chapter, bundle))
}

// ---------------------------------------------------------------------------
// 7-day delayed Item Shop drops with dynamic bundle discounting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopDrop {
    pub event_id: String,
    pub bundle_id: String,
    pub kind: String,
    pub chapter: u32,
    pub title: String,
    pub description: String,
    pub offer_id: String,
    pub dev_name: String,
    pub template_ids: Vec<String>,
    pub price_vbucks: i64,
    pub discount_percent: u32,
    pub base_value_vbucks: i64,
    pub concluded_at: DateTime<Utc>,
    pub shop_unlock_at: DateTime<Utc>,
    pub exclusivity_seconds: i64,
    pub stripped_exclusive_templates: Vec<String>,
}

fn drop_from_event_bundle(
    event: &FncsEvent,
    bundle: &FncsBundle,
    chapter: u32,
    concluded_at: DateTime<Utc>,
    unlock_at: DateTime<Utc>,
) -> Option<ShopDrop> {
    let sellable = sellable_template_ids(bundle);
    if sellable.is_empty() {
        return None;
    }
    let stripped: Vec<String> = bundle
        .template_ids
        .iter()
        .filter(|t| is_permanent_exclusive_template(t))
        .cloned()
        .collect();
    let price = dynamic_bundle_price(&sellable);
    let discount = cosmetics_sync::dynamic_bundle_discount_percent(&sellable);
    let base_value = cosmetics_sync::sum_template_prices(&sellable);
    let is_major = event.kind == EVENT_KIND_FNCS_MAJOR;
    let label = if is_major {
        "FNCS Major Champion"
    } else {
        "Monthly Cup Exclusive"
    };
    let offer_id = format!(
        "ProjectR_{}_{}_ch{}",
        if is_major {
            "FNCSChampion"
        } else {
            "MonthlyCup"
        },
        event.event_id,
        chapter
    );
    Some(ShopDrop {
        event_id: event.event_id.clone(),
        bundle_id: bundle.bundle_id.clone(),
        kind: event.kind.clone(),
        chapter,
        title: format!("Chapter {chapter} {label} Bundle"),
        description: format!(
            "{} ({}) is now available in the Item Shop for V-Bucks after its 7-day exclusivity window. Champion weapons remain exclusive to 1st-place FNCS Grand Finals Champions.",
            bundle.name, event.event_id
        ),
        dev_name: offer_id.clone(),
        offer_id,
        template_ids: sellable,
        price_vbucks: price,
        discount_percent: discount,
        base_value_vbucks: base_value,
        concluded_at,
        shop_unlock_at: unlock_at,
        exclusivity_seconds: FNCS_EXCLUSIVITY_SECONDS,
        stripped_exclusive_templates: stripped,
    })
}

/// Pure calendar rotation: the most recent FNCS Major and Monthly Cup bundles
/// for the client's chapter whose 7-day exclusivity has elapsed.
pub fn delayed_shop_drops(now: DateTime<Utc>, build: &str) -> Vec<ShopDrop> {
    let chapter = chapter_from_build_or_default(Some(build));
    let mut drops = Vec::new();
    for (kind, bundle_kind) in [
        (EVENT_KIND_FNCS_MAJOR, BUNDLE_KIND_FNCS_MAJOR),
        (EVENT_KIND_MONTHLY_CUP, BUNDLE_KIND_CUP_EXCLUSIVE),
    ] {
        let mut chosen: Option<FncsEvent> = None;
        for delta in 0..=36_i32 {
            let (y, m) = add_months(now.year(), now.month(), -delta);
            let event = if kind == EVENT_KIND_FNCS_MAJOR {
                fncs_major_event(y, m, chapter)
            } else {
                monthly_cup_event(y, m, chapter)
            };
            let unlock = event_shop_unlock_at(&event);
            if now >= unlock {
                chosen = Some(event);
                break;
            }
        }
        let Some(event) = chosen else {
            continue;
        };
        let Some(bundle) = cosmetics_sync::primary_bundle_for_chapter(chapter, bundle_kind) else {
            continue;
        };
        if let Some(drop) = drop_from_event_bundle(
            &event,
            &bundle,
            chapter,
            event_concluded_at(&event),
            event_shop_unlock_at(&event),
        ) {
            drops.push(drop);
        }
    }
    drops
}

pub fn shop_drop_to_entry(drop: &ShopDrop) -> ShopAiEntry {
    ShopAiEntry {
        offer_id: drop.offer_id.clone(),
        dev_name: drop.dev_name.clone(),
        title: drop.title.clone(),
        description: drop.description.clone(),
        category: if drop.kind == EVENT_KIND_FNCS_MAJOR {
            "FNCS".to_string()
        } else {
            "MonthlyCup".to_string()
        },
        template_ids: drop.template_ids.clone(),
        price_vbucks: drop.price_vbucks,
        ai_affinity_score: 1.0,
        bundle: true,
        lego_compatible: true,
    }
}

pub fn delayed_shop_entries(now: DateTime<Utc>, build: &str) -> Vec<ShopAiEntry> {
    delayed_shop_drops(now, build)
        .iter()
        .map(shop_drop_to_entry)
        .collect()
}

/// Database-backed delayed drops for finalized events whose `shop_unlock_at`
/// has passed. Permanently exclusive Axe/Blade templates are stripped.
pub fn db_delayed_shop_drops(db: &DbPool, now: DateTime<Utc>, build: &str) -> Vec<ShopDrop> {
    let events = load_all_events(db).unwrap_or_default();
    let mut drops = Vec::new();
    let mut per_kind_latest: HashMap<String, ShopDrop> = HashMap::new();
    for event in &events {
        if event.status != "finalized" && event.status != "concluded" {
            continue;
        }
        let unlock = event_shop_unlock_at(event);
        if now < unlock {
            continue;
        }
        let concluded = event_concluded_at(event);
        let bundle_kind = if event.kind == EVENT_KIND_MONTHLY_CUP {
            BUNDLE_KIND_CUP_EXCLUSIVE
        } else {
            BUNDLE_KIND_FNCS_MAJOR
        };
        let chapter = if event.chapter > 0 {
            event.chapter
        } else {
            chapter_from_build_or_default(Some(build))
        };
        let Some(bundle) = cosmetics_sync::primary_bundle_for_chapter(chapter, bundle_kind) else {
            continue;
        };
        if let Some(drop) = drop_from_event_bundle(event, &bundle, chapter, concluded, unlock) {
            let key = format!("{}:{}", event.kind, chapter);
            match per_kind_latest.get(&key) {
                Some(existing) if existing.shop_unlock_at >= drop.shop_unlock_at => {}
                _ => {
                    per_kind_latest.insert(key, drop);
                }
            }
        }
    }
    drops.extend(per_kind_latest.into_values());
    drops.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.chapter.cmp(&b.chapter)));
    drops
}

pub fn db_delayed_shop_entries(db: &DbPool, now: DateTime<Utc>, build: &str) -> Vec<ShopAiEntry> {
    db_delayed_shop_drops(db, now, build)
        .iter()
        .map(shop_drop_to_entry)
        .collect()
}

pub fn inject_shop_entries(catalog: &mut ShopAiCatalog, entries: Vec<ShopAiEntry>) {
    for entry in entries {
        if entry.template_ids.is_empty() {
            continue;
        }
        let duplicate_offer = catalog
            .featured
            .iter()
            .chain(catalog.daily.iter())
            .chain(catalog.curated_bundles.iter())
            .any(|existing| existing.offer_id == entry.offer_id);
        if duplicate_offer {
            continue;
        }
        let duplicate_templates = catalog
            .featured
            .iter()
            .chain(catalog.daily.iter())
            .chain(catalog.curated_bundles.iter())
            .any(|existing| existing.template_ids == entry.template_ids);
        if !duplicate_templates {
            catalog.curated_bundles.push(entry);
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

fn query_value(query: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for key in keys {
        for (candidate, value) in query {
            if candidate.eq_ignore_ascii_case(key) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn request_build(headers: &HeaderMap, state: &AppState, query: &HashMap<String, String>) -> String {
    if let Some(build) = query_value(query, &["build", "buildVersion", "version"]) {
        return build;
    }
    if let Some(build) = headers
        .get("x-projectr-build")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return build.to_string();
    }
    if let Some(ua) = headers.get("user-agent").and_then(|v| v.to_str().ok()) {
        if let Some(parsed) = parse_build_version(ua) {
            return parsed.version_string();
        }
    }
    state.config.project.build_version.clone()
}

fn request_chapter(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    account_id: &str,
) -> u32 {
    if let Some(raw) = query_value(query, &["chapter"]) {
        if let Ok(Some(chapter)) = parse_chapter_preference(&raw) {
            return chapter;
        }
    }
    let build = request_build(headers, state, query);
    effective_chapter(state.store.db(), account_id, Some(&build)).unwrap_or(1)
}

fn resolve_account(state: &AppState, headers: &HeaderMap, supplied: Option<&str>) -> String {
    if let Some(token) = crate::bearer_token(headers) {
        if let Some(owner) = crate::token_owner(state, token) {
            return owner;
        }
    }
    if let Some(account) = supplied.map(str::trim).filter(|s| !s.is_empty()) {
        return account.to_string();
    }
    if let Some(token) = headers
        .get("x-projectr-account-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return token.to_string();
    }
    "ProjectR_OfflineUser".to_string()
}

fn parse_body_json(body: &Bytes) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice::<Value>(body).map_err(|e| {
        api_error(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {e}")).into_response()
    })
}

fn parsing_now(value: &Value) -> DateTime<Utc> {
    value
        .get("now")
        .or_else(|| value.get("at"))
        .and_then(Value::as_str)
        .map(parse_utc)
        .unwrap_or_else(Utc::now)
}

fn account_from_json(state: &AppState, headers: &HeaderMap, value: &Value) -> String {
    let supplied = value
        .get("accountId")
        .or_else(|| value.get("account_id"))
        .and_then(Value::as_str);
    resolve_account(state, headers, supplied)
}

async fn http_list_events(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let now = Utc::now();
    let account = resolve_account(
        &state,
        &headers,
        query_value(&query, &["accountId", "account_id"]).as_deref(),
    );
    let chapter = request_chapter(&state, &headers, &query, &account);
    let events = events_for_calendar(state.store.db(), now, chapter);
    let active = events
        .iter()
        .find(|e| e.kind == EVENT_KIND_FNCS_MAJOR && phase_at(e, now) != "concluded")
        .cloned();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "now": now.to_rfc3339(),
            "chapter": chapter,
            "active": active,
            "events": events,
            "scoring": {
                "placementPoints": FNCS_PLACEMENT_POINTS,
                "winPlacementPoints": 65,
                "thirteenthToFifteenthPoints": 22,
                "sixteenthToHundredthPoints": 0,
                "eliminationPoints": FNCS_ELIMINATION_POINTS,
                "topFifteenOnly": true,
            },
            "grandFinals": {
                "games": FNCS_GRAND_FINALS_MAX_GAMES,
                "prizeVbucks": FNCS_GRAND_FINALS_PRIZE_VBUCKS,
            },
            "exclusivitySeconds": FNCS_EXCLUSIVITY_SECONDS,
            "humanOnlyLeaderboards": true,
        })),
    )
        .into_response()
}

async fn http_get_event(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(event_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let now = Utc::now();
    let account = resolve_account(
        &state,
        &headers,
        query_value(&query, &["accountId", "account_id"]).as_deref(),
    );
    let chapter = request_chapter(&state, &headers, &query, &account);
    let db = state.store.db();
    let event = match get_or_create_event(db, &event_id) {
        Ok(e) => e,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let event = event_with_live_phase(event.clone(), now);
    let kind = if event.kind == EVENT_KIND_MONTHLY_CUP {
        BUNDLE_KIND_CUP_EXCLUSIVE
    } else {
        BUNDLE_KIND_FNCS_MAJOR
    };
    let bundle = cosmetics_sync::primary_bundle_for_chapter(chapter, kind);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "event": event,
            "chapter": chapter,
            "prizeBundle": bundle,
            "prizeVbucks": event.prize_vbucks,
            "exclusivityRemainingSeconds": exclusivity_remaining_seconds(&event, now),
            "shopUnlocked": is_event_shop_unlocked(&event, now),
            "humanOnlyLeaderboards": true,
        })),
    )
        .into_response()
}

async fn http_leaderboard(
    State(state): State<std::sync::Arc<AppState>>,
    Path(event_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let stage = query_value(&query, &["stage"]).unwrap_or_else(|| STAGE_GRAND_FINALS.to_string());
    let limit = query_value(&query, &["limit"])
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    let db = state.store.db();
    if let Err(err) = get_or_create_event(db, &event_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    match leaderboard(db, &event_id, &stage, limit) {
        Ok(entries) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "eventId": event_id,
                "stage": normalize_stage(&stage).unwrap_or(STAGE_GRAND_FINALS),
                "stageDisplayName": stage_display_name(normalize_stage(&stage).unwrap_or(STAGE_GRAND_FINALS)),
                "humanOnly": true,
                "entries": entries,
                "count": entries.len(),
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_submit_score(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(event_id): Path<String>,
    body: Bytes,
) -> Response {
    let value = match parse_body_json(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut submission: ScoreSubmission = match serde_json::from_value(value.clone()) {
        Ok(s) => s,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid score submission: {err}"),
            )
            .into_response()
        }
    };
    submission.event_id = event_id.clone();
    let resolved = account_from_json(&state, &headers, &value);
    if submission.account_id.trim().is_empty()
        || crate::bearer_token(&headers)
            .and_then(|t| crate::token_owner(&state, t))
            .is_some()
    {
        submission.account_id = resolved;
    }
    let now = parsing_now(&value);
    match submit_score(state.store.db(), &event_id, &submission, now) {
        Ok(outcome) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "score": outcome })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_finalize_event(
    State(state): State<std::sync::Arc<AppState>>,
    Path(event_id): Path<String>,
    body: Bytes,
) -> Response {
    let value = match parse_body_json(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let chapter_override = value.get("chapter").and_then(|v| {
        v.as_u64().map(|n| n as u32).or_else(|| {
            v.as_str()
                .and_then(|s| parse_chapter_preference(s).ok().flatten())
        })
    });
    let now = parsing_now(&value);
    match finalize_event(&state.store, &event_id, now, chapter_override) {
        Ok(outcome) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "finalized": outcome,
                "shopUnlockAt": outcome.shop_unlock_at.to_rfc3339(),
                "exclusivitySeconds": outcome.exclusivity_seconds,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_get_prize(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(event_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let account = resolve_account(
        &state,
        &headers,
        query_value(&query, &["accountId", "account_id"]).as_deref(),
    );
    let build = request_build(&headers, &state, &query);
    match featured_prize_bundle(state.store.db(), &event_id, &account, Some(&build)) {
        Ok((event, chapter, bundle)) => {
            let event = event_with_live_phase(event, Utc::now());
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "eventId": event.event_id,
                    "event": event,
                    "accountId": account,
                    "chapter": chapter,
                    "bundle": bundle,
                    "bundleId": bundle.bundle_id,
                    "templateIds": bundle.template_ids,
                    "championExclusiveTemplateIds": bundle.champion_exclusive_template_ids,
                    "prizeVbucks": event.prize_vbucks,
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

fn chapter_preference_response(
    state: &AppState,
    headers: &HeaderMap,
    account_id: &str,
    query: &HashMap<String, String>,
) -> Result<Value, String> {
    let db = state.store.db();
    let preference = get_chapter_preference(db, account_id)?;
    let build = request_build(headers, state, query);
    let resolved = resolve_chapter_selection(Some(&build), &preference)?;
    let major = cosmetics_sync::primary_bundle_for_chapter(resolved, BUNDLE_KIND_FNCS_MAJOR);
    let cup = cosmetics_sync::primary_bundle_for_chapter(resolved, BUNDLE_KIND_CUP_EXCLUSIVE);
    Ok(json!({
        "ok": true,
        "accountId": account_id,
        "preference": preference,
        "build": build,
        "chapter": resolved,
        "resolvedChapter": resolved,
        "featuredFncsBundle": major,
        "featuredCupBundle": cup,
        "arenaTrack": crate::arena::track_for_chapter(resolved),
    }))
}

async fn http_select_chapter(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let value = match parse_body_json(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let account = account_from_json(&state, &headers, &value);
    let preference = if let Some(command) = value
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match parse_select_chapter_command(command) {
            Ok(Some(ch)) => ch.to_string(),
            Ok(None) => "auto".to_string(),
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
        }
    } else {
        value
            .get("chapter")
            .or_else(|| value.get("preference"))
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string())
            })
            .or_else(|| query_value(&query, &["chapter", "preference"]))
            .unwrap_or_else(|| "auto".to_string())
    };
    if let Err(err) = set_chapter_preference(state.store.db(), &account, &preference) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    match chapter_preference_response(&state, &headers, &account, &query) {
        Ok(json) => (StatusCode::OK, Json(json)).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_get_chapter(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(account_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    match chapter_preference_response(&state, &headers, &account_id, &query) {
        Ok(json) => (StatusCode::OK, Json(json)).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_select_chapter_for_account(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(account_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let value = match parse_body_json(&body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let preference = if let Some(command) = value
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match parse_select_chapter_command(command) {
            Ok(Some(ch)) => ch.to_string(),
            Ok(None) => "auto".to_string(),
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
        }
    } else {
        value
            .get("chapter")
            .or_else(|| value.get("preference"))
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string())
            })
            .or_else(|| query_value(&query, &["chapter", "preference"]))
            .unwrap_or_else(|| "auto".to_string())
    };
    if let Err(err) = set_chapter_preference(state.store.db(), &account_id, &preference) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    match chapter_preference_response(&state, &headers, &account_id, &query) {
        Ok(json) => (StatusCode::OK, Json(json)).into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_catalog(
    State(state): State<std::sync::Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let _ = cosmetics_sync::ensure_seeded_in_db(state.store.db());
    let kind = query_value(&query, &["kind"]);
    let chapter =
        query_value(&query, &["chapter"]).and_then(|v| parse_chapter_preference(&v).ok().flatten());
    let needle = query_value(&query, &["q", "query", "search"]);
    let filter = |bundles: Vec<FncsBundle>| -> Vec<FncsBundle> {
        bundles
            .into_iter()
            .filter(|b| chapter.is_none_or(|c| b.chapter == c))
            .filter(|b| needle.as_deref().is_none_or(|n| b.matches_query(n)))
            .collect()
    };
    let majors = if kind.as_deref() == Some(BUNDLE_KIND_CUP_EXCLUSIVE) {
        Vec::new()
    } else {
        filter(cosmetics_sync::fncs_major_bundles())
    };
    let cups = if kind.as_deref() == Some(BUNDLE_KIND_FNCS_MAJOR) {
        Vec::new()
    } else {
        filter(cosmetics_sync::cup_exclusive_bundles())
    };
    let items = needle
        .as_deref()
        .map(cosmetics_sync::matching_items)
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sync": cosmetics_sync::sync_state_json(),
            "fncs_major_bundles": majors,
            "cup_exclusive_bundles": cups,
            "items": items,
        })),
    )
        .into_response()
}

async fn http_sync(State(state): State<std::sync::Arc<AppState>>, body: Bytes) -> Response {
    let db = state.store.db();
    let _ = cosmetics_sync::ensure_seeded_in_db(db);
    let value = if body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(v) => Some(v),
            Err(err) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid sync JSON body: {err}"),
                )
                .into_response()
            }
        }
    };
    let local_dir = value
        .as_ref()
        .and_then(|v| {
            v.get("localDir")
                .or_else(|| v.get("local_dir"))
                .or_else(|| v.get("directory"))
                .and_then(Value::as_str)
        })
        .map(str::to_string)
        .or_else(|| std::env::var("PROJECTR_COSMETICS_SCAN_DIR").ok())
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from);
    let (result, warning) = match value {
        Some(v) if v.get("data").is_some() || v.is_array() => {
            let result = cosmetics_sync::ingest_discovery(Some(&v), local_dir.as_deref());
            (result, None)
        }
        Some(v) if v.get("url").and_then(Value::as_str).is_some() => {
            let url = v.get("url").and_then(Value::as_str);
            match cosmetics_sync::fetch_live_catalog(url) {
                Ok(mut live) => {
                    if let Some(dir) = local_dir.as_deref() {
                        let local = cosmetics_sync::scan_local_pak_directory(dir);
                        for item in local.items {
                            if !live.items.iter().any(|i| i.id == item.id) {
                                live.items.push(item);
                            }
                        }
                        live.fncs_major_bundles.extend(local.fncs_major_bundles);
                        live.cup_exclusive_bundles
                            .extend(local.cup_exclusive_bundles);
                        live.local_files.extend(local.local_files);
                    }
                    cosmetics_sync::apply_discovery_result(&live);
                    (live, None)
                }
                Err(err) => {
                    let local = local_dir
                        .as_deref()
                        .map(cosmetics_sync::scan_local_pak_directory)
                        .unwrap_or_default();
                    cosmetics_sync::apply_discovery_result(&local);
                    (local, Some(err))
                }
            }
        }
        Some(v) if v.as_object().is_some_and(|o| o.is_empty()) || value.is_none() => {
            cosmetics_sync::sync_live_with_fallback(local_dir.as_deref())
        }
        _ => {
            let result = cosmetics_sync::scan_local_pak_directory(
                local_dir
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new("")),
            );
            cosmetics_sync::apply_discovery_result(&result);
            (result, None)
        }
    };
    let source = if result.source.is_empty() {
        "sync".to_string()
    } else {
        result.source.clone()
    };
    let queued = cosmetics_sync::persist_discovery(db, &result, &source).unwrap_or(0);
    let pending = cosmetics_sync::pending_sync_queue_count(db).unwrap_or(queued);
    (
        StatusCode::OK,
        Json(json!({
            "ok": warning.is_none(),
            "warning": warning,
            "source": source,
            "matchedItems": result.matched_items,
            "fncsMajorBundles": result.fncs_major_bundles.len(),
            "cupExclusiveBundles": result.cup_exclusive_bundles.len(),
            "localFiles": result.local_files.len(),
            "queued": queued,
            "queuePending": pending,
            "discovered": result,
            "sync": cosmetics_sync::sync_state_json(),
        })),
    )
        .into_response()
}

async fn http_sync_status(State(state): State<std::sync::Arc<AppState>>) -> Response {
    let db = state.store.db();
    let _ = cosmetics_sync::ensure_seeded_in_db(db);
    let pending = cosmetics_sync::pending_sync_queue_count(db).unwrap_or(0);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "pendingQueue": pending,
            "sync": cosmetics_sync::sync_state_json(),
            "fncs_major_bundles": cosmetics_sync::fncs_major_bundles(),
            "cup_exclusive_bundles": cosmetics_sync::cup_exclusive_bundles(),
        })),
    )
        .into_response()
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/fncs/events", get(http_list_events))
        .route("/api/projectr/fncs/majors", get(http_list_events))
        .route("/api/projectr/fncs/events/:event_id", get(http_get_event))
        .route(
            "/api/projectr/fncs/events/:event_id/leaderboard",
            get(http_leaderboard),
        )
        .route(
            "/api/projectr/fncs/leaderboard/:event_id",
            get(http_leaderboard),
        )
        .route(
            "/api/projectr/fncs/events/:event_id/submit",
            post(http_submit_score),
        )
        .route(
            "/api/projectr/fncs/events/:event_id/finalize",
            post(http_finalize_event),
        )
        .route(
            "/api/projectr/fncs/events/:event_id/prize",
            get(http_get_prize),
        )
        .route(
            "/api/projectr/fncs/select-chapter",
            post(http_select_chapter),
        )
        .route(
            "/api/projectr/fncs/select-chapter/:account_id",
            get(http_get_chapter).post(http_select_chapter_for_account),
        )
        .route("/api/projectr/fncs/catalog", get(http_catalog))
        .route("/api/projectr/fncs/sync", post(http_sync))
        .route("/api/projectr/fncs/sync/status", get(http_sync_status))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProjectRConfig;

    fn temp_store() -> (std::sync::Arc<VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_fncs_test_{}",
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
    fn placement_scoring_is_top_fifteen_only() {
        assert_eq!(placement_points(1), 65);
        assert_eq!(placement_points(2), 56);
        assert_eq!(placement_points(3), 52);
        assert_eq!(placement_points(4), 48);
        assert_eq!(placement_points(5), 44);
        for placement in 6..=8 {
            assert_eq!(placement_points(placement), 38);
        }
        for placement in 9..=12 {
            assert_eq!(placement_points(placement), 30);
        }
        assert_eq!(placement_points(13), 22);
        assert_eq!(placement_points(14), 22);
        assert_eq!(placement_points(15), 22);
        assert_eq!(grand_finals_placement_vbucks(1), 50_000);
        assert_eq!(grand_finals_placement_vbucks(2), 25_000);
        assert_eq!(grand_finals_placement_vbucks(3), 15_000);
        assert_eq!(grand_finals_placement_vbucks(4), 10_000);
        assert_eq!(grand_finals_placement_vbucks(5), 10_000);
        assert_eq!(grand_finals_placement_vbucks(6), 7_500);
        assert_eq!(grand_finals_placement_vbucks(10), 7_500);
        assert_eq!(grand_finals_placement_vbucks(11), 5_000);
        assert_eq!(grand_finals_placement_vbucks(25), 5_000);
        assert_eq!(grand_finals_placement_vbucks(26), 0);
        for stage in [STAGE_OPEN_QUALIFIERS, STAGE_SEMIFINALS] {
            for placement in 1..=25 {
                let prize = stage_milestone_vbucks(stage, placement);
                assert!(
                    prize == 0 || (500..=5_000).contains(&prize),
                    "{stage} {placement} -> {prize}"
                );
            }
            assert!(stage_milestone_vbucks(stage, 1) >= 500);
        }
        assert_eq!(stage_max_games(STAGE_OPEN_QUALIFIERS), 10);
        assert_eq!(stage_max_games(STAGE_SEMIFINALS), 8);
        assert_eq!(stage_max_games(STAGE_GRAND_FINALS), 6);
        for placement in 16..=100 {
            assert_eq!(placement_points(placement), 0, "placement {placement}");
        }
        assert_eq!(placement_points(101), 0);
        assert_eq!(placement_points(0), 0);
        assert_eq!(elimination_points(1), 2);
        assert_eq!(elimination_points(7), 14);
        assert_eq!(score_game(1, 5), (65, 10, 75));
        assert_eq!(score_game(15, 2), (22, 4, 26));
        assert_eq!(score_game(16, 9), (0, 18, 18));
        assert_eq!(score_game(100, 0), (0, 0, 0));
        assert_eq!(compute_score(1, 0), 65);
    }

    #[test]
    fn calendar_is_evergreen_and_orders_phases() {
        let event = fncs_major_event(2099, 1, 7);
        assert_eq!(event.event_id, "fncs_major_2099_01");
        assert_eq!(event.season_key, "2099_01");
        assert_eq!(event.prize_vbucks, 50_000);
        assert_eq!(event.open_qualifiers_end, event.semifinals_start);
        assert_eq!(event.semifinals_end, event.grand_finals_start);
        assert!(event.open_qualifiers_end > event.open_qualifiers_start);
        assert!(event.grand_finals_end > event.grand_finals_start);
        assert_eq!(
            event.shop_unlock_at,
            Some(event.grand_finals_end + Duration::seconds(604_800))
        );
        assert_eq!(
            phase_at(&event, event.open_qualifiers_start - Duration::seconds(1)),
            "upcoming"
        );
        assert_eq!(
            phase_at(&event, event.open_qualifiers_start),
            STAGE_OPEN_QUALIFIERS
        );
        assert_eq!(
            phase_at(&event, event.open_qualifiers_end),
            STAGE_SEMIFINALS
        );
        assert_eq!(phase_at(&event, event.semifinals_end), STAGE_GRAND_FINALS);
        assert_eq!(
            phase_at(&event, event.grand_finals_end + Duration::seconds(1)),
            "concluded"
        );
        let listed =
            upcoming_fncs_majors(Utc.with_ymd_and_hms(2098, 11, 15, 0, 0, 0).unwrap(), 4, 7);
        assert_eq!(listed[0].event_id, "fncs_major_2098_11");
        assert_eq!(listed[2].event_id, "fncs_major_2099_01");
        assert_eq!(listed[3].event_id, "fncs_major_2099_02");
        let monthly = monthly_cup_event(2099, 1, 3);
        assert_eq!(monthly.event_id, "monthly_cup_2099_01");
        assert_eq!(monthly.kind, EVENT_KIND_MONTHLY_CUP);
    }

    #[test]
    fn chapter_preference_parses_auto_and_future_chapters() {
        assert_eq!(parse_chapter_preference("auto").unwrap(), None);
        assert_eq!(parse_chapter_preference("3").unwrap(), Some(3));
        assert_eq!(parse_chapter_preference("chapter 5").unwrap(), Some(5));
        assert_eq!(parse_chapter_preference("ch8").unwrap(), Some(8));
        assert_eq!(parse_chapter_preference("12").unwrap(), Some(12));
        assert!(parse_chapter_preference("0").is_err());
        assert!(parse_chapter_preference("abc").is_err());
        assert_eq!(
            parse_select_chapter_command("/fncs select-chapter 4").unwrap(),
            Some(4)
        );
        assert_eq!(
            parse_select_chapter_command("fncs select-chapter auto").unwrap(),
            None
        );
        assert!(parse_select_chapter_command("/fncs nope 4").is_err());
        assert_eq!(
            resolve_chapter_selection(Some("++Fortnite+Release-45.00-CL-1"), "auto").unwrap(),
            8
        );
        assert_eq!(
            resolve_chapter_selection(Some("++Fortnite+Release-12.41-CL-1"), "5").unwrap(),
            5
        );
    }

    #[test]
    fn scores_are_human_only_and_grand_finals_cap_at_six_games() {
        let (store, dir) = temp_store();
        let db = store.db();
        let event_id = "fncs_major_2026_12";
        let base = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        for game in 1..=6 {
            let submission = ScoreSubmission {
                event_id: event_id.to_string(),
                stage: STAGE_GRAND_FINALS.to_string(),
                game_index: Some(game),
                account_id: "human_one".to_string(),
                display_name: Some("Human One".to_string()),
                placement: 1,
                eliminations: 5,
                is_bot: false,
                ..Default::default()
            };
            let res = submit_score(db, event_id, &submission, base).unwrap();
            assert_eq!(res.total_points, 75);
            assert!(res.human_only_leaderboard);
        }
        // 7th Grand Finals game is rejected.
        let seventh = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(7),
            account_id: "human_one".to_string(),
            placement: 1,
            eliminations: 0,
            ..Default::default()
        };
        assert!(submit_score(db, event_id, &seventh, base).is_err());

        // Bot with better score must never appear in human-only leaderboard.
        let bot = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "bot_ace".to_string(),
            display_name: Some("Bot Ace".to_string()),
            placement: 1,
            eliminations: 50,
            is_bot: true,
            ..Default::default()
        };
        submit_score(db, event_id, &bot, base).unwrap();
        let human = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "human_two".to_string(),
            placement: 16,
            eliminations: 4,
            ..Default::default()
        };
        submit_score(db, event_id, &human, base).unwrap();

        let board = leaderboard(db, event_id, STAGE_GRAND_FINALS, 100).unwrap();
        assert_eq!(board.len(), 2);
        assert!(board.iter().all(|e| e.account_id != "bot_ace"));
        assert_eq!(board[0].account_id, "human_one");
        assert_eq!(board[0].total_points, 450); // 6 * (65 + 10)
        assert_eq!(board[1].account_id, "human_two");
        assert_eq!(board[1].total_points, 8); // 16th: 0 placement + 4 elims * 2
        assert_eq!(board[1].placement_points, 0);
        assert_eq!(board[1].eliminations, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stage_game_caps_are_ten_eight_and_six() {
        let (store, dir) = temp_store();
        let db = store.db();
        let event_id = "fncs_major_2026_12";
        let base = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        for (stage, cap) in [
            (STAGE_OPEN_QUALIFIERS, 10u32),
            (STAGE_SEMIFINALS, 8u32),
            (STAGE_GRAND_FINALS, 6u32),
        ] {
            for game in 1..=cap {
                let submission = ScoreSubmission {
                    stage: stage.to_string(),
                    game_index: Some(game),
                    account_id: format!("player_{stage}"),
                    placement: 1,
                    eliminations: 1,
                    ..Default::default()
                };
                let res = submit_score(db, event_id, &submission, base).unwrap();
                assert_eq!(res.max_games, cap);
                assert_eq!(res.total_points, 67);
            }
            let over = ScoreSubmission {
                stage: stage.to_string(),
                game_index: Some(cap + 1),
                account_id: format!("player_{stage}"),
                placement: 1,
                ..Default::default()
            };
            assert!(
                submit_score(db, event_id, &over, base).is_err(),
                "{stage} game {} must be rejected",
                cap + 1
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_pays_stacked_grand_finals_and_milestone_vbucks() {
        let (store, dir) = temp_store();
        let db = store.db();
        let event_id = "fncs_major_2026_12";
        let base = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        let base_first = store
            .get_or_create_account("gf_first", "gf_first")
            .unwrap()
            .vbucks;
        let base_second = store
            .get_or_create_account("gf_second", "gf_second")
            .unwrap()
            .vbucks;
        let base_semi = store
            .get_or_create_account("semi_winner", "semi_winner")
            .unwrap()
            .vbucks;
        // Two humans in Grand Finals: 1st gets 50k, 2nd gets 25k.
        for (account, placement) in [("gf_first", 1u32), ("gf_second", 2u32)] {
            let submission = ScoreSubmission {
                stage: STAGE_GRAND_FINALS.to_string(),
                game_index: Some(1),
                account_id: account.to_string(),
                placement,
                ..Default::default()
            };
            submit_score(db, event_id, &submission, base).unwrap();
        }
        // Semifinal winner earns the 5,000 V-Bucks milestone.
        let semi = ScoreSubmission {
            stage: STAGE_SEMIFINALS.to_string(),
            game_index: Some(1),
            account_id: "semi_winner".to_string(),
            placement: 1,
            ..Default::default()
        };
        submit_score(db, event_id, &semi, base).unwrap();
        // Bot placement in Grand Finals must never be paid.
        let bot = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "bot_gf".to_string(),
            placement: 1,
            eliminations: 99,
            is_bot: true,
            ..Default::default()
        };
        submit_score(db, event_id, &bot, base).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        let outcome = finalize_event(&store, event_id, now, Some(6)).unwrap();
        assert_eq!(outcome.champion_account_id.as_deref(), Some("gf_first"));
        assert_eq!(outcome.prize_vbucks, 50_000);
        assert!(outcome
            .prize_payouts
            .iter()
            .any(|p| p.account_id == "gf_second" && p.vbucks == 25_000));
        assert!(outcome
            .prize_payouts
            .iter()
            .any(|p| p.account_id == "semi_winner"
                && p.vbucks == 5_000
                && p.grant_kind == "stage_milestone"));
        assert_eq!(
            store.get_account("gf_first").unwrap().unwrap().vbucks,
            base_first + 50_000
        );
        assert_eq!(
            store.get_account("gf_second").unwrap().unwrap().vbucks,
            base_second + 25_000
        );
        assert_eq!(
            store.get_account("semi_winner").unwrap().unwrap().vbucks,
            base_semi + 5_000
        );
        assert!(store.get_account("bot_gf").unwrap().is_none());
        // Champion exclusives stay exclusive to the 1st-place human.
        assert!(store
            .get_account("gf_first")
            .unwrap()
            .unwrap()
            .profiles
            .get("athena")
            .unwrap()
            .items
            .contains_key("AthenaPickaxe:Pickaxe_FNCSChampion"));
        assert!(!store
            .get_account("gf_second")
            .unwrap()
            .unwrap()
            .profiles
            .get("athena")
            .unwrap()
            .items
            .contains_key("AthenaPickaxe:Pickaxe_FNCSChampion"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_grants_50k_and_exclusive_weapons_only_to_human_champion() {
        let (store, dir) = temp_store();
        let db = store.db();
        let event_id = "fncs_major_2026_12";
        let submit_at = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        let bot = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "bot_champion".to_string(),
            placement: 1,
            eliminations: 20,
            is_bot: true,
            ..Default::default()
        };
        submit_score(db, event_id, &bot, submit_at).unwrap();
        let winner = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "champ_account".to_string(),
            display_name: Some("Champion Player".to_string()),
            placement: 1,
            eliminations: 8,
            ..Default::default()
        };
        submit_score(db, event_id, &winner, submit_at).unwrap();
        assert!(store.get_account("champ_account").unwrap().is_none());
        let now = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        let outcome = finalize_event(&store, event_id, now, Some(6)).unwrap();
        assert_eq!(
            outcome.champion_account_id.as_deref(),
            Some("champ_account")
        );
        assert_eq!(outcome.prize_vbucks, 50_000);
        assert_eq!(outcome.exclusivity_seconds, 604_800);
        assert_eq!(outcome.shop_unlock_at, now + Duration::seconds(604_800));
        assert_eq!(
            outcome.shop_unlock_at,
            outcome.concluded_at + Duration::seconds(604_800)
        );
        assert!(outcome
            .granted_template_ids
            .iter()
            .any(|t| t == "AthenaPickaxe:Pickaxe_FNCSChampion"));
        assert!(outcome
            .granted_template_ids
            .iter()
            .any(|t| t == "AthenaPickaxe:Pickaxe_FNCS_S32"));
        assert!(outcome
            .exclusive_template_ids
            .contains(&"AthenaPickaxe:Pickaxe_FNCSChampion".to_string()));

        let vault = store.get_account("champ_account").unwrap().expect("vault");
        assert!(vault.vbucks >= 50_000);
        let athena = vault.profiles.get("athena").unwrap();
        assert!(outcome
            .granted_template_ids
            .iter()
            .all(|t| { athena.items.contains_key(t) }));
        assert!(athena
            .items
            .contains_key("AthenaPickaxe:Pickaxe_FNCSChampion"));
        assert!(athena.items.contains_key("AthenaPickaxe:Pickaxe_FNCS_S32"));
        // Bot never receives anything.
        assert!(store.get_account("bot_champion").unwrap().is_none());

        // Idempotent second finalize does not double-pay.
        let before_vbucks = vault.vbucks;
        let again = finalize_event(&store, event_id, now + Duration::hours(1), Some(6)).unwrap();
        assert!(again.already_finalized);
        let vault_again = store.get_account("champ_account").unwrap().unwrap();
        assert_eq!(vault_again.vbucks, before_vbucks);
        assert_eq!(again.shop_unlock_at, outcome.shop_unlock_at);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seven_day_lockout_then_shop_drop_strips_exclusive_weapon() {
        let (store, dir) = temp_store();
        let db = store.db();
        let event_id = "fncs_major_2026_12";
        let base = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        let submission = ScoreSubmission {
            stage: STAGE_GRAND_FINALS.to_string(),
            game_index: Some(1),
            account_id: "winner".to_string(),
            placement: 1,
            eliminations: 3,
            ..Default::default()
        };
        submit_score(db, event_id, &submission, base).unwrap();
        let concluded = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        finalize_event(&store, event_id, concluded, Some(5)).unwrap();
        let before_unlock = concluded + Duration::seconds(604_799);
        let at_unlock = concluded + Duration::seconds(604_800);
        assert!(db_delayed_shop_drops(db, before_unlock, "27.00").is_empty());
        let drops = db_delayed_shop_drops(db, at_unlock, "27.00");
        assert!(!drops.is_empty());
        let major_drop = drops
            .iter()
            .find(|d| d.kind == EVENT_KIND_FNCS_MAJOR)
            .expect("major drop");
        assert_eq!(major_drop.chapter, 5);
        assert_eq!(major_drop.exclusivity_seconds, 604_800);
        assert_eq!(major_drop.shop_unlock_at, at_unlock);
        assert!(!major_drop
            .template_ids
            .iter()
            .any(|t| is_permanent_exclusive_template(t)));
        assert!(!major_drop.stripped_exclusive_templates.is_empty());
        assert!(major_drop.price_vbucks > 0);
        assert!(major_drop.price_vbucks < major_drop.base_value_vbucks);
        let entry = shop_drop_to_entry(major_drop);
        let mut catalog = ShopAiCatalog {
            rotation_id: "test".to_string(),
            generated_at: at_unlock,
            expires_at: at_unlock + Duration::days(1),
            curator_summary: String::new(),
            featured: Vec::new(),
            daily: Vec::new(),
            curated_bundles: Vec::new(),
        };
        inject_shop_entries(&mut catalog, vec![entry.clone(), entry]);
        assert_eq!(catalog.curated_bundles.len(), 1);
        assert!(catalog.curated_bundles[0]
            .template_ids
            .iter()
            .all(|t| !is_permanent_exclusive_template(t)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pure_calendar_shop_rotation_unlocks_after_seven_days() {
        let chapter5_event = fncs_major_event(2026, 1, 5);
        let unlock = event_shop_unlock_at(&chapter5_event);
        let drops = delayed_shop_drops(unlock + Duration::hours(1), "27.00");
        assert!(drops.iter().any(|d| d.kind == EVENT_KIND_FNCS_MAJOR));
        assert!(drops.iter().any(|d| d.kind == EVENT_KIND_MONTHLY_CUP));
        for drop in &drops {
            assert_eq!(drop.chapter, 5);
            assert_eq!(drop.exclusivity_seconds, 604_800);
            assert!(!drop
                .template_ids
                .iter()
                .any(|t| is_permanent_exclusive_template(t)));
            assert!(drop.price_vbucks > 0);
        }
        // Future build gets a matching future chapter bundle automatically.
        let future = delayed_shop_drops(unlock + Duration::hours(1), "45.00");
        assert!(future.iter().all(|d| d.chapter == 8));
    }

    #[test]
    fn chapter_preference_and_featured_prize_are_persisted() {
        let (store, dir) = temp_store();
        let db = store.db();
        let command_chapter = parse_select_chapter_command("/fncs select-chapter 3").unwrap();
        let pref =
            set_chapter_preference(db, "acct_pick", &preference_storage_string(command_chapter))
                .unwrap();
        assert_eq!(pref.preference, "3");
        assert_eq!(get_chapter_preference(db, "acct_pick").unwrap(), "3");
        assert_eq!(
            effective_chapter(db, "acct_pick", Some("12.41")).unwrap(),
            3
        );
        let (event, chapter, bundle) = featured_prize_bundle(
            db,
            "fncs_major_2026_12",
            "acct_pick",
            Some("++Fortnite+Release-44.10-CL-1"),
        )
        .unwrap();
        assert_eq!(event.event_id, "fncs_major_2026_12");
        assert_eq!(chapter, 3);
        assert_eq!(bundle.chapter, 3);
        // Auto selection follows the build's chapter.
        set_chapter_preference(db, "acct_pick", "auto").unwrap();
        let (_, auto_chapter, _) = featured_prize_bundle(
            db,
            "fncs_major_2026_12",
            "acct_pick",
            Some("++Fortnite+Release-45.00-CL-1"),
        )
        .unwrap();
        assert_eq!(auto_chapter, 8);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
