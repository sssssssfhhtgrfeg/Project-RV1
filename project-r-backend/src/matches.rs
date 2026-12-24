//! Custom match hosting, host chat commands, and matchmaking tickets/sessions.
//!
//! Any `customKey` (for example `SCRIMS1` or `BOXFIGHT`) creates or joins a
//! dedicated match record bound to that key. The C++ game server polls the
//! match record and its host commands (`!start`, `!kick`, `!storm`,
//! `!gravity`, `!give`, `!bots`, `!end`).

use crate::registry::KvTable;
use crate::social::{broadcast_notification, build_xmpp_notification};
use crate::{api_error, effective_advertised_host, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use project_r_shared::universe::PlaylistRules;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HostCommandRecord {
    pub seq: u64,
    pub account_id: String,
    pub command: String,
    #[serde(default)]
    pub effect: Value,
    #[serde(default)]
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CustomMatch {
    pub key: String,
    pub match_id: String,
    pub session_id: String,
    #[serde(default)]
    pub host_account_id: String,
    #[serde(default)]
    pub playlist_id: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub max_players: u32,
    #[serde(default)]
    pub team_size: u8,
    #[serde(default)]
    pub max_teams: u16,
    #[serde(default)]
    pub bot_fill: u32,
    #[serde(default)]
    pub lobby_countdown_seconds: f64,
    #[serde(default)]
    pub active_event: String,
    #[serde(default = "default_storm_phase")]
    pub storm_phase: u8,
    #[serde(default = "default_gravity")]
    pub gravity_scale: f64,
    #[serde(default)]
    pub started: bool,
    #[serde(default)]
    pub ended: bool,
    #[serde(default)]
    pub players: Vec<String>,
    #[serde(default)]
    pub udp_port: u16,
    #[serde(default)]
    pub game_server_addr: String,
    #[serde(default)]
    pub commands: Vec<HostCommandRecord>,
    #[serde(default)]
    pub next_seq: u64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_storm_phase() -> u8 {
    1
}

fn default_gravity() -> f64 {
    1.0
}

fn default_region() -> String {
    "LOCAL".to_string()
}

impl CustomMatch {
    fn view(&self) -> Value {
        json!(self)
    }

    fn rules_view(&self) -> Value {
        json!({
            "playlistId": self.playlist_id,
            "family": self.family,
            "maxPlayers": self.max_players,
            "teamSize": self.team_size,
            "maxTeams": self.max_teams,
            "customKey": self.key,
            "botFill": self.bot_fill,
            "lobbyCountdownSeconds": self.lobby_countdown_seconds,
            "stormPhase": self.storm_phase,
            "gravityScale": self.gravity_scale,
            "started": self.started,
            "ended": self.ended,
        })
    }
}

/// Validate and normalize a custom matchmaking key.
pub fn normalize_key(raw: &str) -> Result<String, String> {
    let key = raw.trim().to_ascii_uppercase();
    if key.is_empty() {
        return Err("customKey is empty.".to_string());
    }
    if key.len() > 24 {
        return Err("customKey must be 24 characters or fewer.".to_string());
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("customKey can only contain letters, digits, '-' and '_'.".to_string());
    }
    Ok(key)
}

/// Parsed host command ready for the game server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostCommandEffect {
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storm_phase: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
}

/// Parse one host command:
/// `!start`, `!kick <player>`, `!storm <phase>`, `!gravity <scale>`,
/// `!give <WID>`, `!bots <count>`, `!event <name>`, `!end`.
pub fn parse_host_command(raw: &str) -> Result<HostCommandEffect, String> {
    let text = raw.trim();
    if !text.starts_with('!') {
        return Err("Host commands start with '!'.".to_string());
    }
    let mut parts = text.split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let arg = parts.next();
    if parts.next().is_some() {
        return Err(format!("Too many arguments for {verb}."));
    }
    match verb.as_str() {
        "!start" => Ok(HostCommandEffect {
            action: "start".to_string(),
            player: None,
            storm_phase: None,
            gravity_scale: None,
            weapon_id: None,
            bot_count: None,
            event: None,
        }),
        "!end" => Ok(HostCommandEffect {
            action: "end".to_string(),
            player: None,
            storm_phase: None,
            gravity_scale: None,
            weapon_id: None,
            bot_count: None,
            event: None,
        }),
        "!kick" => {
            let player = arg.ok_or_else(|| "Usage: !kick <player>".to_string())?;
            Ok(HostCommandEffect {
                action: "kick".to_string(),
                player: Some(player.to_string()),
                storm_phase: None,
                gravity_scale: None,
                weapon_id: None,
                bot_count: None,
                event: None,
            })
        }
        "!storm" => {
            let phase: u8 = arg
                .ok_or_else(|| "Usage: !storm <phase 1-12>".to_string())?
                .parse()
                .map_err(|_| "Storm phase must be a number from 1 to 12.".to_string())?;
            if !(1..=12).contains(&phase) {
                return Err("Storm phase must be between 1 and 12.".to_string());
            }
            Ok(HostCommandEffect {
                action: "storm".to_string(),
                player: None,
                storm_phase: Some(phase),
                gravity_scale: None,
                weapon_id: None,
                bot_count: None,
                event: None,
            })
        }
        "!gravity" => {
            let scale: f64 = arg
                .ok_or_else(|| "Usage: !gravity <scale 0.1-5.0>".to_string())?
                .parse()
                .map_err(|_| "Gravity scale must be a number from 0.1 to 5.0.".to_string())?;
            if !scale.is_finite() || !(0.1..=5.0).contains(&scale) {
                return Err("Gravity scale must be between 0.1 and 5.0.".to_string());
            }
            Ok(HostCommandEffect {
                action: "gravity".to_string(),
                player: None,
                storm_phase: None,
                gravity_scale: Some((scale * 100.0).round() / 100.0),
                weapon_id: None,
                bot_count: None,
                event: None,
            })
        }
        "!give" => {
            let wid = arg.ok_or_else(|| "Usage: !give <WID_...>".to_string())?;
            if !(wid.starts_with("WID_") || wid.starts_with("Athena")) || wid.len() > 160 {
                return Err("Weapon ID must start with WID_ (or Athena) and be 160 characters or fewer.".to_string());
            }
            Ok(HostCommandEffect {
                action: "give".to_string(),
                player: None,
                storm_phase: None,
                gravity_scale: None,
                weapon_id: Some(wid.to_string()),
                bot_count: None,
                event: None,
            })
        }
        "!bots" => {
            let count: u32 = arg
                .ok_or_else(|| "Usage: !bots <count 0-99>".to_string())?
                .parse()
                .map_err(|_| "Bot count must be a number from 0 to 99.".to_string())?;
            if count > 99 {
                return Err("Bot count must be between 0 and 99.".to_string());
            }
            Ok(HostCommandEffect {
                action: "bots".to_string(),
                player: None,
                storm_phase: None,
                gravity_scale: None,
                weapon_id: None,
                bot_count: Some(count),
                event: None,
            })
        }
        "!event" => {
            let def = crate::events::find_event(arg.ok_or_else(|| "Usage: !event <name> (for example !event rift_tour)".to_string())?)
                .ok_or_else(|| format!("Unknown live event '{}'.", arg.unwrap_or("")))?;
            Ok(HostCommandEffect {
                action: "event".to_string(),
                player: None,
                storm_phase: None,
                gravity_scale: None,
                weapon_id: None,
                bot_count: None,
                event: Some(def.id),
            })
        }
        _ => Err(format!(
            "Unknown host command {verb}. Use !start, !kick, !storm, !gravity, !give, !bots, !event <name>, or !end."
        )),
    }
}

fn new_match(
    key: &str,
    host: &str,
    playlist: &str,
    region: Option<String>,
    udp_port: u16,
) -> CustomMatch {
    let now = Utc::now().to_rfc3339();
    CustomMatch {
        key: key.to_string(),
        match_id: format!("pr-match-{}", uuid::Uuid::new_v4()),
        session_id: format!("pr-session-{key}"),
        host_account_id: host.to_string(),
        playlist_id: playlist.to_string(),
        family: String::new(),
        region: region
            .map(|r| r.to_ascii_uppercase())
            .filter(|r| !r.is_empty())
            .unwrap_or_else(default_region),
        max_players: 100,
        team_size: 1,
        max_teams: 100,
        bot_fill: 0,
        lobby_countdown_seconds: 35.0,
        active_event: String::new(),
        storm_phase: 1,
        gravity_scale: 1.0,
        started: false,
        ended: false,
        players: Vec::new(),
        udp_port,
        game_server_addr: String::new(),
        commands: Vec::new(),
        next_seq: 1,
        created_at: now.clone(),
        updated_at: now,
    }
}

/// Update the active live event on a stored custom match (used by `events.rs`).
pub fn set_active_event(state: &AppState, key: &str, event_id: &str) -> Result<(), String> {
    let normalized = normalize_key(key)?;
    let Some(mut m) = load_match(state, &normalized) else {
        return Err(format!("Custom match {normalized} does not exist."));
    };
    m.active_event = event_id.to_string();
    m.updated_at = Utc::now().to_rfc3339();
    save_match(state, &m)
}

fn load_match(state: &AppState, key: &str) -> Option<CustomMatch> {
    state
        .registry
        .kv_get(KvTable::Matches, key)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<CustomMatch>(&raw).ok())
}

fn save_match(state: &AppState, m: &CustomMatch) -> Result<(), String> {
    let raw = serde_json::to_string(m).map_err(|e| format!("Failed to serialize match: {e}"))?;
    state.registry.kv_put(KvTable::Matches, &m.key, &raw)
}

fn all_matches(state: &AppState) -> Vec<CustomMatch> {
    state
        .registry
        .kv_list(KvTable::Matches)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<CustomMatch>(&raw).ok())
        .collect()
}

/// Find by match key, session ID, or match ID.
fn find_match(state: &AppState, id: &str) -> Option<CustomMatch> {
    let normalized = id.trim().to_ascii_uppercase();
    if let Some(found) = load_match(state, &normalized) {
        return Some(found);
    }
    all_matches(state)
        .into_iter()
        .find(|m| m.session_id.eq_ignore_ascii_case(id) || m.match_id.eq_ignore_ascii_case(id))
}

fn apply_rules(m: &mut CustomMatch, rules: &PlaylistRules, family: &str) {
    m.family = family.to_string();
    m.team_size = rules.team_size.max(1);
    m.max_teams = rules.max_teams.max(1);
    m.max_players = rules.max_players.max(1);
    m.bot_fill = u32::from(rules.bot_fill_cap).min(m.max_players);
    m.lobby_countdown_seconds = rules.lobby_countdown_secs.max(0.0);
}

/// Create a match for `host` or join the existing match for the same key.
pub fn create_or_join(
    state: &AppState,
    raw_key: &str,
    host: &str,
    playlist: Option<&str>,
    region: Option<String>,
) -> Result<CustomMatch, String> {
    let key = normalize_key(raw_key)?;
    if let Some(mut m) = load_match(state, &key) {
        if m.ended {
            m.ended = false;
            m.started = false;
            m.players.clear();
            m.storm_phase = 1;
            m.gravity_scale = 1.0;
            m.updated_at = Utc::now().to_rfc3339();
        }
        if !m.players.iter().any(|p| p.eq_ignore_ascii_case(host))
            && m.players.len() < m.max_players as usize
        {
            m.players.push(host.to_string());
        }
        save_match(state, &m)?;
        return Ok(m);
    }
    let playlist_id = playlist
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Playlist_DefaultSolo")
        .to_string();
    let existing_count = all_matches(state).len() as u16;
    let port = state
        .config
        .network
        .gameserver_udp_port
        .wrapping_add(existing_count % 100);
    let mut m = new_match(&key, host, &playlist_id, region, port);
    if let Some(def) = state.registry.resolve_rules(&playlist_id) {
        apply_rules(&mut m, &def.rules, &def.family);
    }
    m.players.push(host.to_string());
    save_match(state, &m)?;
    Ok(m)
}

/// Apply one host command to a match. Only the host account may run commands.
pub fn apply_host_command(
    state: &AppState,
    key: &str,
    account_id: &str,
    command: &str,
) -> Result<(CustomMatch, HostCommandRecord), (StatusCode, String)> {
    let Some(mut m) = load_match(state, key) else {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Custom match {key} does not exist."),
        ));
    };
    if !m.host_account_id.eq_ignore_ascii_case(account_id) {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "Only the match host ({}) can run host commands.",
                m.host_account_id
            ),
        ));
    }
    let effect = parse_host_command(command).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    match effect.action.as_str() {
        "start" => {
            m.started = true;
            m.ended = false;
            let _ = crate::gs_manager::spawn_active_for_match(
                state,
                &m.key,
                &m.match_id,
                &m.playlist_id,
                m.udp_port,
            );
        }
        "end" => {
            m.ended = true;
            m.started = false;
            m.active_event.clear();
            // Match finished: terminate the headless server for this customKey.
            state.orchestrator.release(key);
            let _ = crate::events::clear_event(state, key);
        }
        "kick" => {
            if let Some(player) = &effect.player {
                m.players.retain(|p| !p.eq_ignore_ascii_case(player));
            }
        }
        "storm" => {
            if let Some(phase) = effect.storm_phase {
                m.storm_phase = phase;
            }
        }
        "gravity" => {
            if let Some(scale) = effect.gravity_scale {
                m.gravity_scale = scale;
            }
        }
        "give" => {}
        "bots" => {
            if let Some(count) = effect.bot_count {
                m.bot_fill = count;
            }
        }
        "event" => {
            if let Some(event_id) = &effect.event {
                m.active_event = event_id.clone();
                let _ = crate::events::trigger_event(state, Some(key), event_id, account_id);
            }
        }
        _ => {}
    }
    let record = HostCommandRecord {
        seq: m.next_seq,
        account_id: account_id.to_string(),
        command: command.trim().to_string(),
        effect: serde_json::to_value(&effect).unwrap_or(Value::Null),
        at: Utc::now().to_rfc3339(),
    };
    m.next_seq += 1;
    m.commands.push(record.clone());
    if m.commands.len() > 200 {
        let drop = m.commands.len() - 200;
        m.commands.drain(0..drop);
    }
    m.updated_at = Utc::now().to_rfc3339();
    save_match(state, &m).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok((m, record))
}

fn parse_body(body: &Bytes) -> Value {
    if body.is_empty() {
        return json!({});
    }
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

/// Extract an explicitly advertised client build from headers and/or query
/// parameters. Returns `None` when the caller did not advertise a build.
fn explicit_requested_build(
    headers: &HeaderMap,
    params: Option<&HashMap<String, String>>,
) -> Option<String> {
    if let Some(params) = params {
        if let Some(build) = params
            .get("build")
            .or_else(|| params.get("buildVersion"))
            .or_else(|| params.get("build_version"))
            .or_else(|| params.get("version"))
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            return Some(build.to_string());
        }
    }
    if let Some(build) = headers
        .get("x-projectr-build")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(build.to_string());
    }
    headers
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .and_then(project_r_shared::era::parse_build_version)
        .map(|parsed| parsed.version_string())
}

/// Gate login/matchmaking traffic against the single live chapter finale.
fn gate_matchmaking_build(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    params: Option<&HashMap<String, String>>,
) -> Result<(), Response> {
    let requested = explicit_requested_build(headers, params);
    match crate::season_timeline::gate_client_build(state.store.db(), requested.as_deref()) {
        Ok(_) => Ok(()),
        Err(gate) => Err((gate.status, Json(gate.json())).into_response()),
    }
}

/// `POST /api/projectr/matches` — create or join a custom match by key.
pub async fn create_match(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    if let Err(resp) = gate_matchmaking_build(&state, &headers, None) {
        return resp;
    }
    let body_build = payload
        .get("buildVersion")
        .or_else(|| payload.get("build_version"))
        .or_else(|| payload.get("build"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    if let Some(build) = body_build {
        if let Err(gate) = crate::season_timeline::gate_client_build(state.store.db(), Some(&build))
        {
            return (gate.status, Json(gate.json())).into_response();
        }
    }
    let raw_key = payload
        .get("customKey")
        .or_else(|| payload.get("key"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if raw_key.trim().is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Provide a customKey (for example SCRIMS1).",
        )
        .into_response();
    }
    let host = payload
        .get("hostAccountId")
        .or_else(|| payload.get("accountId"))
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser");
    let playlist = payload
        .get("playlistId")
        .or_else(|| payload.get("playlist"))
        .and_then(|v| v.as_str());
    let region = payload
        .get("region")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    match create_or_join(&state, raw_key, host, playlist, region) {
        Ok(m) => {
            let host_addr = effective_advertised_host(&state);
            // Start (or reuse) the headless server process for this customKey.
            let managed = if m.ended {
                None
            } else {
                match crate::gs_manager::spawn_active_for_match(
                    &state,
                    &m.key,
                    &m.match_id,
                    &m.playlist_id,
                    m.udp_port,
                ) {
                    Ok(view) => Some(view),
                    Err(err) => {
                        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response()
                    }
                }
            };
            broadcast_notification(
                &state,
                build_xmpp_notification("CUSTOM_MATCH_READY", host, m.view()),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "match": m.view(),
                    "rules": m.rules_view(),
                    "serverAddress": host_addr,
                    "serverPort": m.udp_port,
                    "server": managed,
                    "hostCommands": ["!start", "!kick <player>", "!storm <phase>", "!gravity <scale>", "!give <WID>", "!bots <count>", "!event <name>", "!end"],
                })),
            )
                .into_response()
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e).into_response(),
    }
}

/// `GET /api/projectr/matches`
pub async fn list_matches(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let matches = all_matches(&state);
    Json(json!({
        "count": matches.len(),
        "matches": matches.iter().map(|m| m.view()).collect::<Vec<_>>(),
    }))
}

/// `GET /api/projectr/matches/:key`
pub async fn get_match(
    Path(key): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match find_match(&state, &key) {
        Some(m) => (
            StatusCode::OK,
            Json(json!({ "match": m.view(), "rules": m.rules_view() })),
        ),
        None => api_error(
            StatusCode::NOT_FOUND,
            format!("Custom match {key} was not found."),
        ),
    }
}

/// `POST /api/projectr/matches/:key/host-command`
pub async fn post_host_command(
    Path(key): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let account = payload
        .get("accountId")
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser");
    let command = payload
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let key = match normalize_key(&key) {
        Ok(k) => k,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    match apply_host_command(&state, &key, account, command) {
        Ok((m, record)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "record": record,
                "match": m.view(),
                "rules": m.rules_view(),
            })),
        ),
        Err((status, msg)) => api_error(status, msg),
    }
}

/// `GET /api/projectr/matches/:key/commands?since=<seq>` — used by the C++ server.
pub async fn get_host_commands(
    Path(key): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let since: u64 = params
        .get("since")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let Some(m) = find_match(&state, &key) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Custom match {key} was not found."),
        );
    };
    let commands: Vec<HostCommandRecord> = m
        .commands
        .iter()
        .filter(|c| c.seq > since)
        .cloned()
        .collect();
    let addr = effective_advertised_host(&state);
    (
        StatusCode::OK,
        Json(json!({
            "key": m.key,
            "matchId": m.match_id,
            "sessionId": m.session_id,
            "nextSeq": m.next_seq,
            "commands": commands,
            "state": m.rules_view(),
            "playlistId": m.playlist_id,
            "serverAddress": addr,
            "serverPort": m.udp_port,
            "players": m.players,
        })),
    )
}

/// `POST /api/projectr/matches/:key/join`
pub async fn join_match(
    Path(key): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let account = payload
        .get("accountId")
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser");
    let key = match normalize_key(&key) {
        Ok(k) => k,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    let Some(mut m) = load_match(&state, &key) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Custom match {key} was not found."),
        );
    };
    if m.ended {
        return api_error(StatusCode::CONFLICT, "This match has ended.");
    }
    if !m.players.iter().any(|p| p.eq_ignore_ascii_case(account)) {
        if m.players.len() >= m.max_players as usize {
            return api_error(StatusCode::CONFLICT, "This match is full.");
        }
        m.players.push(account.to_string());
        m.updated_at = Utc::now().to_rfc3339();
    }
    match save_match(&state, &m) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "match": m.view(), "rules": m.rules_view() })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// `POST /api/projectr/matches/:key/leave`
pub async fn leave_match(
    Path(key): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let account = payload
        .get("accountId")
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser");
    let key = match normalize_key(&key) {
        Ok(k) => k,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    let Some(mut m) = load_match(&state, &key) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Custom match {key} was not found."),
        );
    };
    m.players.retain(|p| !p.eq_ignore_ascii_case(account));
    if m.host_account_id.eq_ignore_ascii_case(account) && m.players.is_empty() {
        let _ = state.registry.kv_delete(KvTable::Matches, &key);
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "disbanded": true })),
        );
    }
    m.updated_at = Utc::now().to_rfc3339();
    match save_match(&state, &m) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "match": m.view() })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ---------------------------------------------------------------------------
/// Broadcast an XMPP `Play` stanza so the offline client joins 127.0.0.1:7777
/// immediately with zero queue delay.
pub fn broadcast_play(
    state: &AppState,
    account_id: &str,
    session_id: &str,
    playlist_id: &str,
    server_address: &str,
    server_port: u16,
) {
    let payload = json!({
        "accountId": account_id,
        "sessionId": session_id,
        "playlistId": playlist_id,
        "serverAddress": server_address,
        "serverPort": server_port,
        "queueTime": 0,
        "matchmaking": "offline",
    });
    let stanza = build_xmpp_notification("Play", account_id, payload);
    let _ = state.xmpp_tx.send(stanza);
}

fn offline_session_id(account_id: &str) -> String {
    let clean: String = account_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() {
        "projectr_local_7777".to_string()
    } else {
        format!("projectr_{clean}_7777")
    }
}

/// `GET /fortnite/api/matchmaking/session/findPlayer/:account_id`
/// Immediately returns a local session on 127.0.0.1:7777 and emits XMPP Play.
pub async fn matchmaking_find_player(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = gate_matchmaking_build(&state, &headers, None) {
        return resp;
    }
    let host = effective_advertised_host(&state);
    let port = state.config.network.gameserver_udp_port;
    let playlist_id = state
        .remote_launcher
        .read()
        .ok()
        .map(|l| l.playlist_id.clone())
        .unwrap_or_else(|| "Playlist_DefaultSolo".to_string());
    let session_id = offline_session_id(&account_id);
    broadcast_play(&state, &account_id, &session_id, &playlist_id, &host, port);
    Json(json!({
        "id": session_id,
        "sessionId": session_id,
        "accountId": account_id,
        "ownerId": account_id,
        "serverAddress": host,
        "serverPort": port,
        "playlistId": playlist_id,
        "region": "LOCAL",
        "queueTime": 0,
        "estimatedWaitSec": 0,
        "joinable": true,
        "started": false,
        "attributes": {
            "REGION_s": "LOCAL",
            "SUBDOMAIN_s": "projectr-offline",
            "PLAYLIST_s": playlist_id,
            "SERVERADDR_s": host,
            "SERVERPORT_s": port.to_string()
        }
    }))
    .into_response()
}

// Matchmaking ticket and session (replaces the old static stubs)
// ---------------------------------------------------------------------------

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// `GET /fortnite/api/game/v2/matchmakingservice/ticket/player/:account_id`
///
/// Supports `playlistId`, `region`, `customKey`, `bucketId`, and
/// `partyPlayerIds` query parameters. A `customKey` joins or creates a
/// dedicated match record for the key.
pub async fn matchmaking_ticket(
    Path(account_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = gate_matchmaking_build(&state, &headers, Some(&params)) {
        return resp;
    }
    let host = effective_advertised_host(&state);
    let region = params.get("region").cloned().unwrap_or_else(default_region);
    let bucket = params
        .get("bucketId")
        .cloned()
        .unwrap_or_else(|| "ProjectR:Default".to_string());
    let party_players: Vec<String> = params
        .get("partyPlayerIds")
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let playlist_id = params
        .get("playlistId")
        .cloned()
        .or_else(|| {
            state
                .remote_launcher
                .read()
                .ok()
                .map(|l| l.playlist_id.clone())
        })
        .unwrap_or_else(|| "Playlist_DefaultSolo".to_string());

    let mut match_info: Option<CustomMatch> = None;
    if let Some(raw_key) = params.get("customKey").filter(|k| !k.trim().is_empty()) {
        match create_or_join(
            &state,
            raw_key,
            &account_id,
            Some(&playlist_id),
            Some(region.clone()),
        ) {
            Ok(m) => {
                for player in &party_players {
                    if !m.players.iter().any(|p| p.eq_ignore_ascii_case(player))
                        && m.players.len() < m.max_players as usize
                    {
                        let _ = create_or_join(
                            &state,
                            &m.key,
                            player,
                            Some(&m.playlist_id),
                            Some(region.clone()),
                        );
                    }
                }
                if !m.ended {
                    if let Err(err) = crate::gs_manager::spawn_active_for_match(
                        &state,
                        &m.key,
                        &m.match_id,
                        &m.playlist_id,
                        m.udp_port,
                    ) {
                        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
                    }
                }
                match_info = Some(m);
            }
            Err(e) => return api_error(StatusCode::BAD_REQUEST, e).into_response(),
        }
    }

    let effective_playlist = match_info
        .as_ref()
        .map(|m| m.playlist_id.clone())
        .unwrap_or(playlist_id);
    let rules = state
        .registry
        .resolve_rules(&effective_playlist)
        .map(|d| d.rules)
        .unwrap_or_else(|| PlaylistRules::for_family("battle_royale"));
    let payload_json = json!({
        "bucketId": bucket,
        "playerId": account_id,
        "partyPlayerIds": party_players,
        "playlistId": effective_playlist,
        "region": region,
        "customKey": params.get("customKey"),
        "matchId": match_info.as_ref().map(|m| m.match_id.clone()),
        "sessionId": match_info.as_ref().map(|m| m.session_id.clone()),
        "serverAddress": host,
        "serverPort": match_info.as_ref().map(|m| m.udp_port).unwrap_or(state.config.network.gameserver_udp_port),
        "maxPlayers": rules.max_players,
        "lobbyCountdownSeconds": rules.lobby_countdown_secs,
        "botFill": rules.bot_fill_cap,
        "rules": rules,
        "version": 2,
        "accountId": account_id,
    });
    let session_port = match_info
        .as_ref()
        .map(|m| m.udp_port)
        .unwrap_or(state.config.network.gameserver_udp_port);
    let session_id = match_info
        .as_ref()
        .map(|m| m.session_id.clone())
        .unwrap_or_else(|| offline_session_id(&account_id));
    broadcast_play(
        &state,
        &account_id,
        &session_id,
        &effective_playlist,
        &host,
        session_port,
    );
    let encoded = base64_encode(payload_json.to_string().as_bytes());
    (
        StatusCode::OK,
        Json(json!({
            "ticketId": format!("pr-ticket-{}", uuid::Uuid::new_v4()),
            "serviceUrl": format!("ws://{}:{}", host, state.config.network.xmpp_ws_port),
            "ticketType": "mms-player",
            "payload": encoded,
            "signature": "projectr_offline_ticket",
            "playlistId": effective_playlist,
            "customKey": match_info.as_ref().map(|m| m.key.clone()),
            "matchId": match_info.as_ref().map(|m| m.match_id.clone()),
            "sessionId": session_id,
            "serverAddress": host,
            "serverPort": session_port,
            "queueTime": 0,
            "estimatedWaitSec": 0,
            "rules": rules,
            "expiresInSeconds": 300,
        })),
    )
        .into_response()
}

/// `GET /fortnite/api/matchmaking/session/:session_id`
pub async fn matchmaking_session_info(
    Path(session_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = gate_matchmaking_build(&state, &headers, None) {
        return resp;
    }
    let host = effective_advertised_host(&state);
    let matched = find_match(&state, &session_id);
    let default_playlist = state
        .remote_launcher
        .read()
        .ok()
        .map(|l| l.playlist_id.clone())
        .unwrap_or_else(|| "Playlist_DefaultSolo".to_string());
    let (playlist_id, custom_key, max_players, port, owner, players, rules_view) = match &matched {
        Some(m) => (
            m.playlist_id.clone(),
            Some(m.key.clone()),
            m.max_players,
            m.udp_port,
            m.host_account_id.clone(),
            m.players.clone(),
            m.rules_view(),
        ),
        None => {
            let def = state.registry.resolve_rules(&default_playlist);
            let rules = def
                .as_ref()
                .map(|d| d.rules.clone())
                .unwrap_or_else(|| PlaylistRules::for_family("battle_royale"));
            let max = rules.max_players.max(1);
            (
                default_playlist,
                None,
                max,
                state.config.network.gameserver_udp_port,
                "ProjectR_OfflineUser".to_string(),
                vec!["ProjectR_OfflineUser".to_string()],
                Value::Null,
            )
        }
    };
    let open = max_players.saturating_sub(players.len() as u32);
    let resolved_session_rules = state.registry.resolve_rules(&playlist_id);
    let family = resolved_session_rules
        .as_ref()
        .map(|d| d.family.clone())
        .unwrap_or_else(|| "battle_royale".to_string());
    let lobby_countdown_seconds = resolved_session_rules
        .as_ref()
        .map(|d| d.rules.lobby_countdown_secs.max(0.0))
        .unwrap_or(35.0);
    let game_mode = if family == "stw" {
        "FORTSTW"
    } else {
        "FORTATHENA"
    };
    let session_id_out = matched
        .as_ref()
        .map(|m| m.session_id.clone())
        .unwrap_or_else(|| session_id.clone());
    let play_account = owner.clone();
    broadcast_play(
        &state,
        &play_account,
        &session_id_out,
        &playlist_id,
        &host,
        port,
    );
    Json(json!({
        "id": session_id_out,
        "sessionId": matched.as_ref().map(|m| m.session_id.clone()).unwrap_or(session_id),
        "matchId": matched.as_ref().map(|m| m.match_id.clone()),
        "customKey": custom_key,
        "ownerId": owner,
        "ownerName": "[ProjectR]LocalServer",
        "serverName": format!("[ProjectR]{}", custom_key.clone().unwrap_or_else(|| "LocalServer".to_string())),
        "serverAddress": host,
        "serverPort": port,
        "maxPublicPlayers": max_players,
        "maxPlayers": max_players,
        "openPublicPlayers": open,
        "maxPrivatePlayers": 0,
        "openPrivatePlayers": 0,
        "shouldAdvertise": matched.is_some(),
        "allowJoinInProgress": true,
        "allowInvites": true,
        "usesPresence": false,
        "allowJoinViaPresence": true,
        "allowJoinViaPresenceFriendsOnly": false,
        "buildUniqueId": "projectr_v1_to_v44",
        "playlistId": playlist_id,
        "family": family,
        "lobbyCountdownSeconds": lobby_countdown_seconds,
        "rules": if rules_view.is_null() {
            state.registry.resolve_rules(&playlist_id).map(|d| d.rules)
        } else {
            None
        },
        "attributes": {
            "REGION_s": "LOCAL",
            "GAMEMODE_s": game_mode,
            "ALLOWBROADCASTING_b": false,
            "SUBREGION_s": "LOOPBACK",
            "DCID_s": "PROJECTR-LOCAL",
            "PLAYLIST_s": playlist_id,
            "CUSTOMKEY_s": custom_key.clone().unwrap_or_default(),
        },
        "serverKey": custom_key.clone().map(|k| format!("projectr_key_{k}")).unwrap_or_else(|| "projectr_local_key".to_string()),
        "publicPlayers": players,
        "privatePlayers": [],
        "totalPlayers": players.len(),
        "started": matched.as_ref().map(|m| m.started).unwrap_or(false),
    }))
    .into_response()
}

/// `POST /fortnite/api/matchmaking/session/:session_id/join`
pub async fn matchmaking_session_join(
    Path(session_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = gate_matchmaking_build(&state, &headers, None) {
        return resp;
    }
    let payload = parse_body(&body);
    if let Some(build) = payload
        .get("buildVersion")
        .or_else(|| payload.get("build_version"))
        .or_else(|| payload.get("build"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if let Err(gate) = crate::season_timeline::gate_client_build(state.store.db(), Some(build))
        {
            return (gate.status, Json(gate.json())).into_response();
        }
    }
    let account = payload
        .get("accountId")
        .and_then(|v| v.as_str())
        .unwrap_or("ProjectR_OfflineUser");
    if let Some(mut m) = find_match(&state, &session_id) {
        if !m.players.iter().any(|p| p.eq_ignore_ascii_case(account))
            && m.players.len() < m.max_players as usize
        {
            m.players.push(account.to_string());
            m.updated_at = Utc::now().to_rfc3339();
            let _ = save_match(&state, &m);
        }
        return Json(json!({
            "joined": true,
            "sessionId": m.session_id,
            "matchId": m.match_id,
            "customKey": m.key,
            "playlistId": m.playlist_id,
            "players": m.players,
        }))
        .into_response();
    }
    Json(json!({ "joined": true, "sessionId": session_id })).into_response()
}

// ---------------------------------------------------------------------------
// Rust commit_match: single human-only competitive commit endpoint
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitMatchRequest {
    #[serde(default, alias = "account_id")]
    pub account_id: String,
    #[serde(default, alias = "display_name")]
    pub display_name: Option<String>,
    #[serde(default, alias = "match_id")]
    pub match_id: Option<String>,
    #[serde(default, alias = "event_id")]
    pub event_id: Option<String>,
    #[serde(default)]
    pub placement: Option<u32>,
    #[serde(default)]
    pub eliminations: u32,
    #[serde(default, alias = "victoryRoyale")]
    pub victory_royale: bool,
    /// Strict bot exclusion flag (`bIsBot` / `isBot` / `is_bot`).
    #[serde(
        default,
        alias = "is_bot",
        alias = "isBot",
        alias = "bIsBot",
        alias = "b_is_bot"
    )]
    pub is_bot: bool,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default, alias = "playlist_id")]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default, alias = "game_index")]
    pub game_index: Option<u32>,
    #[serde(default)]
    pub chapter: Option<u32>,
    /// Optional explicit target: `arena`, `ranked`, `cup`, `fncs`.
    #[serde(default)]
    pub target: Option<String>,
}

fn bot_forbidden_response() -> (StatusCode, Value) {
    (
        StatusCode::FORBIDDEN,
        json!({
            "error": "Bots are blocked from leaderboards and rewards (human-only).",
            "code": "BOT_NOT_ELIGIBLE",
            "humanOnly": true,
            "accepted": false,
            "rewards": null,
        }),
    )
}

fn validate_commit_account(account_id: &str) -> Result<String, String> {
    let trimmed = account_id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("Invalid accountId.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@' | '+'))
    {
        return Err("Invalid accountId characters.".to_string());
    }
    Ok(trimmed.to_string())
}

fn infer_commit_target(req: &CommitMatchRequest) -> &'static str {
    if let Some(target) = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        let lower = target.to_ascii_lowercase();
        if lower.contains("fncs") {
            return "fncs";
        }
        if lower.contains("cup") || lower.contains("tournament") {
            return "cup";
        }
        if lower.contains("ranked") || lower.contains("habanero") {
            return "ranked";
        }
        if lower.contains("arena") {
            return "arena";
        }
    }
    let event = req.event_id.as_deref().unwrap_or("").to_ascii_lowercase();
    if event.starts_with("fncs") {
        return "fncs";
    }
    if event.starts_with("cup") || event.contains("monthly_cup") || event.contains("tournament") {
        return "cup";
    }
    let playlist = req
        .playlist_id
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if playlist.contains("ranked") || playlist.contains("habanero") {
        return "ranked";
    }
    if playlist.contains("showdown") || playlist.contains("arena") {
        return "arena";
    }
    "arena"
}

/// Commit one completed match result to the human-only competitive pipeline.
/// Bots are ALWAYS rejected with `403 Forbidden` before any write or reward.
pub fn commit_match(
    state: &AppState,
    req: &CommitMatchRequest,
) -> Result<Value, (StatusCode, Value)> {
    if req.is_bot {
        return Err(bot_forbidden_response());
    }
    let account_id = validate_commit_account(&req.account_id).map_err(|err| {
        (
            StatusCode::BAD_REQUEST,
            json!({ "error": err, "code": "INVALID_ACCOUNT" }),
        )
    })?;
    let now = Utc::now();
    let placement = req
        .placement
        .unwrap_or(if req.victory_royale { 1 } else { 100 });
    if !(1..=100).contains(&placement) {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "error": "Placement must be between 1 and 100." }),
        ));
    }
    let target = infer_commit_target(req);
    match target {
        "fncs" => {
            let event_id = req
                .event_id
                .clone()
                .filter(|e| !e.trim().is_empty())
                .ok_or_else(|| {
                    (
                        StatusCode::BAD_REQUEST,
                        json!({ "error": "eventId is required for FNCS commits." }),
                    )
                })?;
            let submission = crate::fncs::ScoreSubmission {
                event_id: event_id.clone(),
                stage: req.stage.clone().unwrap_or_default(),
                game_index: req.game_index,
                account_id: account_id.clone(),
                display_name: req.display_name.clone(),
                placement,
                eliminations: req.eliminations,
                is_bot: false,
                chapter: req.chapter,
            };
            match crate::fncs::submit_score(state.store.db(), &event_id, &submission, now) {
                Ok(score) => Ok(json!({
                    "ok": true,
                    "accepted": true,
                    "humanOnly": true,
                    "target": "fncs",
                    "accountId": account_id,
                    "eventId": event_id,
                    "score": score,
                })),
                Err(err) => Err((StatusCode::BAD_REQUEST, json!({ "error": err }))),
            }
        }
        "cup" => {
            let db = state.store.db();
            let cup_id = if let Some(event) = req.event_id.as_deref() {
                let trimmed = event.trim();
                if trimmed.to_ascii_lowercase().starts_with("cup_") {
                    trimmed.to_string()
                } else {
                    crate::tournaments::ensure_current_cup(db, now)
                        .map(|c| c.cup_id)
                        .unwrap_or_else(|_| trimmed.to_string())
                }
            } else {
                match crate::tournaments::ensure_current_cup(db, now) {
                    Ok(cup) => cup.cup_id,
                    Err(err) => {
                        return Err((StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": err })))
                    }
                }
            };
            let submission = crate::tournaments::CupMatchSubmission {
                account_id: account_id.clone(),
                display_name: req.display_name.clone(),
                placement,
                eliminations: req.eliminations,
                is_bot: false,
            };
            match crate::tournaments::submit_cup_match(db, &cup_id, &submission, now) {
                Ok(outcome) if outcome.blocked => Err(bot_forbidden_response()),
                Ok(outcome) => Ok(json!({
                    "ok": true,
                    "accepted": true,
                    "humanOnly": true,
                    "target": "cup",
                    "accountId": account_id,
                    "cupId": cup_id,
                    "match": outcome,
                })),
                Err(err) => Err((StatusCode::BAD_REQUEST, json!({ "error": err }))),
            }
        }
        _ => {
            let mode = if target == "ranked" {
                Some("Ranked".to_string())
            } else {
                Some(req.mode.clone().unwrap_or_else(|| "Arena".to_string()))
            };
            let mut submission = crate::arena::ArenaMatchSubmission {
                account_id: account_id.clone(),
                display_name: req.display_name.clone(),
                chapter: req.chapter,
                mode: mode.clone(),
                placement,
                eliminations: req.eliminations,
                is_bot: false,
            };
            if submission.chapter.is_none() {
                submission.chapter = crate::season_timeline::load_server_state(state.store.db())
                    .ok()
                    .map(|s| s.active_chapter.max(1));
            }
            match crate::arena::record_arena_match(state.store.db(), &submission, now) {
                Ok(outcome) => {
                    let rewards = crate::arena_rewards::apply_arena_match_rewards(
                        &state.store,
                        &account_id,
                        &outcome,
                        &mode,
                        now,
                    )
                    .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": err })))?;
                    Ok(json!({
                        "ok": true,
                        "accepted": true,
                        "humanOnly": true,
                        "target": target,
                        "accountId": account_id,
                        "chapter": submission.chapter,
                        "mode": outcome.mode,
                        "match": outcome,
                        "rewards": rewards,
                    }))
                }
                Err(err) => Err((StatusCode::BAD_REQUEST, json!({ "error": err }))),
            }
        }
    }
}

/// `POST /api/projectr/matches/commit` (aliases `/match/commit`, `/commit_match`).
pub async fn http_commit_match(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let payload = parse_body(&body);
    let mut req: CommitMatchRequest = match serde_json::from_value(payload) {
        Ok(req) => req,
        Err(err) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid commit_match payload: {err}"),
            )
            .into_response()
        }
    };
    if req.account_id.trim().is_empty() {
        if let Some(token) = crate::bearer_token(&headers) {
            if let Some(owner) = crate::token_owner(&state, token) {
                req.account_id = owner;
            }
        }
    }
    match commit_match(&state, &req) {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err((status, body)) => (status, Json(body)).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_keys() {
        assert_eq!(normalize_key(" scrims1 ").unwrap(), "SCRIMS1");
        assert!(normalize_key("").is_err());
        assert!(normalize_key("bad key!").is_err());
        assert!(normalize_key(&"A".repeat(25)).is_err());
    }

    #[test]
    fn parses_all_host_commands_and_rejects_bad_values() {
        assert_eq!(parse_host_command("!start").unwrap().action, "start");
        assert_eq!(parse_host_command("!end").unwrap().action, "end");
        assert_eq!(
            parse_host_command("!kick Bob").unwrap().player.as_deref(),
            Some("Bob")
        );
        assert_eq!(parse_host_command("!storm 4").unwrap().storm_phase, Some(4));
        assert_eq!(
            parse_host_command("!gravity 0.5").unwrap().gravity_scale,
            Some(0.5)
        );
        assert_eq!(parse_host_command("!bots 12").unwrap().bot_count, Some(12));
        assert_eq!(
            parse_host_command("!give WID_Assault_Auto_Athena_SR")
                .unwrap()
                .weapon_id
                .as_deref(),
            Some("WID_Assault_Auto_Athena_SR")
        );
        assert!(parse_host_command("!storm 99").is_err());
        assert!(parse_host_command("!gravity 9").is_err());
        assert!(parse_host_command("!give Sword").is_err());
        assert!(parse_host_command("!bots 100").is_err());
        assert!(parse_host_command("!dance").is_err());
        assert!(parse_host_command("kick Bob").is_err());
    }

    #[test]
    fn base64_ticket_payload_segments_are_padded() {
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}

#[cfg(test)]
mod commit_match_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};

    fn test_state(root: &std::path::Path) -> Arc<AppState> {
        let db_dir = root.join("db");
        let db_file = db_dir.join("projectr.db");
        let mut config = project_r_shared::ProjectRConfig::default();
        config.storage.database_dir = db_dir.to_string_lossy().to_string();
        config.storage.database_file = db_file.to_string_lossy().to_string();
        let store = crate::db::VaultStore::open(&config).expect("open test vault");
        let registry = crate::registry::RegistryStore::open(&config.storage.database_dir)
            .expect("open test registry");
        let social = crate::social::SocialService::new();
        let shield = crate::shield::ShieldRuntime::new(registry.clone());
        let orchestrator = crate::orchestrator::Orchestrator::new(&config);
        let (xmpp_tx, _) = tokio::sync::broadcast::channel::<String>(16);
        let target_device = config.platform.target_device;
        Arc::new(AppState {
            config,
            store,
            xmpp_tx,
            xmpp_hub: crate::xmpp::presence::XmppHub::new(),
            xmpp_access_tokens: Arc::new(RwLock::new(HashMap::new())),
            token_owners: Arc::new(RwLock::new(HashMap::new())),
            active_build_version: Arc::new(RwLock::new("44.10".to_string())),
            remote_launcher: Arc::new(RwLock::new(crate::LauncherRemoteState {
                pending_action: None,
                build_version: "44.10".to_string(),
                playlist_id: "Playlist_DefaultSolo".to_string(),
                bot_count: 99,
                inject_gameserver: true,
                session_active: false,
                last_requested_by: None,
                updated_at: Utc::now(),
            })),
            target_device: Arc::new(RwLock::new(target_device)),
            lan_host_ip: Arc::new(RwLock::new("127.0.0.1".to_string())),
            registry,
            social,
            shield,
            orchestrator,
            bridge_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            companion: crate::companion::CompanionRuntime::new(),
            auto_update: Arc::new(RwLock::new(Arc::new(
                project_r_shared::auto_update::AutoUpdateManifest::default(),
            ))),
            catalog_cache: Arc::new(RwLock::new(None)),
            console_bridge: Arc::new(crate::console_bridge::ConsoleBridge::new()),
            storefront_lock: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    #[test]
    fn commit_match_blocks_bots_with_403_before_any_side_effects() {
        let dir = std::env::temp_dir().join(format!(
            "projectr_commit_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let bot = CommitMatchRequest {
            account_id: "Bot_Commit_Test".to_string(),
            is_bot: true,
            placement: Some(1),
            victory_royale: true,
            eliminations: 12,
            target: Some("arena".to_string()),
            ..Default::default()
        };
        let err = commit_match(&state, &bot).expect_err("bot commit must fail");
        assert_eq!(err.0, StatusCode::FORBIDDEN);
        assert_eq!(err.1["code"], "BOT_NOT_ELIGIBLE");
        assert_eq!(err.1["humanOnly"], true);
        assert_eq!(err.1["accepted"], false);
        assert!(state
            .store
            .get_account("Bot_Commit_Test")
            .unwrap()
            .is_none());

        let human = CommitMatchRequest {
            account_id: "Human_Commit_Test".to_string(),
            display_name: Some("Human".to_string()),
            placement: Some(1),
            victory_royale: true,
            eliminations: 7,
            chapter: Some(1),
            target: Some("arena".to_string()),
            ..Default::default()
        };
        let ok = commit_match(&state, &human).expect("human commit must succeed");
        assert_eq!(ok["accepted"], true);
        assert_eq!(ok["humanOnly"], true);
        assert!(ok["rewards"].is_object());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
