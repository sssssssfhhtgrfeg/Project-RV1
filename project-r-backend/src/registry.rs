//! Cross-build registry: merges the curated Fortnite catalog with the assets
//! that the C++ game server discovers in the mounted build through Unreal
//! reflection, and exposes the playlist selector used by discovery surfaces
//! and matchmaking.
//!
//! Storage note: the registry KV tables (`KvTable`), discovered snapshot,
//! friends/parties/quests/campaign data, shield metadata and runtime admin
//! token live in the `registry_kv` table of `projectr.db` (SQLite WAL),
//! the same database as accounts and profiles. On first start after upgrade, an
//! existing `project_r_universe.redb` is imported once (`INSERT OR IGNORE`) and
//! renamed to `project_r_universe.redb.migrated`. There is no second live store.

use crate::db::DbPool;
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
use rusqlite::{params, OptionalExtension};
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
    pool: DbPool,
    database_dir: PathBuf,
    discovered: RwLock<DiscoveredRegistry>,
}

impl RegistryStore {
    #[allow(dead_code)]
    pub fn open(database_dir: &str) -> Result<Arc<Self>, String> {
        let dir = PathBuf::from(database_dir);
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        let sqlite_path = dir.join("projectr.db");
        let pool = DbPool::open(&sqlite_path)?;
        let store = Arc::new(Self {
            pool,
            database_dir: dir.clone(),
            discovered: RwLock::new(DiscoveredRegistry::default()),
        });
        store.import_legacy_redb(&dir)?;
        if let Ok(Some(raw)) = store.kv_get(KvTable::Discovered, "snapshot") {
            if let Ok(parsed) = serde_json::from_str::<DiscoveredRegistry>(&raw) {
                if let Ok(mut guard) = store.discovered.write() {
                    *guard = parsed;
                }
            }
        }
        Ok(store)
    }

    /// Open the registry KV store in the mode-isolated database for `config`.
    /// Offline (`data/offline/`) and online (`data/online/`) never share state.
    pub fn open_for_config(config: &project_r_shared::ProjectRConfig) -> Result<Arc<Self>, String> {
        let mode = config.storage.effective_mode(&config.project);
        let sqlite_path = config.storage.registry_database_path(mode);
        let dir = sqlite_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        let pool = DbPool::open(&sqlite_path)?;
        let store = Arc::new(Self {
            pool,
            database_dir: dir.clone(),
            discovered: RwLock::new(DiscoveredRegistry::default()),
        });
        store.import_legacy_redb(&dir)?;
        if let Ok(Some(raw)) = store.kv_get(KvTable::Discovered, "snapshot") {
            if let Ok(parsed) = serde_json::from_str::<DiscoveredRegistry>(&raw) {
                if let Ok(mut guard) = store.discovered.write() {
                    *guard = parsed;
                }
            }
        }
        Ok(store)
    }

    /// One-time import of the old `project_r_universe.redb` KV tables into the
    /// `registry_kv` table of `projectr.db`. Existing SQLite rows win, so
    /// restarting after a partial import is safe. The redb file is renamed so
    /// no process reads or writes it again.
    fn import_legacy_redb(&self, dir: &StdPath) -> Result<(), String> {
        const IMPORT_MARKER_KEY: &str = "legacy_redb_imported";
        if self
            .kv_get(KvTable::RuntimeMeta, IMPORT_MARKER_KEY)?
            .as_deref()
            == Some("1")
        {
            return Ok(());
        }
        let legacy_path = dir.join("project_r_universe.redb");
        if !legacy_path.is_file() {
            return Ok(());
        }
        let db = Database::open(&legacy_path)
            .map_err(|e| format!("Failed to open legacy redb {}: {e}", legacy_path.display()))?;
        let mut rows: Vec<(KvTable, String, String)> = Vec::new();
        {
            let read_txn = db
                .begin_read()
                .map_err(|e| format!("Legacy redb begin_read failed: {e}"))?;
            for table in KvTable::all() {
                let tbl = match read_txn.open_table(table_def(table.name())) {
                    Ok(tbl) => tbl,
                    Err(redb::TableError::TableDoesNotExist(_)) => continue,
                    Err(err) => {
                        return Err(format!(
                            "Legacy redb open_table {} failed: {err}",
                            table.name()
                        ))
                    }
                };
                let iter = tbl
                    .iter()
                    .map_err(|e| format!("Legacy redb scan {} failed: {e}", table.name()))?;
                for entry in iter {
                    let (key, value) = entry
                        .map_err(|e| format!("Legacy redb read {} failed: {e}", table.name()))?;
                    rows.push((table, key.value().to_string(), value.value().to_string()));
                }
            }
        }
        drop(db);
        let imported = rows.len();
        let now = Utc::now().to_rfc3339();
        self.pool.with_tx(|tx| {
            for (table, key, value) in &rows {
                tx.execute(
                    "INSERT OR IGNORE INTO registry_kv (table_name, key, value, updated_at)\n\
                     VALUES (?1, ?2, ?3, ?4)",
                    params![table.name(), key, value, now.as_str()],
                )
                .map_err(|e| format!("SQLite legacy KV import failed: {e}"))?;
            }
            // The marker commits with the imported rows, so a failed rename
            // can never re-import (and resurrect deleted) rows on later starts.
            tx.execute(
                "INSERT OR IGNORE INTO registry_kv (table_name, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![KvTable::RuntimeMeta.name(), IMPORT_MARKER_KEY, "1", now.as_str()],
            )
            .map_err(|e| format!("SQLite legacy import marker failed: {e}"))?;
            Ok(())
        })?;
        let migrated_path = dir.join("project_r_universe.redb.migrated");
        if let Err(err) = fs::rename(&legacy_path, &migrated_path) {
            tracing::warn!(
                "[ProjectR-Backend] Could not rename migrated legacy redb {}: {err}",
                legacy_path.display()
            );
        }
        tracing::info!(
            "[ProjectR-Backend] Imported {imported} legacy redb records into SQLite WAL registry_kv"
        );
        Ok(())
    }

    pub fn database_dir(&self) -> &StdPath {
        &self.database_dir
    }

    pub fn kv_get(&self, table: KvTable, key: &str) -> Result<Option<String>, String> {
        self.pool.with_read(|conn| {
            conn.query_row(
                "SELECT value FROM registry_kv WHERE table_name = ?1 AND key = ?2",
                params![table.name(), key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| format!("SQLite registry KV read failed: {e}"))
        })
    }

    pub fn kv_put(&self, table: KvTable, key: &str, value: &str) -> Result<(), String> {
        self.pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO registry_kv (table_name, key, value, updated_at)\n\
                 VALUES (?1, ?2, ?3, ?4)\n\
                 ON CONFLICT(table_name, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![table.name(), key, value, Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite registry KV write failed: {e}"))?;
            Ok(())
        })
    }

    /// Atomically read-modify-write one KV row inside a single `BEGIN IMMEDIATE`
    /// transaction. The updater receives the current value (if any) and returns
    /// the replacement value.
    pub fn kv_update<F>(&self, table: KvTable, key: &str, updater: F) -> Result<String, String>
    where
        F: FnOnce(Option<&str>) -> Result<String, String>,
    {
        self.pool.with_tx(|tx| {
            let existing = tx
                .query_row(
                    "SELECT value FROM registry_kv WHERE table_name = ?1 AND key = ?2",
                    params![table.name(), key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite registry KV read failed: {e}"))?;
            let next = updater(existing.as_deref())?;
            tx.execute(
                "INSERT INTO registry_kv (table_name, key, value, updated_at)\n\
                 VALUES (?1, ?2, ?3, ?4)\n\
                 ON CONFLICT(table_name, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![table.name(), key, next.as_str(), Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite registry KV write failed: {e}"))?;
            Ok(next)
        })
    }

    pub fn kv_delete(&self, table: KvTable, key: &str) -> Result<bool, String> {
        self.pool.with_tx(|tx| {
            let changed = tx
                .execute(
                    "DELETE FROM registry_kv WHERE table_name = ?1 AND key = ?2",
                    params![table.name(), key],
                )
                .map_err(|e| format!("SQLite registry KV delete failed: {e}"))?;
            Ok(changed > 0)
        })
    }

    /// List `(key, value)` pairs whose key starts with `prefix`.
    pub fn kv_list_prefix(
        &self,
        table: KvTable,
        prefix: &str,
    ) -> Result<Vec<(String, String)>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare("SELECT key, value FROM registry_kv WHERE table_name = ?1 ORDER BY key")
                .map_err(|e| format!("SQLite registry KV prepare failed: {e}"))?;
            let rows = stmt
                .query_map(params![table.name()], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| format!("SQLite registry KV query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                let (key, value) =
                    row.map_err(|e| format!("SQLite registry KV row failed: {e}"))?;
                if key.starts_with(prefix) {
                    out.push((key, value));
                }
            }
            Ok(out)
        })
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

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::universe::{DiscoveredAsset, DiscoveredRegistry};

    fn temp_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("projectr-registry-test-{}", uuid::Uuid::new_v4()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn registry_kv_persists_in_sqlite_and_lists_prefix() {
        let dir = temp_dir();
        let store = RegistryStore::open(dir.to_str().expect("utf8 temp dir")).expect("open");
        store
            .kv_put(KvTable::Friends, "friend:b", "{\"id\":\"b\"}")
            .unwrap();
        store
            .kv_put(KvTable::Friends, "friend:a", "{\"id\":\"a\"}")
            .unwrap();
        store
            .kv_put(KvTable::Parties, "party:1", "{\"id\":\"1\"}")
            .unwrap();
        store
            .kv_put(KvTable::RuntimeMeta, "admin_token", "pr_admin_sqlite")
            .unwrap();

        let friends = store.kv_list_prefix(KvTable::Friends, "friend:").unwrap();
        assert_eq!(
            friends.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
            vec!["friend:a", "friend:b"]
        );
        assert!(store.kv_delete(KvTable::Friends, "friend:a").unwrap());
        assert!(!store.kv_delete(KvTable::Friends, "friend:a").unwrap());

        let snapshot = DiscoveredRegistry {
            build_version: "44.10".to_string(),
            source: "test".to_string(),
            playlists: vec![DiscoveredAsset::simple(
                "Playlist_Test",
                "FortPlaylistAthena",
            )],
            ..Default::default()
        };
        store.merge_discovered(snapshot).unwrap();
        drop(store);

        // One database file holds both account vault and registry KV rows.
        let conn = rusqlite::Connection::open(dir.join("projectr.db")).unwrap();
        let kv_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM registry_kv", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kv_rows, 4);
        drop(conn);

        let reopened = RegistryStore::open(dir.to_str().expect("utf8 temp dir")).expect("reopen");
        assert_eq!(
            reopened
                .kv_get(KvTable::RuntimeMeta, "admin_token")
                .unwrap()
                .as_deref(),
            Some("pr_admin_sqlite")
        );
        assert_eq!(
            reopened
                .kv_get(KvTable::Friends, "friend:b")
                .unwrap()
                .as_deref(),
            Some("{\"id\":\"b\"}")
        );
        assert!(reopened
            .kv_get(KvTable::Friends, "friend:a")
            .unwrap()
            .is_none());
        let discovered = reopened.discovered_snapshot();
        assert_eq!(discovered.build_version, "44.10");
        assert_eq!(discovered.playlists.len(), 1);
    }

    #[test]
    fn legacy_redb_is_imported_once_and_renamed() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let legacy_path = dir.join("project_r_universe.redb");
        let snapshot = DiscoveredRegistry {
            build_version: "44.10".to_string(),
            source: "legacy-redb".to_string(),
            playlists: vec![DiscoveredAsset::simple(
                "Playlist_Legacy",
                "FortPlaylistAthena",
            )],
            ..Default::default()
        };
        let snapshot_json = serde_json::to_string(&snapshot).unwrap();
        {
            let db = Database::create(&legacy_path).expect("create legacy redb");
            let write = db.begin_write().unwrap();
            {
                let mut meta = write
                    .open_table(TableDefinition::<&str, &str>::new(
                        KvTable::RuntimeMeta.name(),
                    ))
                    .unwrap();
                meta.insert("admin_token", "pr_admin_legacy").unwrap();
                let mut friends = write
                    .open_table(TableDefinition::<&str, &str>::new(KvTable::Friends.name()))
                    .unwrap();
                friends
                    .insert("friend:legacy", "{\"id\":\"legacy\"}")
                    .unwrap();
                let mut parties = write
                    .open_table(TableDefinition::<&str, &str>::new(KvTable::Parties.name()))
                    .unwrap();
                parties
                    .insert("party:legacy", "{\"id\":\"legacy\"}")
                    .unwrap();
                let mut discovered = write
                    .open_table(TableDefinition::<&str, &str>::new(
                        KvTable::Discovered.name(),
                    ))
                    .unwrap();
                discovered
                    .insert("snapshot", snapshot_json.as_str())
                    .unwrap();
            }
            write.commit().unwrap();
        }

        let store = RegistryStore::open(dir.to_str().expect("utf8 temp dir")).expect("open");
        assert_eq!(
            store
                .kv_get(KvTable::RuntimeMeta, "admin_token")
                .unwrap()
                .as_deref(),
            Some("pr_admin_legacy")
        );
        assert_eq!(
            store
                .kv_get(KvTable::Friends, "friend:legacy")
                .unwrap()
                .as_deref(),
            Some("{\"id\":\"legacy\"}")
        );
        assert_eq!(
            store
                .kv_get(KvTable::Parties, "party:legacy")
                .unwrap()
                .as_deref(),
            Some("{\"id\":\"legacy\"}")
        );
        assert_eq!(store.discovered_snapshot().source, "legacy-redb");
        assert!(!legacy_path.exists());
        assert!(dir.join("project_r_universe.redb.migrated").is_file());

        // Existing SQLite rows survive and win over a second import attempt.
        store
            .kv_put(KvTable::RuntimeMeta, "admin_token", "pr_admin_sqlite_new")
            .unwrap();
        drop(store);
        let reopened = RegistryStore::open(dir.to_str().expect("utf8 temp dir")).expect("reopen");
        assert_eq!(
            reopened
                .kv_get(KvTable::RuntimeMeta, "admin_token")
                .unwrap()
                .as_deref(),
            Some("pr_admin_sqlite_new")
        );
        assert!(dir.join("project_r_universe.redb.migrated").is_file());
    }
}
