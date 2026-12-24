//! Creative Mode, Discovery surfaces (v1 / v2 / v3-style), favorites, history,
//! and island save/load. Everything is persisted per account in redb, and
//! islands are also written to disk as JSON files.

use crate::registry::KvTable;
use crate::{api_error, extract_client_version, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::universe::{detect_client_era, ClientEra};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandRecord {
    #[serde(default)]
    pub island_code: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub creator: String,
    #[serde(default = "default_max_players")]
    pub max_players: u32,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub era: String,
    #[serde(default)]
    pub placed_actors: Vec<Value>,
    #[serde(default)]
    pub devices: Vec<Value>,
    #[serde(default)]
    pub metadata: Value,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_max_players() -> u32 {
    16
}

fn default_mode() -> String {
    "creative".to_string()
}

impl IslandRecord {
    fn from_body(island_code: &str, body: Value, version: &str) -> Self {
        let mut record: IslandRecord =
            serde_json::from_value(body.clone()).unwrap_or_else(|_| IslandRecord {
                island_code: island_code.to_string(),
                title: String::new(),
                description: String::new(),
                tags: Vec::new(),
                creator: String::new(),
                max_players: 16,
                mode: "creative".to_string(),
                era: detect_client_era(version).as_str().to_string(),
                placed_actors: Vec::new(),
                devices: Vec::new(),
                metadata: Value::Null,
                created_at: String::new(),
                updated_at: String::new(),
            });
        record.island_code = island_code.to_string();
        if record.placed_actors.is_empty() {
            if let Some(arr) = body
                .get("placedActors")
                .or_else(|| body.get("actors"))
                .or_else(|| body.get("buildingActors"))
                .and_then(|v| v.as_array())
            {
                record.placed_actors = arr.clone();
            }
        }
        if record.devices.is_empty() {
            if let Some(arr) = body.get("deviceProperties").and_then(|v| v.as_array()) {
                record.devices = arr.clone();
            }
        }
        if record.title.trim().is_empty() {
            record.title = format!("Project R Island {island_code}");
        }
        if record.creator.trim().is_empty() {
            record.creator = body
                .get("accountId")
                .and_then(|v| v.as_str())
                .unwrap_or("ProjectR_OfflineUser")
                .to_string();
        }
        if record.era.trim().is_empty() {
            record.era = detect_client_era(version).as_str().to_string();
        }
        let now = Utc::now().to_rfc3339();
        if record.created_at.is_empty() {
            record.created_at = now.clone();
        }
        record.updated_at = now;
        record
    }

    fn to_item(&self) -> Value {
        json!({
            "islandCode": self.island_code,
            "code": self.island_code,
            "title": self.title,
            "description": self.description,
            "tags": self.tags,
            "creator": self.creator,
            "maxPlayers": self.max_players,
            "mode": self.mode,
            "era": self.era,
            "placedActorCount": self.placed_actors.len(),
            "deviceCount": self.devices.len(),
            "updatedAt": self.updated_at,
        })
    }
}

fn valid_island_code(code: &str) -> bool {
    let trimmed = code.trim();
    let all_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if trimmed.contains('-') {
        let parts: Vec<&str> = trimmed.split('-').collect();
        return parts.len() == 3 && parts.iter().all(|p| p.len() == 4 && all_digits(p));
    }
    trimmed.len() == 12 && all_digits(trimmed)
}

/// Curated showcase islands shown in Discovery before players save their own.
pub fn curated_islands() -> Vec<IslandRecord> {
    let now = Utc::now().to_rfc3339();
    let seeds = [
        (
            "0001-0001-0001",
            "Project R Sandbox",
            "Flat grass island with full device gallery and Creative Phone tools.",
            vec!["sandbox", "devices"],
            16,
        ),
        (
            "0002-0002-0002",
            "Boxfight Arena",
            "Tiered 1v1 to 4v4 boxfight arena with reset buttons.",
            vec!["boxfight", "pvp", "competitive"],
            8,
        ),
        (
            "0003-0003-0003",
            "Zone Wars Classic",
            "Shrinking zone survival with randomly rolled loadouts.",
            vec!["zonewars", "pvp"],
            16,
        ),
        (
            "0004-0004-0004",
            "Prop Hunt HQ",
            "Hunters versus props across a compact town.",
            vec!["parody", "party"],
            12,
        ),
        (
            "0005-0005-0005",
            "Deathrun Gauntlet",
            "Timed trap corridors with checkpoints.",
            vec!["deathrun", "parkour"],
            8,
        ),
        (
            "0006-0006-0006",
            "Red vs Blue",
            "Team deathmatch with capture points and respawns.",
            vec!["pvp", "team"],
            16,
        ),
        (
            "0007-0007-0007",
            "Tilted Free For All",
            "Open city free-for-all with respawns and loot chests.",
            vec!["pvp", "city"],
            12,
        ),
        (
            "0008-0008-0008",
            "STW Endurance Sim",
            "Wave survival arena inspired by Save the World endurance.",
            vec!["survival", "waves"],
            4,
        ),
        (
            "0009-0009-0009",
            "Rocket Race Loop",
            "Boost pad circuit with checkpoints and laps.",
            vec!["racing", "vehicles"],
            12,
        ),
        (
            "0010-0010-0010",
            "Jam Stage Lounge",
            "Music lounge with instrument props and stage lights.",
            vec!["music", "social"],
            16,
        ),
    ];
    seeds
        .into_iter()
        .map(|(code, title, desc, tags, max)| IslandRecord {
            island_code: code.to_string(),
            title: title.to_string(),
            description: desc.to_string(),
            tags: tags.into_iter().map(ToString::to_string).collect(),
            creator: "ProjectR".to_string(),
            max_players: max,
            mode: "creative".to_string(),
            era: "all".to_string(),
            placed_actors: Vec::new(),
            devices: Vec::new(),
            metadata: json!({ "curated": true }),
            created_at: now.clone(),
            updated_at: now.clone(),
        })
        .collect()
}

/// Every island: curated seeds plus saved islands from redb.
pub fn all_islands(state: &AppState) -> Vec<IslandRecord> {
    let mut islands = curated_islands();
    if let Ok(saved) = state.registry.kv_list(KvTable::CreativeIslands) {
        for (_, raw) in saved {
            if let Ok(rec) = serde_json::from_str::<IslandRecord>(&raw) {
                islands.retain(|i| !i.island_code.eq_ignore_ascii_case(&rec.island_code));
                islands.insert(0, rec);
            }
        }
    }
    islands
}

fn favorites_for(state: &AppState, account_id: &str) -> Vec<Value> {
    let prefix = format!("{account_id}|");
    state
        .registry
        .kv_list_prefix(KvTable::CreativeFavorites, &prefix)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<Value>(&raw).ok())
        .collect()
}

fn history_for(state: &AppState, account_id: &str) -> Vec<Value> {
    let prefix = format!("{account_id}|");
    let mut entries: Vec<Value> = state
        .registry
        .kv_list_prefix(KvTable::CreativeHistory, &prefix)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<Value>(&raw).ok())
        .collect();
    entries.sort_by(|a, b| {
        b.get("playedAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .cmp(a.get("playedAt").and_then(|v| v.as_str()).unwrap_or(""))
    });
    entries
}

fn surface_panels(islands: &[IslandRecord]) -> Vec<Value> {
    let items: Vec<Value> = islands.iter().map(|i| i.to_item()).collect();
    vec![
        json!({
            "panelName": "Creative Picks",
            "panelType": "creative",
            "pages": [{ "results": items, "hasMore": false }],
            "Pages": [{ "Results": items, "HasMore": false }],
        }),
        json!({
            "panelName": "Playlists",
            "panelType": "playlist",
            "pages": [{ "results": [], "hasMore": false }],
            "Pages": [{ "Results": [], "HasMore": false }],
        }),
    ]
}

/// Build an era-appropriate Discovery payload for the client version.
fn build_surface(
    era: ClientEra,
    surface: &str,
    account_id: &str,
    islands: &[IslandRecord],
) -> Value {
    let items: Vec<Value> = islands.iter().map(|i| i.to_item()).collect();
    let panels = surface_panels(islands);
    match era {
        ClientEra::LegacyCreative => json!({
            "SurfaceName": surface,
            "Panels": panels,
            "Era": era.as_str(),
            "AccountId": account_id,
            "CreativePortals": items,
            "CacheExpire": "2099-12-31T23:59:59.999Z",
        }),
        ClientEra::DiscoveryV1 => json!({
            "surfaceName": surface,
            "panels": panels,
            "Panels": panels,
            "creativePortals": items,
            "accountId": account_id,
            "era": era.as_str(),
            "hasMore": false,
        }),
        ClientEra::DiscoveryV2 => json!({
            "surfaceName": surface,
            "surfaceLayout": panels,
            "panels": panels,
            "results": items,
            "accountId": account_id,
            "era": era.as_str(),
            "hasMore": false,
        }),
        ClientEra::ModernLinks => json!({
            "surfaceName": surface,
            "surfaceLayout": panels,
            "panels": panels,
            "results": items,
            "links": items
                .iter()
                .map(|i| json!({
                    "linkType": "creative",
                    "code": i.get("islandCode").cloned().unwrap_or(Value::Null),
                    "title": i.get("title").cloned().unwrap_or(Value::Null),
                    "description": i.get("description").cloned().unwrap_or(Value::Null),
                }))
                .collect::<Vec<_>>(),
            "accountId": account_id,
            "era": era.as_str(),
            "hasMore": false,
        }),
    }
}

fn parse_body(body: &Bytes) -> Value {
    if body.is_empty() {
        return json!({});
    }
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

/// Discovery v1/v2/v3 surface. Accepts GET (query `surface`) and POST (JSON body).
pub async fn discovery_surface(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let era = detect_client_era(&version);
    let payload = parse_body(&body);
    let surface = payload
        .get("surface")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .or_else(|| params.get("surface").cloned())
        .unwrap_or_else(|| "Creative".to_string());
    let islands = all_islands(&state);
    let mut out = build_surface(era, &surface, &account_id, &islands);
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "favorites".to_string(),
            json!(favorites_for(&state, &account_id)),
        );
        obj.insert(
            "history".to_string(),
            json!(history_for(&state, &account_id)),
        );
    }
    (StatusCode::OK, Json(out))
}

/// Creative-specific discovery surface.
pub async fn creative_surface(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let era = detect_client_era(&version);
    let islands = all_islands(&state);
    let surface = build_surface(era, "Creative", &account_id, &islands);
    Json(json!({
        "accountId": account_id,
        "surface": "Creative",
        "era": era.as_str(),
        "results": islands.iter().map(|i| i.to_item()).collect::<Vec<_>>(),
        "hasMore": false,
        "favorites": favorites_for(&state, &account_id),
        "history": history_for(&state, &account_id),
        "surfaceData": surface,
    }))
}

/// `GET`/`POST /fortnite/api/game/v2/creative/favorites/:account_id`
pub async fn creative_favorites(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    if let Some(code) = payload
        .get("islandCode")
        .or_else(|| payload.get("code"))
        .and_then(|v| v.as_str())
    {
        if !valid_island_code(code) {
            return api_error(StatusCode::BAD_REQUEST, "Invalid island code.").into_response();
        }
        let entry = json!({
            "accountId": account_id,
            "islandCode": code,
            "addedAt": Utc::now().to_rfc3339(),
        });
        let key = format!("{account_id}|{code}");
        if let Err(e) = state
            .registry
            .kv_put(KvTable::CreativeFavorites, &key, &entry.to_string())
        {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
        }
    }
    Json(json!({
        "accountId": account_id,
        "favorites": favorites_for(&state, &account_id),
    }))
    .into_response()
}

pub async fn creative_favorite_remove(
    Path((account_id, island_code)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let key = format!("{account_id}|{island_code}");
    let _ = state.registry.kv_delete(KvTable::CreativeFavorites, &key);
    Json(json!({
        "accountId": account_id,
        "favorites": favorites_for(&state, &account_id),
    }))
}

/// `GET`/`POST /fortnite/api/game/v2/creative/history/:account_id`
pub async fn creative_history(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    if let Some(code) = payload
        .get("islandCode")
        .or_else(|| payload.get("code"))
        .and_then(|v| v.as_str())
    {
        if !valid_island_code(code) {
            return api_error(StatusCode::BAD_REQUEST, "Invalid island code.").into_response();
        }
        let title = payload
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let entry = json!({
            "accountId": account_id,
            "islandCode": code,
            "title": title,
            "playedAt": Utc::now().to_rfc3339(),
        });
        let key = format!("{account_id}|{code}");
        if let Err(e) = state
            .registry
            .kv_put(KvTable::CreativeHistory, &key, &entry.to_string())
        {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
        }
    }
    Json(json!({
        "accountId": account_id,
        "history": history_for(&state, &account_id),
    }))
    .into_response()
}

/// `POST /fortnite/api/game/v2/creative/island/:island_code/save`
///
/// Saves placed BuildingActor classes, transforms, and device properties to
/// redb and to `<database_dir>/creative_islands/<code>.json`.
pub async fn creative_island_save(
    Path(island_code): Path<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if !valid_island_code(&island_code) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid island code.");
    }
    let version = extract_client_version(&headers, &state);
    let payload = parse_body(&body);
    if payload.is_null() || payload.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return api_error(StatusCode::BAD_REQUEST, "Island save body is empty.");
    }
    let record = IslandRecord::from_body(&island_code, payload, &version);
    let raw = match serde_json::to_string_pretty(&record) {
        Ok(raw) => raw,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if let Err(e) = state
        .registry
        .kv_put(KvTable::CreativeIslands, &island_code, &raw)
    {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    // Mirror to disk as JSON so islands survive even without redb.
    let dir = state.registry.database_dir().join("creative_islands");
    let file_path = dir.join(format!("{island_code}.json"));
    if let Err(e) = fs::create_dir_all(&dir).and_then(|_| fs::write(&file_path, raw.as_bytes())) {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!(
                "Saved to redb, but failed to write {}: {e}",
                file_path.display()
            ),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "islandCode": record.island_code,
            "placedActorCount": record.placed_actors.len(),
            "deviceCount": record.devices.len(),
            "file": file_path.display().to_string(),
            "island": record.to_item(),
        })),
    )
}

/// `GET /fortnite/api/game/v2/creative/island/:island_code/load`
pub async fn creative_island_load(
    Path(island_code): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !valid_island_code(&island_code) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid island code.");
    }
    let from_redb = state
        .registry
        .kv_get(KvTable::CreativeIslands, &island_code)
        .ok()
        .flatten();
    let raw = from_redb.or_else(|| {
        let path = state
            .registry
            .database_dir()
            .join("creative_islands")
            .join(format!("{island_code}.json"));
        fs::read_to_string(path).ok()
    });
    let Some(raw) = raw else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Island {island_code} is not saved yet."),
        );
    };
    match serde_json::from_str::<IslandRecord>(&raw) {
        Ok(record) => (StatusCode::OK, Json(json!(record))),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /api/projectr/creative/islands`
pub async fn list_creative_islands(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let islands = all_islands(&state);
    Json(json!({
        "count": islands.len(),
        "islands": islands.iter().map(|i| i.to_item()).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------
// 1v1 Island Creator (12-digit XXXX-XXXX-XXXX codes) + mnemonic links
// ---------------------------------------------------------------------------

/// Normalize a 12-digit island code to `XXXX-XXXX-XXXX`. Non-numeric
/// mnemonics keep their trimmed uppercase form.
fn normalize_mnemonic(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 12 {
        format!("{}-{}-{}", &digits[0..4], &digits[4..8], &digits[8..12])
    } else {
        raw.trim().to_ascii_uppercase()
    }
}

fn generate_12_digit_code() -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    let mut digits = String::with_capacity(12);
    for b in bytes.iter().take(12) {
        digits.push(char::from(b'0' + (b % 10)));
    }
    // Avoid a leading zero so the code reads cleanly in every UI.
    if digits.starts_with('0') {
        digits.replace_range(0..1, "1");
    }
    format!("{}-{}-{}", &digits[0..4], &digits[4..8], &digits[8..12])
}

fn persist_island(state: &AppState, record: &IslandRecord) -> Result<String, String> {
    let raw = serde_json::to_string_pretty(record).map_err(|e| e.to_string())?;
    state
        .registry
        .kv_put(KvTable::CreativeIslands, &record.island_code, &raw)?;
    let dir = state.registry.database_dir().join("creative_islands");
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{}.json", record.island_code));
    fs::write(&path, raw.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path.display().to_string())
}

fn find_saved_island(state: &AppState, code: &str) -> Option<IslandRecord> {
    if let Ok(Some(raw)) = state.registry.kv_get(KvTable::CreativeIslands, code) {
        if let Ok(record) = serde_json::from_str::<IslandRecord>(&raw) {
            return Some(record);
        }
    }
    let path = state
        .registry
        .database_dir()
        .join("creative_islands")
        .join(format!("{code}.json"));
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(record) = serde_json::from_str::<IslandRecord>(&raw) {
            return Some(record);
        }
    }
    curated_islands()
        .into_iter()
        .find(|i| i.island_code.eq_ignore_ascii_case(code))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Create1v1Request {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, alias = "accountId", alias = "creator")]
    pub creator: Option<String>,
    #[serde(default)]
    pub era: Option<String>,
    #[serde(default)]
    pub max_players: Option<u32>,
    #[serde(default)]
    pub rounds_to_win: Option<u32>,
    #[serde(default)]
    pub build_limit: Option<u32>,
    #[serde(default)]
    pub settings: Option<Value>,
}

/// `POST /api/projectr/creative/1v1/create`
///
/// Creates a 1v1 creative island with a fresh 12-digit `XXXX-XXXX-XXXX` code
/// and persists it to redb and `<database_dir>/creative_islands/<code>.json`.
pub async fn create_1v1_island(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<Create1v1Request>,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let mut code = String::new();
    for _ in 0..64 {
        let candidate = generate_12_digit_code();
        if state
            .registry
            .kv_get(KvTable::CreativeIslands, &candidate)
            .ok()
            .flatten()
            .is_none()
        {
            code = candidate;
            break;
        }
    }
    if code.is_empty() {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not allocate a unique 1v1 island code.",
        )
        .into_response();
    }
    let title = req
        .title
        .unwrap_or_else(|| format!("1v1 Arena {code}"))
        .trim()
        .chars()
        .take(64)
        .collect::<String>();
    let title = if title.is_empty() {
        format!("1v1 Arena {code}")
    } else {
        title
    };
    let description = req
        .description
        .unwrap_or_else(|| {
            "Project R 1v1 creative island. First to the round limit wins.".to_string()
        })
        .trim()
        .chars()
        .take(280)
        .collect::<String>();
    let creator = req
        .creator
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string())
        .trim()
        .chars()
        .take(64)
        .collect::<String>();
    let max_players = req.max_players.unwrap_or(2).clamp(2, 16);
    let rounds_to_win = req.rounds_to_win.unwrap_or(3).clamp(1, 20);
    let build_limit = req.build_limit.unwrap_or(150).clamp(0, 2000);
    let era = req
        .era
        .unwrap_or_else(|| detect_client_era(&version).as_str().to_string());
    let now = Utc::now().to_rfc3339();
    let mut tags = vec!["1v1".to_string(), "pvp".to_string(), "creative".to_string()];
    tags.sort();
    tags.dedup();
    let settings = req.settings.unwrap_or_else(|| json!({}));
    let record = IslandRecord {
        island_code: code.clone(),
        title: title.clone(),
        description: description.clone(),
        tags,
        creator: creator.clone(),
        max_players,
        mode: "1v1".to_string(),
        era,
        placed_actors: Vec::new(),
        devices: Vec::new(),
        metadata: json!({
            "oneVsOne": true,
            "mnemonic": code,
            "roundsToWin": rounds_to_win,
            "buildLimit": build_limit,
            "settings": settings,
        }),
        created_at: now.clone(),
        updated_at: now,
    };
    let file = match persist_island(&state, &record) {
        Ok(path) => path,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let mut payload = record.to_item();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_string(), json!(true));
        obj.insert("mnemonic".to_string(), json!(code));
        obj.insert("createdAt".to_string(), json!(record.created_at));
        obj.insert("metadata".to_string(), record.metadata.clone());
        obj.insert("file".to_string(), json!(file));
    }
    (StatusCode::CREATED, Json(payload)).into_response()
}

/// `GET /api/projectr/creative/1v1/:code` — look up a saved 1v1 island.
pub async fn get_1v1_island(
    Path(code): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let normalized = normalize_mnemonic(&code);
    if !valid_island_code(&normalized) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid island code.").into_response();
    }
    let Some(record) = find_saved_island(&state, &normalized) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Island {normalized} was not found."),
        )
        .into_response();
    };
    let mut payload = record.to_item();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_string(), json!(true));
        obj.insert("mnemonic".to_string(), json!(normalized));
        obj.insert("metadata".to_string(), record.metadata.clone());
        obj.insert("createdAt".to_string(), json!(record.created_at));
    }
    (StatusCode::OK, Json(payload)).into_response()
}

fn mnemonic_entry(record: &IslandRecord) -> Value {
    json!({
        "mnemonic": record.island_code,
        "code": record.island_code,
        "linkType": "V2",
        "version": 1,
        "title": record.title,
        "description": record.description,
        "creator": record.creator,
        "tags": record.tags,
        "maxPlayers": record.max_players,
        "mode": record.mode,
        "era": record.era,
        "metadata": {
            "title": record.title,
            "description": record.description,
            "creator": record.creator,
            "tags": record.tags,
            "maxPlayers": record.max_players,
            "mode": record.mode,
            "oneVsOne": record.metadata.get("oneVsOne").cloned().unwrap_or(json!(false)),
            "roundsToWin": record.metadata.get("roundsToWin").cloned().unwrap_or(Value::Null),
            "buildLimit": record.metadata.get("buildLimit").cloned().unwrap_or(Value::Null),
        },
    })
}

/// `GET /links/api/fn/mnemonic/:mnemonic/related` (and `/api/projectr/creative/mnemonic/:mnemonic/related`).
/// Returns the island that owns the mnemonic/code plus related islands.
pub async fn mnemonic_related(
    Path(mnemonic): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let raw = mnemonic.trim();
    let normalized = normalize_mnemonic(raw);
    let islands = all_islands(&state);
    let needle = raw.to_ascii_lowercase();
    let mut exact: Option<IslandRecord> = None;
    let mut related: Vec<IslandRecord> = Vec::new();
    for record in islands {
        let code_match = record.island_code.eq_ignore_ascii_case(&normalized)
            || record.island_code.eq_ignore_ascii_case(raw);
        if code_match {
            exact = Some(record);
            continue;
        }
        let title_match = !needle.is_empty() && record.title.to_ascii_lowercase().contains(&needle);
        let tag_match = record.tags.iter().any(|t| t.eq_ignore_ascii_case(raw));
        if title_match || tag_match {
            related.push(record);
        }
    }
    let mut entries: Vec<Value> = Vec::new();
    let mut anchor: Option<IslandRecord> = None;
    if let Some(record) = exact {
        let anchor_creator = record.creator.clone();
        let anchor_mode = record.mode.clone();
        entries.push(mnemonic_entry(&record));
        for other in all_islands(&state) {
            if other.island_code.eq_ignore_ascii_case(&record.island_code) {
                continue;
            }
            if (other.creator.eq_ignore_ascii_case(&anchor_creator)
                || other.mode.eq_ignore_ascii_case(&anchor_mode))
                && entries.len() < 13
            {
                entries.push(mnemonic_entry(&other));
            }
        }
        anchor = Some(record);
    } else {
        for record in related.into_iter().take(12) {
            entries.push(mnemonic_entry(&record));
        }
        // Popular 1v1 islands are a useful fallback for an unknown mnemonic.
        if entries.is_empty() {
            for record in all_islands(&state)
                .into_iter()
                .filter(|r| r.tags.iter().any(|t| t.eq_ignore_ascii_case("1v1")))
                .take(12)
            {
                entries.push(mnemonic_entry(&record));
            }
        }
    }
    (StatusCode::OK, Json(json!({
        "ok": true,
        "mnemonic": normalized,
        "code": anchor.as_ref().map(|a| a.island_code.clone()).unwrap_or_else(|| normalized.clone()),
        "count": entries.len(),
        "results": entries,
        "related": entries,
        "hasMore": false,
    }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_codes_are_twelve_digits_with_optional_groups() {
        assert!(valid_island_code("0001-0001-0001"));
        assert!(valid_island_code("123456789012"));
        assert!(!valid_island_code("abc"));
        assert!(!valid_island_code("1234-5678-90ab"));
        assert!(!valid_island_code("1234-5678"));
        assert!(!valid_island_code("1234567890123"));
        assert!(!valid_island_code(""));
    }
}
