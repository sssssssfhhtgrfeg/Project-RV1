#![allow(dead_code)]

//! Evergreen Arena / Ranked tracks for every chapter, including future
//! chapters (`v45.00+` / Chapter 8+). No maximum chapter exists: tracks are
//! generated from the shared dynamic build parser and Hype is persisted in
//! SQLite with human-only leaderboards (`is_bot = 0`).

use crate::db::DbPool;
use crate::fncs::placement_points;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use project_r_shared::era::{chapter_for_build, classify_era, parse_build_version, CompetitiveEra};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Habanero-style Siphon: +50 Hype per elimination in both Arena and Ranked.
pub const ARENA_HYPE_PER_ELIM: i64 = 50;
pub const RANKED_HYPE_PER_ELIM: i64 = 50;
pub const ARENA_SIPHON_PER_ELIM: i64 = 50;
/// Competitive material caps (wood / stone / metal).
pub const ARENA_MATERIAL_CAP: i64 = 500;
/// Arena/Ranked match reward multipliers.
pub const ARENA_VBUCKS_MULTIPLIER: f64 = 1.5;
pub const ARENA_XP_MULTIPLIER: f64 = 1.25;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaDivision {
    pub name: String,
    pub min_hype: i64,
    pub max_hype: Option<i64>,
    pub tier: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaTrack {
    pub chapter: u32,
    pub era: CompetitiveEra,
    pub era_name: String,
    pub mode: String,
    pub playlist_id: String,
    pub display_name: String,
    pub hype_per_elim: i64,
    pub siphon_per_elim: i64,
    pub material_caps: ArenaMaterialCaps,
    pub vbucks_multiplier: f64,
    pub xp_multiplier: f64,
    pub ranked_synced: bool,
    pub placement_scoring: String,
    pub divisions: Vec<ArenaDivision>,
    pub human_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArenaMaterialCaps {
    pub wood: i64,
    pub stone: i64,
    pub metal: i64,
}

/// Ten Arena/Ranked divisions from `0` Hype to open-ended `15,000+` Hype,
/// synced to Habanero Ranked (`Bronze` -> `Unreal`) on Chapter 4+ builds.
fn arena_divisions() -> Vec<ArenaDivision> {
    ranked_divisions()
}

fn ranked_divisions() -> Vec<ArenaDivision> {
    let table: [(&str, i64, Option<i64>); 10] = [
        ("Bronze", 0, Some(500)),
        ("Silver", 500, Some(1500)),
        ("Gold", 1500, Some(3000)),
        ("Platinum", 3000, Some(4500)),
        ("Diamond", 4500, Some(6000)),
        ("Elite", 6000, Some(7500)),
        ("Champion", 7500, Some(9000)),
        ("Master", 9000, Some(11000)),
        ("Grand Champion", 11000, Some(15000)),
        ("Unreal", 15000, None),
    ];
    table
        .into_iter()
        .enumerate()
        .map(|(idx, (name, min_hype, max_hype))| ArenaDivision {
            name: name.to_string(),
            min_hype,
            max_hype,
            tier: (idx + 1) as u32,
        })
        .collect()
}

/// Era for a chapter track. Chapters 1-6 cover major boundaries; Chapter 7+
/// (v40+) and all future builds inherit `ModernRankedHabaneroEra`.
pub fn era_for_chapter(chapter: u32) -> CompetitiveEra {
    let major = match chapter {
        1 => 1,
        2 => 12,
        3 => 19,
        // Chapter 4 spans v23-v26; v25+ is Modern Ranked / Habanero. The
        // chapter track inherits the modern era from its Ranked season.
        4 => 25,
        5 => 27,
        6 => 33,
        7 => 40,
        _ => 45 + (chapter.saturating_sub(8) * 6),
    };
    classify_era(major)
}

/// Build a complete Arena/Ranked track for any 1-based chapter.
pub fn track_for_chapter(chapter: u32) -> ArenaTrack {
    let chapter = chapter.max(1);
    let era = era_for_chapter(chapter);
    let modern = era == CompetitiveEra::ModernRankedHabaneroEra;
    let (mode, playlist_id, display, divisions, hype_per_elim) = if modern {
        (
            "Ranked",
            "Playlist_RankedSolo",
            format!("Chapter {chapter} Ranked"),
            ranked_divisions(),
            RANKED_HYPE_PER_ELIM,
        )
    } else {
        (
            "Arena",
            "Playlist_ShowdownAlt_Solo",
            format!("Chapter {chapter} Arena"),
            arena_divisions(),
            ARENA_HYPE_PER_ELIM,
        )
    };
    ArenaTrack {
        chapter,
        era,
        era_name: era.as_str().to_string(),
        mode: mode.to_string(),
        playlist_id: playlist_id.to_string(),
        display_name: display,
        hype_per_elim,
        siphon_per_elim: ARENA_SIPHON_PER_ELIM,
        material_caps: ArenaMaterialCaps {
            wood: ARENA_MATERIAL_CAP,
            stone: ARENA_MATERIAL_CAP,
            metal: ARENA_MATERIAL_CAP,
        },
        vbucks_multiplier: ARENA_VBUCKS_MULTIPLIER,
        xp_multiplier: ARENA_XP_MULTIPLIER,
        ranked_synced: modern,
        placement_scoring:
            "Top-15-only placement table (+65 win down to +22 for 13th-15th; 0 for 16th-100th)"
                .to_string(),
        divisions,
        human_only: true,
    }
}

pub fn track_for_build(build: &str) -> ArenaTrack {
    let chapter = chapter_for_build(build).unwrap_or(1);
    let mut track = track_for_chapter(chapter);
    if let Some(parsed) = parse_build_version(build) {
        track.era = parsed.era();
        track.era_name = track.era.as_str().to_string();
        let modern = track.era == CompetitiveEra::ModernRankedHabaneroEra;
        if modern {
            track.mode = "Ranked".to_string();
            track.playlist_id = "Playlist_RankedSolo".to_string();
            track.divisions = ranked_divisions();
            track.hype_per_elim = RANKED_HYPE_PER_ELIM;
            track.ranked_synced = true;
        }
    }
    track
}

pub fn tracks_through(max_chapter: u32) -> Vec<ArenaTrack> {
    (1..=max_chapter.max(1)).map(track_for_chapter).collect()
}

/// All tracks that have bundles/known chapters (1..=7 plus synced/future
/// chapters present in the catalog). Unbounded in practice.
pub fn all_tracks() -> Vec<ArenaTrack> {
    let max_bundle_chapter = crate::cosmetics_sync::all_bundles()
        .iter()
        .map(|b| b.chapter)
        .max()
        .unwrap_or(7);
    tracks_through(max_bundle_chapter.max(7))
}

pub fn division_for_hype(track: &ArenaTrack, hype: i64) -> ArenaDivision {
    track
        .divisions
        .iter()
        .rev()
        .find(|d| hype >= d.min_hype)
        .cloned()
        .unwrap_or_else(|| track.divisions[0].clone())
}

pub fn hype_for_match(track: &ArenaTrack, placement: u32, eliminations: u32) -> (i64, i64, i64) {
    let placement_pts = placement_points(placement);
    let elim_pts = i64::from(eliminations).saturating_mul(track.hype_per_elim);
    (placement_pts, elim_pts, placement_pts + elim_pts)
}

pub fn parse_mode(input: Option<&str>) -> Option<&'static str> {
    let raw = input?.trim().to_ascii_lowercase();
    match raw.as_str() {
        "arena" | "classic" => Some("Arena"),
        "ranked" | "modern" | "habanero" => Some("Ranked"),
        _ => None,
    }
}

fn validate_account(account_id: &str) -> Result<String, String> {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaProgress {
    pub account_id: String,
    pub chapter: u32,
    pub mode: String,
    pub hype: i64,
    pub division: String,
    pub tier: u32,
    pub next_division: Option<String>,
    pub hype_to_next_division: Option<i64>,
    pub matches_played: i64,
    pub eliminations: i64,
    pub wins: i64,
    pub track: ArenaTrack,
}

fn build_progress(
    account_id: String,
    chapter: u32,
    hype: i64,
    matches_played: i64,
    eliminations: i64,
    wins: i64,
    track: ArenaTrack,
) -> ArenaProgress {
    let division = division_for_hype(&track, hype);
    let next = track.divisions.iter().find(|d| d.min_hype > hype).cloned();
    ArenaProgress {
        account_id,
        chapter,
        mode: track.mode.clone(),
        hype,
        division: division.name,
        tier: division.tier,
        hype_to_next_division: next.as_ref().map(|n| n.min_hype - hype),
        next_division: next.map(|n| n.name),
        matches_played,
        eliminations,
        wins,
        track,
    }
}

pub fn get_arena_progress(
    db: &DbPool,
    account_id: &str,
    chapter: u32,
) -> Result<ArenaProgress, String> {
    let account_id = validate_account(account_id)?;
    let chapter = chapter.max(1);
    let track = track_for_chapter(chapter);
    let row: Option<(i64, i64, i64, i64)> = db.with_read(|conn| {
        conn.query_row(
            "SELECT hype, matches_played, eliminations, wins FROM arena_progress \
             WHERE account_id = ?1 AND chapter = ?2 AND is_bot = 0",
            params![account_id, chapter as i64],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|e| format!("arena progress read failed: {e}"))
    })?;
    let (hype, matches, elims, wins) = row.unwrap_or((0, 0, 0, 0));
    Ok(build_progress(
        account_id, chapter, hype, matches, elims, wins, track,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArenaMatchSubmission {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub chapter: Option<u32>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub placement: u32,
    #[serde(default)]
    pub eliminations: u32,
    #[serde(default)]
    pub is_bot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaMatchOutcome {
    pub accepted: bool,
    pub human_only: bool,
    pub account_id: String,
    pub chapter: u32,
    pub mode: String,
    pub placement: u32,
    pub eliminations: u32,
    pub placement_points: i64,
    pub elimination_hype: i64,
    pub hype_gained: i64,
    pub hype_before: i64,
    pub hype_after: i64,
    pub division_before: String,
    pub division_after: String,
    pub promoted: bool,
    pub progress: ArenaProgress,
}

pub fn record_arena_match(
    db: &DbPool,
    submission: &ArenaMatchSubmission,
    _now: chrono::DateTime<Utc>,
) -> Result<ArenaMatchOutcome, String> {
    let account_id = validate_account(&submission.account_id)?;
    if !(1..=100).contains(&submission.placement) {
        return Err("Placement must be between 1 and 100.".to_string());
    }
    let chapter = submission.chapter.unwrap_or(1).max(1);
    let mut track = track_for_chapter(chapter);
    if let Some(mode) = parse_mode(submission.mode.as_deref()) {
        track.mode = mode.to_string();
        if mode == "Ranked" && track.era != CompetitiveEra::ModernRankedHabaneroEra {
            track.era = CompetitiveEra::ModernRankedHabaneroEra;
            track.era_name = track.era.as_str().to_string();
        }
    }
    let before = get_arena_progress(db, &account_id, chapter)?;
    let (placement_pts, elim_hype, gained) =
        hype_for_match(&track, submission.placement, submission.eliminations);
    // Bots are never written to human progress/leaderboards.
    if submission.is_bot {
        return Ok(ArenaMatchOutcome {
            accepted: true,
            human_only: true,
            account_id: account_id.clone(),
            chapter,
            mode: track.mode.clone(),
            placement: submission.placement,
            eliminations: submission.eliminations,
            placement_points: placement_pts,
            elimination_hype: elim_hype,
            hype_gained: 0,
            hype_before: before.hype,
            hype_after: before.hype,
            division_before: before.division.clone(),
            division_after: before.division.clone(),
            promoted: false,
            progress: before,
        });
    }
    let after_hype = before.hype.saturating_add(gained).max(0);
    let after_division = division_for_hype(&track, after_hype);
    let before_division = division_for_hype(&track, before.hype);
    let now = Utc::now().to_rfc3339();
    let is_win = i64::from(submission.placement == 1);
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO arena_progress (account_id, chapter, mode, hype, division, \
             matches_played, eliminations, wins, is_bot, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, 0, ?8) \
             ON CONFLICT(account_id, chapter) DO UPDATE SET mode = excluded.mode, \
             hype = excluded.hype, division = excluded.division, \
             matches_played = arena_progress.matches_played + 1, \
             eliminations = arena_progress.eliminations + excluded.eliminations, \
             wins = arena_progress.wins + excluded.wins, is_bot = 0, \
             updated_at = excluded.updated_at",
            params![
                account_id,
                chapter as i64,
                track.mode,
                after_hype,
                after_division.name,
                i64::from(submission.eliminations),
                is_win,
                now,
            ],
        )
        .map_err(|e| format!("arena progress write failed: {e}"))?;
        tx.execute(
            "INSERT INTO fncs_grants (account_id, event_id, bundle_id, grant_kind, \
             template_ids_json, vbucks, granted_at) VALUES (?1, ?2, ?3, 'arena_match', '[]', 0, ?4) \
             ON CONFLICT(account_id, event_id, bundle_id, grant_kind) DO UPDATE SET \
             granted_at = excluded.granted_at",
            params![
                account_id,
                format!("arena_{}_{}", chapter, Utc::now().timestamp_nanos_opt().unwrap_or_default()),
                track.mode,
                now,
            ],
        )
        .map_err(|e| format!("arena audit write failed: {e}"))?;
        Ok(())
    })?;
    let progress = build_progress(
        account_id.clone(),
        chapter,
        after_hype,
        before.matches_played + 1,
        before.eliminations + i64::from(submission.eliminations),
        before.wins + is_win,
        track.clone(),
    );
    Ok(ArenaMatchOutcome {
        accepted: true,
        human_only: true,
        account_id,
        chapter,
        mode: track.mode.clone(),
        placement: submission.placement,
        eliminations: submission.eliminations,
        placement_points: placement_pts,
        elimination_hype: elim_hype,
        hype_gained: gained,
        hype_before: before.hype,
        hype_after: after_hype,
        division_before: before_division.name,
        division_after: after_division.name,
        promoted: after_division.tier > before_division.tier,
        progress,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaLeaderboardEntry {
    pub rank: usize,
    pub account_id: String,
    pub display_name: String,
    pub chapter: u32,
    pub mode: String,
    pub hype: i64,
    pub division: String,
    pub matches_played: i64,
    pub eliminations: i64,
    pub wins: i64,
}

/// Human-only Arena/Ranked leaderboard for a chapter (`is_bot = 0`).
pub fn arena_leaderboard(
    db: &DbPool,
    chapter: u32,
    limit: usize,
) -> Result<Vec<ArenaLeaderboardEntry>, String> {
    let chapter = chapter.max(1);
    let track = track_for_chapter(chapter);
    let limit = limit.clamp(1, 1000) as i64;
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT account_id, hype, division, matches_played, eliminations, wins \
                 FROM arena_progress WHERE chapter = ?1 AND is_bot = 0 \
                 ORDER BY hype DESC, wins DESC, eliminations DESC, account_id ASC LIMIT ?2",
            )
            .map_err(|e| format!("arena leaderboard prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![chapter as i64, limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(|e| format!("arena leaderboard query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            let (account_id, hype, division, matches, elims, wins) =
                row.map_err(|e| format!("arena leaderboard row failed: {e}"))?;
            out.push(ArenaLeaderboardEntry {
                rank: out.len() + 1,
                display_name: account_id.clone(),
                account_id,
                chapter,
                mode: track.mode.clone(),
                hype,
                division,
                matches_played: matches,
                eliminations: elims,
                wins,
            });
        }
        Ok(out)
    })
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
    headers: &HeaderMap,
    state: &AppState,
    query: &HashMap<String, String>,
    fallback: Option<u32>,
) -> u32 {
    if let Some(fallback) = fallback {
        return fallback.max(1);
    }
    if let Some(raw) = query_value(query, &["chapter"]) {
        let cleaned = raw
            .trim()
            .to_ascii_lowercase()
            .trim_start_matches("chapter")
            .trim_start_matches("ch")
            .trim_start_matches('#')
            .trim()
            .to_string();
        if let Ok(ch) = cleaned.parse::<u32>() {
            return ch.max(1);
        }
    }
    chapter_for_build(&request_build(headers, state, query)).unwrap_or(1)
}

async fn http_tracks(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let build = request_build(&headers, &state, &query);
    let current = track_for_build(&build);
    let all = if query_value(&query, &["all"]).is_some() {
        all_tracks()
    } else {
        tracks_through(current.chapter.max(7))
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "build": build,
            "track": current,
            "tracks": all,
            "humanOnlyLeaderboards": true,
        })),
    )
        .into_response()
}

async fn http_progress(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(account_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let chapter = request_chapter(&headers, &state, &query, None);
    match get_arena_progress(state.store.db(), &account_id, chapter) {
        Ok(progress) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "progress": progress })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_record_match(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let value: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(err) => {
                return api_error(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {err}"))
                    .into_response()
            }
        }
    };
    let mut submission: ArenaMatchSubmission = match serde_json::from_value(value.clone()) {
        Ok(s) => s,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid arena submission: {err}"),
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
        submission.account_id = "ProjectR_OfflineUser".to_string();
    }
    if submission.chapter.is_none() {
        submission.chapter = Some(request_chapter(&headers, &state, &HashMap::new(), None));
    }
    let now = value
        .get("now")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(Utc::now);
    match record_arena_match(state.store.db(), &submission, now) {
        Ok(outcome) => {
            let rewards = if submission.is_bot {
                json!({ "blocked": true, "reason": "bots cannot earn Arena/Ranked rewards" })
            } else {
                crate::arena_rewards::apply_arena_match_rewards(
                    &state.store,
                    &submission.account_id,
                    &outcome,
                    &submission.mode,
                    now,
                )
                .unwrap_or_else(|err| json!({ "error": err }))
            };
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "match": outcome, "rewards": rewards })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn http_leaderboard(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path(chapter): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let parsed_chapter = request_chapter(&headers, &state, &query, chapter.parse::<u32>().ok());
    let limit = query_value(&query, &["limit"])
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    match arena_leaderboard(state.store.db(), parsed_chapter, limit) {
        Ok(entries) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "chapter": parsed_chapter,
                "track": track_for_chapter(parsed_chapter),
                "humanOnly": true,
                "entries": entries,
                "count": entries.len(),
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/arena/tracks", get(http_tracks))
        .route("/api/projectr/ranked/tracks", get(http_tracks))
        .route(
            "/api/projectr/arena/progress/:account_id",
            get(http_progress),
        )
        .route("/api/projectr/arena/match", post(http_record_match))
        .route("/api/projectr/arena/progress", post(http_record_match))
        .route(
            "/api/projectr/arena/leaderboard",
            get(http_leaderboard_current),
        )
        .route(
            "/api/projectr/arena/leaderboard/:chapter",
            get(http_leaderboard),
        )
}

async fn http_leaderboard_current(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let chapter = request_chapter(&headers, &state, &query, None);
    let limit = query_value(&query, &["limit"])
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    match arena_leaderboard(state.store.db(), chapter, limit) {
        Ok(entries) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "chapter": chapter,
                "track": track_for_chapter(chapter),
                "humanOnly": true,
                "entries": entries,
                "count": entries.len(),
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::era::CompetitiveEra;
    use project_r_shared::ProjectRConfig;

    fn temp_store() -> (std::sync::Arc<crate::db::VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_arena_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        let store = crate::db::VaultStore::open(&config).expect("open store");
        (store, dir)
    }

    #[test]
    fn tracks_cover_every_chapter_and_future_without_ceiling() {
        assert_eq!(track_for_chapter(1).era, CompetitiveEra::PreArenaEra);
        assert_eq!(track_for_chapter(2).era, CompetitiveEra::ClassicArenaEra);
        assert_eq!(
            track_for_chapter(4).era,
            CompetitiveEra::ModernRankedHabaneroEra
        );
        assert_eq!(track_for_chapter(7).mode, "Ranked");
        let future = track_for_chapter(15);
        assert_eq!(future.chapter, 15);
        assert_eq!(future.era, CompetitiveEra::ModernRankedHabaneroEra);
        assert!(future.human_only);
        assert_eq!(track_for_build("++Fortnite+Release-45.00-CL-1").chapter, 8);
        assert_eq!(
            track_for_build("++Fortnite+Release-12.41-CL-1").mode,
            "Arena"
        );
        assert!(tracks_through(10).len() == 10);
        assert!(all_tracks().len() >= 7);
        let ch4 = track_for_chapter(4);
        assert_eq!(ch4.divisions.len(), 10);
        assert_eq!(ch4.divisions.first().unwrap().name, "Bronze");
        assert_eq!(ch4.divisions.first().unwrap().min_hype, 0);
        assert_eq!(ch4.divisions.last().unwrap().name, "Unreal");
        assert_eq!(ch4.divisions.last().unwrap().min_hype, 15_000);
        assert_eq!(ch4.divisions.last().unwrap().max_hype, None);
        assert!(ch4.ranked_synced);
        assert_eq!(ch4.siphon_per_elim, 50);
        assert_eq!(ch4.material_caps.wood, 500);
        assert_eq!(ch4.material_caps.stone, 500);
        assert_eq!(ch4.material_caps.metal, 500);
        assert!((ch4.vbucks_multiplier - 1.5).abs() < f64::EPSILON);
        assert!((ch4.xp_multiplier - 1.25).abs() < f64::EPSILON);
        let ch1 = track_for_chapter(1);
        assert_eq!(ch1.divisions.len(), 10);
        assert_eq!(ch1.divisions.last().unwrap().min_hype, 15_000);
    }

    #[test]
    fn hype_persists_and_bots_never_enter_human_leaderboard() {
        let (store, dir) = temp_store();
        let db = store.db();
        let now = Utc::now();
        let human = ArenaMatchSubmission {
            account_id: "arena_human".to_string(),
            chapter: Some(4),
            placement: 1,
            eliminations: 5,
            is_bot: false,
            ..Default::default()
        };
        let outcome = record_arena_match(db, &human, now).unwrap();
        assert_eq!(outcome.placement_points, 65);
        assert_eq!(outcome.elimination_hype, 250);
        assert_eq!(outcome.hype_after, 315);
        assert_eq!(outcome.division_after, "Bronze");
        let progress = get_arena_progress(db, "arena_human", 4).unwrap();
        assert_eq!(progress.hype, 315);
        assert_eq!(progress.matches_played, 1);
        assert_eq!(progress.wins, 1);

        let bot = ArenaMatchSubmission {
            account_id: "arena_bot".to_string(),
            chapter: Some(4),
            placement: 1,
            eliminations: 99,
            is_bot: true,
            ..Default::default()
        };
        let bot_outcome = record_arena_match(db, &bot, now).unwrap();
        assert_eq!(bot_outcome.hype_gained, 0);
        assert_eq!(get_arena_progress(db, "arena_bot", 4).unwrap().hype, 0);
        let board = arena_leaderboard(db, 4, 100).unwrap();
        assert_eq!(board.len(), 1);
        assert_eq!(board[0].account_id, "arena_human");
        assert_eq!(board[0].hype, 315);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
