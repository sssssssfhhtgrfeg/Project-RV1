//! Cross-build registry: merges the curated Fortnite catalog with the assets
//! that the C++ game server discovers in the mounted build through Unreal
//! reflection, and exposes the playlist selector used by discovery surfaces
//! and matchmaking.
//!
//! Storage note: accounts, profiles, Discord links, shop rotations, admin
//! state and replay nonces live in `project_r.sqlite` (SQLite WAL). This
//! registry, plus friends/parties/quests/campaign data keyed through
//! `RegistryStore` (`KvTable`), still lives in `project_r_universe.redb` as a
//! documented second store. Migrating those KV tables to SQLite is a follow-up.

use crate::{api_error, extract_client_version, AppState};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::universe::{
    classify_playlist_id, curated_playlist_catalog, detect_client_era, merge_playlist_catalog,
    DiscoveredRegistry, PlaylistDefinition,
};
use redb::{Database, ReadableTable, TableDefinition};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path as StdPath, PathBuf};
use std::sync::{Arc, RwLock};

/// Fixed key/value tables kept in the universe database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KvTable {
    Discovered,
    CreativeIslands,
    CreativeFavorites,
    CreativeHistory,
    Campaign,
    Passes,
    Friends,
    Parties,
    Matches,
    Worlds,
    SocialPresence,
    Bans,
    Replays,
    RuntimeMeta,
    Accounts,
    OfflineProfiles,
    OnlineProfiles,
    Gifts,
}

impl KvTable {
    pub fn name(self) -> &'static str {
        match self {
            Self::Discovered => "discovered_registry",
            Self::CreativeIslands => "creative_islands",
            Self::CreativeFavorites => "creative_favorites",
            Self::CreativeHistory => "creative_history",
            Self::Campaign => "stw_campaign",
            Self::Passes => "pass_progress",
            Self::Friends => "social_friends",
            Self::Parties => "social_parties",
            Self::Matches => "custom_matches",
            Self::Worlds => "metaverse_worlds",
            Self::SocialPresence => "social_presence",
            Self::Bans => "moderation_bans",
            Self::Replays => "replays",
            Self::RuntimeMeta => "runtime_meta",
            Self::Accounts => "accounts",
            Self::OfflineProfiles => "offline_profiles",
            Self::OnlineProfiles => "online_profiles",
            Self::Gifts => "catalog_gifts",
        }
    }

    pub fn all() -> [Self; 18] {
        [
            Self::Discovered,
            Self::CreativeIslands,
            Self::CreativeFavorites,
            Self::CreativeHistory,
            Self::Campaign,
            Self::Passes,
            Self::Friends,
            Self::Parties,
            Self::Matches,
            Self::Worlds,
            Self::SocialPresence,
            Self::Bans,
            Self::Replays,
            Self::RuntimeMeta,
            Self::Accounts,
            Self::OfflineProfiles,
            Self::OnlineProfiles,
            Self::Gifts,
        ]
    }
}

fn table_def(name: &'static str) -> TableDefinition<'static, &'static str, &'static str> {
    TableDefinition::new(name)
}

pub struct RegistryStore {
    db: Database,
    database_dir: PathBuf,
    discovered: RwLock<DiscoveredRegistry>,
}

impl RegistryStore {
    pub fn open(database_dir: &str) -> Result<Arc<Self>, String> {
        let dir = PathBuf::from(database_dir);
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        let db_path = dir.join("project_r_universe.redb");
        let db = Database::create(&db_path)
            .map_err(|e| format!("Failed to open redb {}: {e}", db_path.display()))?;
        let write_txn = db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        for table in KvTable::all() {
            write_txn
                .open_table(table_def(table.name()))
                .map_err(|e| format!("Failed to init table {}: {e}", table.name()))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;

        let store = Arc::new(Self {
            db,
            database_dir: dir,
            discovered: RwLock::new(DiscoveredRegistry::default()),
        });
        if let Ok(Some(raw)) = store.kv_get(KvTable::Discovered, "snapshot") {
            if let Ok(parsed) = serde_json::from_str::<DiscoveredRegistry>(&raw) {
                if let Ok(mut guard) = store.discovered.write() {
                    *guard = parsed;
                }
            }
        }
        Ok(store)
    }

    pub fn database_dir(&self) -> &StdPath {
        &self.database_dir
    }

    pub fn kv_get(&self, table: KvTable, key: &str) -> Result<Option<String>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let tbl = read_txn
            .open_table(table_def(table.name()))
            .map_err(|e| format!("redb open_table {} failed: {e}", table.name()))?;
        match tbl.get(key).map_err(|e| format!("redb get failed: {e}"))? {
            Some(value) => Ok(Some(value.value().to_string())),
            None => Ok(None),
        }
    }

    pub fn kv_put(&self, table: KvTable, key: &str, value: &str) -> Result<(), String> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        {
            let mut tbl = write_txn
                .open_table(table_def(table.name()))
                .map_err(|e| format!("redb open_table {} failed: {e}", table.name()))?;
            tbl.insert(key, value)
                .map_err(|e| format!("redb insert failed: {e}"))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(())
    }

    pub fn kv_delete(&self, table: KvTable, key: &str) -> Result<bool, String> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        let removed = {
            let mut tbl = write_txn
                .open_table(table_def(table.name()))
                .map_err(|e| format!("redb open_table {} failed: {e}", table.name()))?;
            let guard = tbl
                .remove(key)
                .map_err(|e| format!("redb remove failed: {e}"))?;
            let existed = guard.is_some();
            drop(guard);
            existed
        };
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(removed)
    }

    /// List `(key, value)` pairs whose key starts with `prefix`.
    pub fn kv_list_prefix(
        &self,
        table: KvTable,
        prefix: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let tbl = read_txn
            .open_table(table_def(table.name()))
            .map_err(|e| format!("redb open_table {} failed: {e}", table.name()))?;
        let mut out = Vec::new();
        let iter = tbl.iter().map_err(|e| format!("redb iter failed: {e}"))?;
        for entry in iter {
            let (k, v) = entry.map_err(|e| format!("redb iter entry failed: {e}"))?;
            let key = k.value().to_string();
            if key.starts_with(prefix) {
                out.push((key, v.value().to_string()));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    pub fn kv_list(&self, table: KvTable) -> Result<Vec<(String, String)>, String> {
        self.kv_list_prefix(table, "")
    }

    pub fn discovered_snapshot(&self) -> DiscoveredRegistry {
        self.discovered
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Merge a discovery report from the game server and persist it.
    pub fn merge_discovered(
        &self,
        incoming: DiscoveredRegistry,
    ) -> Result<DiscoveredRegistry, String> {
        let mut current = self.discovered_snapshot();
        if !incoming.build_version.is_empty() {
            current.build_version = incoming.build_version.clone();
        }
        current.scanned_at = if incoming.scanned_at.is_empty() {
            Utc::now().to_rfc3339()
        } else {
            incoming.scanned_at.clone()
        };
        current.source = incoming.source.clone();
        merge_assets(&mut current.playlists, incoming.playlists);
        merge_assets(&mut current.playsets, incoming.playsets);
        merge_assets(&mut current.weapons, incoming.weapons);
        merge_assets(&mut current.ai_definitions, incoming.ai_definitions);
        merge_assets(&mut current.tandem_npcs, incoming.tandem_npcs);
        merge_assets(&mut current.zone_themes, incoming.zone_themes);
        merge_assets(&mut current.ai_classes, incoming.ai_classes);
        for hook in incoming.hooks {
            if !current.hooks.contains(&hook) {
                current.hooks.push(hook);
            }
        }
        let raw = serde_json::to_string(&current)
            .map_err(|e| format!("Failed to serialize discovered registry: {e}"))?;
        self.kv_put(KvTable::Discovered, "snapshot", &raw)?;
        if let Ok(mut guard) = self.discovered.write() {
            *guard = current.clone();
        }
        Ok(current)
    }

    /// Full selector: curated catalog plus everything discovered in the build.
    pub fn playlists(&self) -> Vec<PlaylistDefinition> {
        merge_playlist_catalog(&self.discovered_snapshot())
    }

    pub fn playlist(&self, playlist_id: &str) -> Option<PlaylistDefinition> {
        let wanted = playlist_id.trim().trim_start_matches("Default__");
        self.playlists()
            .into_iter()
            .find(|p| p.playlist_id.eq_ignore_ascii_case(wanted))
    }

    /// Resolve rules for any playlist ID, classifying unknown IDs by name.
    pub fn resolve_rules(&self, playlist_id: &str) -> Option<PlaylistDefinition> {
        if let Some(found) = self.playlist(playlist_id) {
            return Some(found);
        }
        let id = playlist_id.trim().trim_start_matches("Default__");
        if id.is_empty() {
            return None;
        }
        let family = classify_playlist_id(id).unwrap_or("battle_royale");
        Some(PlaylistDefinition {
            playlist_id: id.to_string(),
            display_name: id.trim_start_matches("Playlist_").replace(['_', '-'], " "),
            chapter: "Runtime classification".to_string(),
            era: "Any build".to_string(),
            family: family.to_string(),
            match_patterns: Vec::new(),
            source: "classified".to_string(),
            rules: project_r_shared::universe::PlaylistRules::for_family(family),
        })
    }
}

fn merge_assets(
    target: &mut Vec<project_r_shared::universe::DiscoveredAsset>,
    incoming: Vec<project_r_shared::universe::DiscoveredAsset>,
) {
    for asset in incoming {
        if asset.id.trim().is_empty() {
            continue;
        }
        if let Some(existing) = target
            .iter_mut()
            .find(|a| a.id.eq_ignore_ascii_case(&asset.id))
        {
            if existing.path.is_empty() && !asset.path.is_empty() {
                existing.path = asset.path;
            }
            if existing.display_name.is_none() && asset.display_name.is_some() {
                existing.display_name = asset.display_name;
            }
        } else {
            target.push(asset);
        }
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `POST /api/projectr/registry/discovered` — report from `playlist_registry.cpp`.
pub async fn post_discovered_registry(
    State(state): State<Arc<AppState>>,
    Json(snapshot): Json<DiscoveredRegistry>,
) -> impl IntoResponse {
    if snapshot.playlists.is_empty()
        && snapshot.playsets.is_empty()
        && snapshot.weapons.is_empty()
        && snapshot.ai_definitions.is_empty()
        && snapshot.tandem_npcs.is_empty()
        && snapshot.zone_themes.is_empty()
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Discovery snapshot is empty. Scan GObjects in the game client first.",
        );
    }
    match state.registry.merge_discovered(snapshot) {
        Ok(merged) => {
            let playlists = state.registry.playlists();
            let discovered_playlists = merged.playlists.len();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "buildVersion": merged.build_version,
                    "discoveredPlaylists": discovered_playlists,
                    "discoveredPlaysets": merged.playsets.len(),
                    "discoveredWeapons": merged.weapons.len(),
                    "discoveredAiDefinitions": merged.ai_definitions.len(),
                    "discoveredTandemNpcs": merged.tandem_npcs.len(),
                    "discoveredZoneThemes": merged.zone_themes.len(),
                    "selectablePlaylists": playlists.len(),
                })),
            )
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// `GET /api/projectr/playlists` — full merged selector.
pub async fn get_playlists(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let catalog = curated_playlist_catalog();
    let discovered = state.registry.discovered_snapshot();
    let playlists = state.registry.playlists();
    let era = detect_client_era(&version);
    (
        StatusCode::OK,
        Json(json!({
            "activeBuildVersion": version,
            "era": era.as_str(),
            "curatedCount": catalog.len(),
            "discoveredCount": playlists.iter().filter(|p| p.source != "catalog").count(),
            "playlistCount": playlists.len(),
            "discovery": {
                "buildVersion": discovered.build_version,
                "scannedAt": discovered.scanned_at,
                "source": discovered.source,
                "playsets": discovered.playsets.len(),
                "weapons": discovered.weapons.len(),
                "aiDefinitions": discovered.ai_definitions.len(),
                "tandemNpcs": discovered.tandem_npcs.len(),
                "zoneThemes": discovered.zone_themes.len(),
                "hooks": discovered.hooks,
            },
            "playlists": playlists,
        })),
    )
}

/// `GET /api/projectr/playlists/:playlist_id/rules`
pub async fn get_playlist_rules(
    State(state): State<Arc<AppState>>,
    Path(playlist_id): Path<String>,
) -> impl IntoResponse {
    match state.registry.resolve_rules(&playlist_id) {
        Some(def) => (StatusCode::OK, Json(json!(def))),
        None => api_error(StatusCode::NOT_FOUND, "Playlist ID is empty or not valid."),
    }
}

/// `GET /api/projectr/registry/summary`
pub async fn get_registry_summary(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let playlists = state.registry.playlists();
    let discovered = state.registry.discovered_snapshot();
    let mut families: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for p in &playlists {
        *families.entry(p.family.clone()).or_insert(0) += 1;
    }
    Json(json!({
        "playlists": playlists.len(),
        "families": families,
        "discovered": {
            "buildVersion": discovered.build_version,
            "scannedAt": discovered.scanned_at,
            "playlists": discovered.playlists.len(),
            "playsets": discovered.playsets.len(),
            "weapons": discovered.weapons.len(),
            "aiDefinitions": discovered.ai_definitions.len(),
            "tandemNpcs": discovered.tandem_npcs.len(),
            "zoneThemes": discovered.zone_themes.len(),
        }
    }))
}

/// `GET /fortnite/api/game/v2/enabled_features` — every selectable playlist.
pub async fn enabled_features(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let version = extract_client_version(&headers, &state);
    let mut features: Vec<Value> = state
        .registry
        .playlists()
        .into_iter()
        .map(|p| Value::String(p.playlist_id))
        .collect();
    for flag in [
        "CreativeCuratedHub",
        "ProjectRDiscoveryV3",
        "ProjectRPartyV2",
        "ProjectRCustomMatches",
        "ProjectRStwCampaign",
        "ProjectRModernLocker",
    ] {
        features.push(Value::String(flag.to_string()));
    }
    Json(json!({
        "enabled_features": features,
        "activeBuildVersion": version,
        "era": detect_client_era(&version).as_str(),
    }))
}
