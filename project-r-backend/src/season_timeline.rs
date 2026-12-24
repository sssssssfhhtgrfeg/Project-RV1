#![allow(dead_code)]

//! Single-active-chapter community timeline backed by the SQLite
//! `server_state` table. Only the live chapter finale build is accepted at
//! login/matchmaking, and `/season advance` archives the completed chapter,
//! soft-resets seasonal Hype/Rank, and carries every player vault forward.

use crate::db::{DbPool, VaultStore};
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use project_r_shared::season_timeline::{
    finale_by_code, first_finale, next_chapter_code, ChapterFinale, TOTAL_FINALE_PHASES,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const SERVER_STATE_TABLE: &str = "server_state";

/// Authoritative live chapter state stored in the single-row `server_state`
/// table (`id = 1`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommunityServerState {
    pub active_chapter_code: String,
    pub active_chapter: u32,
    pub phase: u32,
    pub total_phases: u32,
    pub active_build_version: String,
    pub active_dll_name: String,
    pub optional_toggle: bool,
    pub optional_build_version: Option<String>,
    pub optional_dll_name: Option<String>,
    pub open_ended: bool,
    pub archive_sequence: u32,
    pub label: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct BuildGateError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub active_chapter_code: String,
    pub live_build_version: String,
    pub gameserver_dll: String,
}

impl BuildGateError {
    pub fn json(&self) -> Value {
        json!({
            "error": self.message,
            "code": self.code,
            "activeChapterCode": self.active_chapter_code,
            "liveBuildVersion": self.live_build_version,
            "gameserverDll": self.gameserver_dll,
            "allowedBuilds": [self.live_build_version],
            "humanOnly": false,
        })
    }
}

fn row_to_state(row: &rusqlite::Row<'_>) -> rusqlite::Result<CommunityServerState> {
    let code: String = row.get(0)?;
    let fallback = finale_by_code(&code).unwrap_or_else(first_finale);
    let optional_build: Option<String> = row.get(5)?;
    let optional_toggle: i64 = row.get(4)?;
    let active_build: String = row.get(1)?;
    let active_dll: String = row.get(2)?;
    let phase: i64 = row.get(3)?;
    let archive_sequence: i64 = row.get(6)?;
    let updated_at: String = row.get(7)?;
    Ok(CommunityServerState {
        active_chapter_code: fallback.code.clone(),
        active_chapter: fallback.chapter,
        phase: phase.max(1) as u32,
        total_phases: TOTAL_FINALE_PHASES,
        active_build_version: active_build,
        active_dll_name: active_dll,
        optional_toggle: optional_toggle != 0,
        optional_build_version: optional_build.or_else(|| fallback.optional_build_version.clone()),
        optional_dll_name: fallback.optional_dll_name.clone(),
        open_ended: fallback.open_ended,
        archive_sequence: archive_sequence.max(0) as u32,
        label: fallback.label,
        updated_at,
    })
}

/// Load the single authoritative `server_state` row, inserting the Phase 1
/// Chapter 1 Finale default if the table was reset.
pub fn load_server_state(db: &DbPool) -> Result<CommunityServerState, String> {
    let state = db.with_read(|conn| {
        conn.query_row(
            "SELECT active_chapter_code, active_build_version, active_dll_name, phase, \
             optional_toggle, optional_build_version, archive_sequence, updated_at \
             FROM server_state WHERE id = 1",
            [],
            row_to_state,
        )
        .optional()
        .map_err(|e| format!("server_state read failed: {e}"))
    })?;
    if let Some(state) = state {
        return Ok(state);
    }
    let first = first_finale();
    let now = Utc::now().to_rfc3339();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO server_state (id, active_chapter_code, active_build_version, \
             active_dll_name, phase, optional_toggle, optional_build_version, archive_sequence, \
             updated_at) VALUES (1, ?1, ?2, ?3, ?4, 0, ?5, 0, ?6)",
            params![
                first.code,
                first.build_version,
                first.dll_name,
                first.phase as i64,
                first.optional_build_version,
                now,
            ],
        )
        .map_err(|e| format!("server_state seed failed: {e}"))?;
        Ok(())
    })?;
    load_server_state(db)
}

pub fn save_server_state(db: &DbPool, state: &CommunityServerState) -> Result<(), String> {
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO server_state (id, active_chapter_code, active_build_version, \
             active_dll_name, phase, optional_toggle, optional_build_version, archive_sequence, \
             updated_at) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT(id) DO UPDATE SET active_chapter_code = excluded.active_chapter_code, \
             active_build_version = excluded.active_build_version, \
             active_dll_name = excluded.active_dll_name, phase = excluded.phase, \
             optional_toggle = excluded.optional_toggle, \
             optional_build_version = excluded.optional_build_version, \
             archive_sequence = excluded.archive_sequence, updated_at = excluded.updated_at",
            params![
                state.active_chapter_code,
                state.active_build_version,
                state.active_dll_name,
                state.phase as i64,
                i64::from(state.optional_toggle),
                state.optional_build_version,
                state.archive_sequence as i64,
                state.updated_at,
            ],
        )
        .map_err(|e| format!("server_state write failed: {e}"))?;
        Ok(())
    })
}

/// The finale definition for the active chapter.
pub fn active_finale(state: &CommunityServerState) -> ChapterFinale {
    finale_by_code(&state.active_chapter_code).unwrap_or_else(first_finale)
}

/// Build the server is actually running (optional OG/Remix build included).
pub fn effective_build_version(state: &CommunityServerState) -> String {
    let finale = active_finale(state);
    let live = finale.live_build(state.optional_toggle);
    // `server_state.active_build_version` is authoritative when it matches the
    // live finale (for example CH7+ v44.10+ / v45.00+ during open-ended play).
    if state.active_build_version.trim().is_empty() {
        live
    } else if state.active_chapter_code == "CH7+" && state.optional_toggle {
        state.active_build_version.clone()
    } else {
        live
    }
}

pub fn effective_dll_name(state: &CommunityServerState) -> String {
    let finale = active_finale(state);
    let live = finale.live_dll(state.optional_toggle);
    if state.active_dll_name.trim().is_empty() {
        live
    } else {
        state.active_dll_name.clone()
    }
}

/// Gate a client build against the currently live chapter finale.
/// `None`/empty means the client did not advertise a build and passes with the
/// live build. Mismatches return a clear message with the live build + DLL.
pub fn gate_client_build(
    db: &DbPool,
    requested: Option<&str>,
) -> Result<(CommunityServerState, String), BuildGateError> {
    let state = load_server_state(db).map_err(|err| BuildGateError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        code: "SEASON_STATE_UNAVAILABLE",
        message: format!("Community season state is unavailable: {err}"),
        active_chapter_code: "CH1".to_string(),
        live_build_version: "10.40".to_string(),
        gameserver_dll: "ProjectR_GS_v10_40.dll".to_string(),
    })?;
    let finale = active_finale(&state);
    let live_build = effective_build_version(&state);
    let dll = effective_dll_name(&state);
    let Some(raw) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok((state, live_build));
    };
    // Accept ONLY the effective live build. On optional OG/Remix chapters the
    // base build is rejected while the toggle is active. CH7+ is open-ended:
    // v43.11, v44.10+ and every future v45.00+ build pass.
    let lower = raw.to_ascii_lowercase();
    let live_lower = live_build.to_ascii_lowercase();
    let live_match = lower.contains(&live_lower);
    let ch7_base = finale.open_ended && lower.contains(&finale.build_version.to_ascii_lowercase());
    let future_ch7 = if finale.open_ended {
        project_r_shared::era::parse_build_version(raw)
            .map(|parsed| {
                !parsed.ot
                    && !parsed.cert
                    && (parsed.major >= 45 || (parsed.major == 44 && parsed.minor >= 10))
            })
            .unwrap_or(false)
    } else {
        false
    };
    if live_match || ch7_base {
        return Ok((state, live_build));
    }
    if future_ch7 {
        let parsed = project_r_shared::era::parse_build_version(raw)
            .map(|p| p.version_string())
            .unwrap_or(live_build.clone());
        return Ok((state, parsed));
    }
    let allowed = finale.allowed_builds(state.optional_toggle);
    let message = format!(
        "{}; client build '{}' is not allowed. Launch v{} with {} (allowed builds: {}).",
        finale.live_message(state.optional_toggle),
        raw,
        live_build,
        dll,
        allowed.join(", ")
    );
    Err(BuildGateError {
        status: StatusCode::FORBIDDEN,
        code: "CHAPTER_BUILD_MISMATCH",
        message,
        active_chapter_code: state.active_chapter_code,
        live_build_version: live_build,
        gameserver_dll: dll,
    })
}

/// Full status payload consumed by `/api/projectr/status` and the launcher.
pub fn status_json(state: &CommunityServerState, client_build: Option<&str>) -> Value {
    let finale = active_finale(state);
    let live_build = effective_build_version(state);
    let dll = effective_dll_name(state);
    let allowed = active_allowed_builds(state);
    let build_accepted = client_build
        .map(|raw| {
            gate_client_build_from_state(state, raw)
                .map(|_| true)
                .unwrap_or(false)
        })
        .unwrap_or(true);
    json!({
        "ok": true,
        "activeChapterCode": state.active_chapter_code,
        "activeChapter": state.active_chapter,
        "phase": state.phase,
        "totalPhases": state.total_phases,
        "label": state.label,
        "activeBuildVersion": live_build,
        "liveBuildVersion": live_build,
        "gameserverDll": dll,
        "activeDllName": dll,
        "optionalToggle": state.optional_toggle,
        "optionalBuildVersion": state.optional_build_version,
        "optionalDllName": state.optional_dll_name,
        "openEnded": state.open_ended || finale.open_ended,
        "allowedBuilds": allowed,
        "archiveSequence": state.archive_sequence,
        "clientBuild": client_build,
        "buildAccepted": build_accepted,
        "message": format!(
            "{} is live. Launch v{} with {}.",
            finale.live_message(state.optional_toggle),
            live_build,
            dll
        ),
        "launcher": {
            "targetBuildVersion": live_build,
            "gameserverDll": dll,
            "required": true,
            "autoLaunchActiveBuild": true,
        },
        "updatedAt": state.updated_at,
    })
}

fn active_allowed_builds(state: &CommunityServerState) -> Vec<String> {
    let finale = active_finale(state);
    let mut allowed = finale.allowed_builds(state.optional_toggle);
    if finale.open_ended && state.optional_toggle {
        for extra in ["44.10", "45.00"] {
            if !allowed.iter().any(|b| b == extra) {
                allowed.push(extra.to_string());
            }
        }
    }
    allowed
}

/// Pure gate helper for an already-loaded state (no DB access).
pub fn gate_client_build_from_state(
    state: &CommunityServerState,
    requested: &str,
) -> Result<String, String> {
    let finale = active_finale(state);
    let live_build = effective_build_version(state);
    let dll = effective_dll_name(state);
    let raw = requested.trim();
    if raw.is_empty() {
        return Ok(live_build);
    }
    if raw.eq_ignore_ascii_case(&live_build)
        || (finale.open_ended && raw.eq_ignore_ascii_case(&finale.build_version))
    {
        return Ok(live_build);
    }
    if finale.open_ended {
        if let Some(parsed) = project_r_shared::era::parse_build_version(raw) {
            if !parsed.ot
                && !parsed.cert
                && (parsed.major >= 45 || (parsed.major == 44 && parsed.minor >= 10))
            {
                return Ok(parsed.version_string());
            }
        }
    }
    let allowed = active_allowed_builds(state);
    Err(format!(
        "{}; client build '{}' is not allowed. Launch v{} with {} (allowed builds: {}).",
        finale.live_message(state.optional_toggle),
        raw,
        live_build,
        dll,
        allowed.join(", ")
    ))
}

/// Toggle the optional OG (`v27.11` CH4) or Remix (`v32.11` CH5) build.
pub fn set_optional_toggle(
    db: &DbPool,
    enabled: bool,
    chapter_code: Option<&str>,
) -> Result<CommunityServerState, String> {
    let mut state = load_server_state(db)?;
    if let Some(code) = chapter_code.map(str::trim).filter(|c| !c.is_empty()) {
        let finale = finale_by_code(code)
            .ok_or_else(|| format!("Unknown chapter code '{code}'."))?;
        if finale.optional_build_version.is_none() && enabled {
            return Err(format!(
                "{} has no optional build toggle.",
                finale.code
            ));
        }
        state.active_chapter_code = finale.code.clone();
        state.active_chapter = finale.chapter;
        state.phase = finale.phase;
        state.optional_build_version = finale.optional_build_version.clone();
        state.optional_dll_name = finale.optional_dll_name.clone();
        state.open_ended = finale.open_ended;
        state.label = finale.label.clone();
    }
    let finale = active_finale(&state);
    if enabled && finale.optional_build_version.is_none() {
        return Err(format!("{} has no optional build toggle.", finale.code));
    }
    state.optional_toggle = enabled && finale.optional_build_version.is_some();
    state.active_build_version = finale.live_build(state.optional_toggle);
    state.active_dll_name = finale.live_dll(state.optional_toggle);
    state.updated_at = Utc::now().to_rfc3339();
    save_server_state(db, &state)?;
    Ok(state)
}

/// Persist an explicit live build for CH7+ open-ended play (`v44.10+`/`v45.00+`).
pub fn set_open_ended_build(db: &DbPool, build: &str) -> Result<CommunityServerState, String> {
    let mut state = load_server_state(db)?;
    if state.active_chapter_code != "CH7+" {
        return Err(format!(
            "Open-ended build selection is only available on CH7+ (active: {}).",
            state.active_chapter_code
        ));
    }
    let parsed = project_r_shared::era::parse_build_version(build)
        .ok_or_else(|| format!("Invalid build version '{build}'."))?;
    if parsed.ot || parsed.cert || parsed.major == 0 {
        return Err("CH7+ requires a numeric release build (v43.11, v44.10+, v45.00+).".to_string());
    }
    let live = if parsed.major == 43 && parsed.minor == 11 {
        "43.11".to_string()
    } else if (parsed.major == 44 && parsed.minor >= 10) || parsed.major >= 45 {
        parsed.version_string()
    } else {
        return Err(format!(
            "Build '{build}' is not accepted by the open-ended CH7+ finale (v43.11, v44.10+, v45.00+)."
        ));
    };
    let finale = active_finale(&state);
    state.optional_toggle = live != "43.11";
    state.optional_build_version = Some(live.clone());
    state.optional_dll_name = Some(finale.dll_name.clone());
    state.active_build_version = live;
    state.active_dll_name = finale.dll_name;
    state.updated_at = Utc::now().to_rfc3339();
    save_server_state(db, &state)?;
    Ok(state)
}

// ---------------------------------------------------------------------------
// Archiving, season advance, and soft reset
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaArchiveEntry {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionArchiveEntry {
    pub event_id: String,
    pub event_kind: String,
    pub bundle_id: String,
    pub account_id: String,
    pub display_name: String,
    pub template_ids: Vec<String>,
    pub vbucks: i64,
    pub granted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonArchive {
    pub sequence: u32,
    pub chapter_code: String,
    pub build_version: String,
    pub dll_name: String,
    pub archived_at: String,
    pub arena_standings: Vec<ArenaArchiveEntry>,
    pub ranked_standings: Vec<ArenaArchiveEntry>,
    pub monthly_cup_winners: Vec<ChampionArchiveEntry>,
    pub fncs_grand_champions: Vec<ChampionArchiveEntry>,
    pub payload_json: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvanceOutcome {
    pub previous_chapter_code: String,
    pub previous_build_version: String,
    pub active_chapter_code: String,
    pub active_chapter: u32,
    pub active_build_version: String,
    pub gameserver_dll: String,
    pub phase: u32,
    pub archive: SeasonArchive,
    pub hype_rows_reset: usize,
    pub vaults_preserved: bool,
    pub message: String,
}

fn load_archived_winners(
    db: &DbPool,
    kind: &str,
) -> Result<Vec<ChampionArchiveEntry>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT g.event_id, e.kind, g.bundle_id, g.account_id, g.template_ids_json, \
                 g.vbucks, g.granted_at, COALESCE((SELECT display_name FROM fncs_standings s \
                 WHERE s.event_id = g.event_id AND s.account_id = g.account_id \
                 ORDER BY s.total_points DESC LIMIT 1), g.account_id) \
                 FROM fncs_grants g LEFT JOIN fncs_events e ON e.event_id = g.event_id \
                 WHERE g.grant_kind IN ('champion', 'monthly_cup') \
                 AND (e.kind = ?1 OR (?1 = 'monthly_cup' AND g.grant_kind = 'monthly_cup') \
                      OR (?1 = 'fncs_major' AND g.grant_kind = 'champion')) \
                 ORDER BY g.granted_at DESC",
            )
            .map_err(|e| format!("archive winners prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![kind], |row| {
                let event_kind: Option<String> = row.get(1)?;
                let templates_raw: String = row.get(4)?;
                Ok(ChampionArchiveEntry {
                    event_id: row.get(0)?,
                    event_kind: event_kind.unwrap_or_else(|| kind.to_string()),
                    bundle_id: row.get(2)?,
                    account_id: row.get(3)?,
                    display_name: row.get(7)?,
                    template_ids: serde_json::from_str(&templates_raw).unwrap_or_default(),
                    vbucks: row.get(5)?,
                    granted_at: row.get(6)?,
                })
            })
            .map_err(|e| format!("archive winners query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("archive winners row failed: {e}"))?);
        }
        Ok(out)
    })
}

fn load_arena_archive_rows(db: &DbPool, chapter: u32) -> Result<Vec<ArenaArchiveEntry>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT p.account_id, p.account_id, p.chapter, p.mode, p.hype, p.division, \
                 p.matches_played, p.eliminations, p.wins \
                 FROM arena_progress p \
                 WHERE p.is_bot = 0 AND p.chapter = ?1 \
                 ORDER BY p.hype DESC, p.wins DESC, p.account_id ASC",
            )
            .map_err(|e| format!("arena archive prepare failed: {e}"))?;
        let rows = stmt
            .query_map(params![chapter as i64], |row| {
                Ok(ArenaArchiveEntry {
                    account_id: row.get(0)?,
                    display_name: row.get(1)?,
                    chapter: row.get::<_, i64>(2)? as u32,
                    mode: row.get(3)?,
                    hype: row.get(4)?,
                    division: row.get(5)?,
                    matches_played: row.get(6)?,
                    eliminations: row.get(7)?,
                    wins: row.get(8)?,
                })
            })
            .map_err(|e| format!("arena archive query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("arena archive row failed: {e}"))?);
        }
        Ok(out)
    })
}

/// Archive the active chapter's Arena/Ranked standings, Monthly Cup winners,
/// and FNCS Grand Champions into `season_archives`.
pub fn archive_current_chapter(store: &VaultStore) -> Result<SeasonArchive, String> {
    let db = store.db();
    let state = load_server_state(db)?;
    let now = Utc::now().to_rfc3339();
    let sequence = state.archive_sequence.saturating_add(1);
    let all_rows = load_arena_archive_rows(db, state.active_chapter)?;
    let arena_standings: Vec<ArenaArchiveEntry> = all_rows
        .iter()
        .filter(|entry| !entry.mode.eq_ignore_ascii_case("Ranked"))
        .cloned()
        .collect();
    let ranked_standings: Vec<ArenaArchiveEntry> = all_rows
        .iter()
        .filter(|entry| entry.mode.eq_ignore_ascii_case("Ranked"))
        .cloned()
        .collect();
    let monthly_cup_winners = load_archived_winners(db, "monthly_cup")?;
    let fncs_grand_champions = load_archived_winners(db, "fncs_major")?;
    let payload = json!({
        "sequence": sequence,
        "chapterCode": state.active_chapter_code,
        "chapter": state.active_chapter,
        "buildVersion": effective_build_version(&state),
        "gameserverDll": effective_dll_name(&state),
        "archivedAt": now,
        "arenaStandings": arena_standings,
        "rankedStandings": ranked_standings,
        "monthlyCupWinners": monthly_cup_winners,
        "fncsGrandChampions": fncs_grand_champions,
    });
    let payload_text = serde_json::to_string(&payload)
        .map_err(|e| format!("archive payload serialize failed: {e}"))?;
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO season_archives (sequence, chapter_code, build_version, dll_name, \
             archived_at, payload_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                sequence as i64,
                state.active_chapter_code,
                effective_build_version(&state),
                effective_dll_name(&state),
                now,
                payload_text,
            ],
        )
        .map_err(|e| format!("season archive write failed: {e}"))?;
        Ok(())
    })?;
    let chapter_code = state.active_chapter_code.clone();
    let build_version = effective_build_version(&state);
    let dll_name = effective_dll_name(&state);
    Ok(SeasonArchive {
        sequence,
        chapter_code,
        build_version,
        dll_name,
        archived_at: now,
        arena_standings,
        ranked_standings,
        monthly_cup_winners,
        fncs_grand_champions,
        payload_json: payload,
    })
}

pub fn list_season_archives(db: &DbPool) -> Result<Vec<Value>, String> {
    db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT sequence, chapter_code, build_version, dll_name, archived_at, payload_json \
                 FROM season_archives ORDER BY sequence DESC, id DESC",
            )
            .map_err(|e| format!("season archives prepare failed: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                let payload_raw: String = row.get(5)?;
                let payload: Value = serde_json::from_str(&payload_raw).unwrap_or(Value::Null);
                Ok(json!({
                    "sequence": row.get::<_, i64>(0)?,
                    "chapterCode": row.get::<_, String>(1)?,
                    "buildVersion": row.get::<_, String>(2)?,
                    "gameserverDll": row.get::<_, String>(3)?,
                    "archivedAt": row.get::<_, String>(4)?,
                    "arenaStandings": payload.get("arenaStandings").cloned().unwrap_or(json!([])),
                    "rankedStandings": payload.get("rankedStandings").cloned().unwrap_or(json!([])),
                    "monthlyCupWinners": payload.get("monthlyCupWinners").cloned().unwrap_or(json!([])),
                    "fncsGrandChampions": payload.get("fncsGrandChampions").cloned().unwrap_or(json!([])),
                }))
            })
            .map_err(|e| format!("season archives query failed: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("season archives row failed: {e}"))?);
        }
        Ok(out)
    })
}

fn soft_reset_seasonal_rank(db: &DbPool, next_chapter: u32) -> Result<usize, String> {
    let base_division = crate::arena::track_for_chapter(next_chapter)
        .divisions
        .first()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Bronze".to_string());
    let now = Utc::now().to_rfc3339();
    db.with_tx(|tx| {
        let changed = tx
            .execute(
                "UPDATE arena_progress SET hype = 0, division = ?1, matches_played = 0, \
                 eliminations = 0, wins = 0, updated_at = ?2 WHERE is_bot = 0",
                params![base_division, now],
            )
            .map_err(|e| format!("season hype reset failed: {e}"))?;
        Ok(changed)
    })
}

/// `/season advance`: archive the completed chapter, switch to the next
/// chapter finale, soft-reset seasonal Hype/Rank, and keep 100% of every
/// player's vault (V-Bucks, cosmetics, schematics, heroes, trophies) intact.
/// `target_code` lets an operator jump directly to a specific chapter finale.
pub fn advance_season(
    store: &VaultStore,
    target_code: Option<&str>,
) -> Result<AdvanceOutcome, String> {
    let db = store.db();
    let previous = load_server_state(db)?;
    let previous_build = effective_build_version(&previous);
    let previous_dll = effective_dll_name(&previous);
    let archive = archive_current_chapter(store)?;

    let next_code = match target_code.map(str::trim).filter(|c| !c.is_empty()) {
        Some(requested) => {
            let finale = finale_by_code(requested)
                .ok_or_else(|| format!("Unknown chapter code '{requested}'."))?;
            finale.code
        }
        None => next_chapter_code(&previous.active_chapter_code),
    };
    let next = finale_by_code(&next_code).unwrap_or_else(first_finale);
    let staying_open_ended = next.code == previous.active_chapter_code && next.open_ended;
    let optional_toggle = staying_open_ended && previous.optional_toggle;
    let now = Utc::now().to_rfc3339();
    let mut state = CommunityServerState {
        active_chapter_code: next.code.clone(),
        active_chapter: next.chapter,
        phase: next.phase,
        total_phases: TOTAL_FINALE_PHASES,
        active_build_version: next.live_build(optional_toggle),
        active_dll_name: next.live_dll(optional_toggle),
        optional_toggle,
        optional_build_version: next.optional_build_version.clone(),
        optional_dll_name: next.optional_dll_name.clone(),
        open_ended: next.open_ended,
        archive_sequence: archive.sequence,
        label: next.label.clone(),
        updated_at: now,
    };
    // CH7+ keeps an explicit open-ended live build (v44.10+ / v45.00+) when
    // advancing the open-ended phase; other chapters reset to the finale build.
    if staying_open_ended && !previous.active_build_version.trim().is_empty() {
        state.active_build_version = previous_build.clone();
        state.active_dll_name = previous_dll.clone();
    }
    save_server_state(db, &state)?;
    let hype_rows_reset = soft_reset_seasonal_rank(db, state.active_chapter)?;
    // A season advance must never leave the previous chapter's game server
    // process running.
    let _ = crate::gs_manager::stop_active_if_mismatch(db);
    let message = format!(
        "Season advanced from {} (v{}) to {} (v{} / {}). Archived {} Arena/Ranked rows, {} Monthly Cup winners and {} FNCS Grand Champions. Seasonal Hype/Rank reset; all player vaults preserved.",
        previous.active_chapter_code,
        previous_build,
        state.active_chapter_code,
        state.active_build_version,
        state.active_dll_name,
        archive.arena_standings.len() + archive.ranked_standings.len(),
        archive.monthly_cup_winners.len(),
        archive.fncs_grand_champions.len(),
    );
    Ok(AdvanceOutcome {
        previous_chapter_code: previous.active_chapter_code,
        previous_build_version: previous_build,
        active_chapter_code: state.active_chapter_code.clone(),
        active_chapter: state.active_chapter,
        active_build_version: state.active_build_version.clone(),
        gameserver_dll: state.active_dll_name.clone(),
        phase: state.phase,
        archive,
        hype_rows_reset,
        vaults_preserved: true,
        message,
    })
}

// ---------------------------------------------------------------------------
// HTTP routes
// ---------------------------------------------------------------------------

fn query_value<'a>(query: &'a HashMap<String, String>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| query.get(*key).map(String::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    match crate::security::admin_access_for_runtime(&state.shield, headers, None) {
        Ok(()) => Ok(()),
        Err(status) => {
            let body = if status == StatusCode::FORBIDDEN {
                json!({ "error": "Forbidden: admin or dev role required." })
            } else {
                json!({
                    "error": "Admin authentication required. Send Authorization: Bearer <admin key/JWT/dev session>.",
                    "wwwAuthenticate": "Bearer realm=\"ProjectR Admin\""
                })
            };
            Err((status, Json(body)).into_response())
        }
    }
}

fn parse_body_value(body: &Bytes) -> Value {
    if body.is_empty() {
        return json!({});
    }
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

pub async fn http_status(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let current = match load_server_state(state.store.db()) {
        Ok(state) => state,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let client_build = query_value(&query, &["build", "buildVersion", "version"])
        .map(str::to_string)
        .or_else(|| {
            headers
                .get("x-projectr-build")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            headers
                .get("user-agent")
                .and_then(|value| value.to_str().ok())
                .and_then(project_r_shared::era::parse_build_version)
                .map(|parsed| parsed.version_string())
        });
    let mut payload = status_json(&current, client_build.as_deref());
    if let Some(build) = client_build.as_deref() {
        match gate_client_build_from_state(&current, build) {
            Ok(_) => {
                payload["buildAccepted"] = json!(true);
            }
            Err(err) => {
                payload["buildAccepted"] = json!(false);
                payload["gateError"] = json!(err);
            }
        }
    }
    (StatusCode::OK, Json(payload)).into_response()
}

pub async fn http_season_archives(
    State(state): State<std::sync::Arc<AppState>>,
) -> impl IntoResponse {
    match list_season_archives(state.store.db()) {
        Ok(archives) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "archives": archives, "count": archives.len() })),
        ),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err),
    }
}

pub async fn http_season_advance(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_admin(&state, &headers) {
        return resp;
    }
    let value = parse_body_value(&body);
    let target = value
        .get("target")
        .or_else(|| value.get("chapterCode"))
        .or_else(|| value.get("chapter"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| query_value(&query, &["target", "chapter", "chapterCode"]).map(str::to_string));
    match advance_season(&state.store, target.as_deref()) {
        Ok(outcome) => {
            let current = load_server_state(state.store.db()).unwrap_or_else(|_| {
                CommunityServerState {
                    active_chapter_code: outcome.active_chapter_code.clone(),
                    active_chapter: outcome.active_chapter,
                    phase: outcome.phase,
                    total_phases: TOTAL_FINALE_PHASES,
                    active_build_version: outcome.active_build_version.clone(),
                    active_dll_name: outcome.gameserver_dll.clone(),
                    optional_toggle: false,
                    optional_build_version: None,
                    optional_dll_name: None,
                    open_ended: outcome.active_chapter_code == "CH7+",
                    archive_sequence: outcome.archive.sequence,
                    label: String::new(),
                    updated_at: Utc::now().to_rfc3339(),
                }
            });
            let _ = state.xmpp_tx.send(crate::xmpp::build_profile_refresh_stanza(
                "season",
                "SeasonAdvance",
            ));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "advanced": true,
                    "outcome": outcome,
                    "status": status_json(&current, None),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub async fn http_season_command(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_admin(&state, &headers) {
        return resp;
    }
    let value = parse_body_value(&body);
    let command = value
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let lower = command.to_ascii_lowercase();
    if lower == "/season advance" || lower == "season advance" || lower == "/season advance now" {
        let target = value
            .get("target")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        return advance_response(&state, target.as_deref());
    }
    api_error(
        StatusCode::BAD_REQUEST,
        "Unknown season command. Use /season advance.",
    )
    .into_response()
}

fn advance_response(state: &AppState, target: Option<&str>) -> Response {
    match advance_season(&state.store, target) {
        Ok(outcome) => {
            let current = load_server_state(state.store.db()).unwrap_or_else(|_| {
                CommunityServerState {
                    active_chapter_code: outcome.active_chapter_code.clone(),
                    active_chapter: outcome.active_chapter,
                    phase: outcome.phase,
                    total_phases: TOTAL_FINALE_PHASES,
                    active_build_version: outcome.active_build_version.clone(),
                    active_dll_name: outcome.gameserver_dll.clone(),
                    optional_toggle: false,
                    optional_build_version: None,
                    optional_dll_name: None,
                    open_ended: outcome.active_chapter_code == "CH7+",
                    archive_sequence: outcome.archive.sequence,
                    label: String::new(),
                    updated_at: Utc::now().to_rfc3339(),
                }
            });
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "advanced": true,
                    "outcome": outcome,
                    "status": status_json(&current, None),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToggleRequest {
    #[serde(default, alias = "optional_toggle")]
    optional_toggle: bool,
    #[serde(default, alias = "chapter_code")]
    chapter_code: Option<String>,
    #[serde(default, alias = "active_build_version", alias = "build")]
    build_version: Option<String>,
}

pub async fn http_season_toggle(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_admin(&state, &headers) {
        return resp;
    }
    let req: ToggleRequest = match serde_json::from_slice(&body) {
        Ok(req) => req,
        Err(err) => {
            return api_error(StatusCode::BAD_REQUEST, format!("Invalid toggle body: {err}"))
                .into_response()
        }
    };
    let current = match load_server_state(state.store.db()) {
        Ok(state) => state,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let target_code = req
        .chapter_code
        .as_deref()
        .or_else(|| if current.active_chapter_code == "CH7+" || req.build_version.is_some() { Some(current.active_chapter_code.as_str()) } else { None });
    let updated = if current.active_chapter_code == "CH7+" && req.build_version.is_some() {
        set_open_ended_build(state.store.db(), req.build_version.as_deref().unwrap_or(""))
    } else {
        set_optional_toggle(state.store.db(), req.optional_toggle, target_code)
    };
    match updated {
        Ok(state) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "status": status_json(&state, None) })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/status", get(http_status))
        .route("/api/projectr/season", get(http_status))
        .route("/api/projectr/season/status", get(http_status))
        .route("/api/projectr/season/archives", get(http_season_archives))
        .route("/api/projectr/season/advance", post(http_season_advance))
        .route("/api/projectr/season/command", post(http_season_command))
        .route("/api/projectr/season/toggle", post(http_season_toggle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (std::sync::Arc<VaultStore>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_season_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = project_r_shared::ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        let store = VaultStore::open(&config).expect("open store");
        (store, dir)
    }

    #[test]
    fn initial_state_is_chapter1_finale_and_gate_rejects_other_builds() {
        let (store, dir) = temp_store();
        let db = store.db();
        let state = load_server_state(db).unwrap();
        assert_eq!(state.active_chapter_code, "CH1");
        assert_eq!(state.active_build_version, "10.40");
        assert_eq!(state.active_dll_name, "ProjectR_GS_v10_40.dll");
        assert_eq!(state.phase, 1);

        let (_, live) = gate_client_build(db, Some("++Fortnite+Release-10.40-CL-42")).unwrap();
        assert_eq!(live, "10.40");
        let err = gate_client_build(db, Some("++Fortnite+Release-44.10-CL-1")).unwrap_err();
        assert_eq!(err.status, StatusCode::FORBIDDEN);
        assert!(err.message.contains("v10.40"), "{}", err.message);
        assert!(err.message.contains("ProjectR_GS_v10_40.dll"), "{}", err.message);
        assert!(err.message.contains("44.10"), "{}", err.message);
        let status = status_json(&state, Some("44.10"));
        assert_eq!(status["buildAccepted"], json!(false));
        assert_eq!(status["launcher"]["targetBuildVersion"], json!("10.40"));
        assert_eq!(status["gameserverDll"], json!("ProjectR_GS_v10_40.dll"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn optional_toggles_and_open_ended_ch7_gate_work() {
        let (store, dir) = temp_store();
        let db = store.db();
        let err = set_optional_toggle(db, true, Some("CH1")).unwrap_err();
        assert!(err.contains("no optional"));
        let ch4 = set_optional_toggle(db, true, Some("CH4")).unwrap();
        assert_eq!(ch4.active_chapter_code, "CH4");
        assert_eq!(ch4.active_build_version, "27.11");
        assert_eq!(ch4.active_dll_name, "ProjectR_GS_v27_11.dll");
        assert!(gate_client_build(db, Some("27.11")).is_ok());
        assert!(gate_client_build(db, Some("26.30")).is_err());
        let ch4_default = set_optional_toggle(db, false, Some("CH4")).unwrap();
        assert_eq!(ch4_default.active_build_version, "26.30");
        assert!(gate_client_build(db, Some("26.30")).is_ok());

        let ch5 = set_optional_toggle(db, true, Some("CH5")).unwrap();
        assert_eq!(ch5.active_build_version, "32.11");
        assert_eq!(ch5.active_dll_name, "ProjectR_GS_v32_11.dll");

        let ch7 = set_optional_toggle(db, false, Some("CH7+")).unwrap();
        assert_eq!(ch7.active_build_version, "43.11");
        for build in ["43.11", "44.10", "45.00", "52.11"] {
            assert!(gate_client_build(db, Some(build)).is_ok(), "{build}");
        }
        assert!(gate_client_build(db, Some("44.00")).is_err());
        let future = set_open_ended_build(db, "45.00").unwrap();
        assert_eq!(future.active_build_version, "45.00");
        assert_eq!(future.active_dll_name, "ProjectR_GS_v43_11.dll");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn advance_archives_soft_resets_and_preserves_vaults() {
        let (store, dir) = temp_store();
        let db = store.db();
        // Give a player V-Bucks + cosmetic and Arena progress.
        store
            .mutate_account("season_player", |vault| {
                vault.vbucks = 12_345;
                if let Some(cc) = vault.profiles.get_mut("common_core") {
                    if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                        mtx.quantity = vault.vbucks;
                    }
                }
                if let Some(athena) = vault.profiles.get_mut("athena") {
                    athena.items.insert(
                        "AthenaCharacter:CID_SeasonKeep".to_string(),
                        project_r_shared::McpItem {
                            template_id: "AthenaCharacter:CID_SeasonKeep".to_string(),
                            attributes: json!({"item_seen": true}),
                            quantity: 1,
                        },
                    );
                }
                vault.stw_schematics.push("Schematic:SeasonKeep".to_string());
                Ok(())
            })
            .unwrap();
        db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO arena_progress (account_id, chapter, mode, hype, division, \
                 matches_played, eliminations, wins, is_bot, updated_at) \
                 VALUES ('season_player', 1, 'Arena', 900, 'Gold', 5, 12, 2, 0, ?1)",
                params![Utc::now().to_rfc3339()],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO fncs_grants (account_id, event_id, bundle_id, grant_kind, \
                 template_ids_json, vbucks, granted_at) VALUES ('season_player', \
                 'fncs_major_2026_12', 'fncs_major_ch1', 'champion', \
                 '[\"AthenaCharacter:CID_Trophy\"]', 50000, ?1)",
                params![Utc::now().to_rfc3339()],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .unwrap();

        let outcome = advance_season(&store, None).unwrap();
        assert_eq!(outcome.previous_chapter_code, "CH1");
        assert_eq!(outcome.active_chapter_code, "CH2");
        assert_eq!(outcome.active_build_version, "18.40");
        assert_eq!(outcome.gameserver_dll, "ProjectR_GS_v18_40.dll");
        assert_eq!(outcome.archive.sequence, 1);
        assert_eq!(outcome.archive.arena_standings.len(), 1);
        assert_eq!(outcome.archive.arena_standings[0].account_id, "season_player");
        assert_eq!(outcome.archive.fncs_grand_champions.len(), 1);
        assert!(outcome.vaults_preserved);
        assert!(outcome.hype_rows_reset >= 1);
        assert!(gate_client_build(db, Some("18.40")).is_ok());
        assert!(gate_client_build(db, Some("10.40")).is_err());

        let after = store.get_account("season_player").unwrap().unwrap();
        assert_eq!(after.vbucks, 12_345);
        assert!(after
            .profiles
            .get("athena")
            .unwrap()
            .items
            .contains_key("AthenaCharacter:CID_SeasonKeep"));
        assert!(after.stw_schematics.iter().any(|s| s == "Schematic:SeasonKeep"));
        let progress = crate::arena::get_arena_progress(db, "season_player", 2).unwrap();
        assert_eq!(progress.hype, 0);
        // Archived standings stay available and the archive payload is stored.
        let archives = list_season_archives(db).unwrap();
        assert_eq!(archives.len(), 1);
        assert_eq!(archives[0]["chapterCode"], json!("CH1"));

        // The rest of the timeline walks CH2 -> ... -> CH7+ open-ended.
        for expected in ["CH3", "CH4", "CH5", "CH6", "CH7+"] {
            let next = advance_season(&store, None).unwrap();
            assert_eq!(next.active_chapter_code, expected);
        }
        let ch7 = load_server_state(db).unwrap();
        assert!(ch7.open_ended);
        assert_eq!(ch7.active_build_version, "43.11");
        assert!(gate_client_build(db, Some("45.00")).is_ok());
        let again = advance_season(&store, None).unwrap();
        assert_eq!(again.active_chapter_code, "CH7+");
        assert_eq!(again.archive.sequence, 7);
        assert_eq!(
            store.get_account("season_player").unwrap().unwrap().vbucks,
            12_345
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
