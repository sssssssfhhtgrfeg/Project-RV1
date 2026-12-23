//! Auto-update pipeline integration: scans Fortnite builds / paks / AES keys,
//! persists the versioned `data/auto_update_manifest.json` plus a SQLite asset
//! index (`data/auto_update_index.sqlite`), watches for changes, and exposes
//! the manifest and merged cosmetics catalog to the launcher, C++ server and UI.

use crate::{api_error, AppState};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use project_r_shared::auto_update::{
    canonical_manifest_path, canonical_sqlite_path, is_aes_key_file, is_newer_build_version,
    load_existing_manifest, load_manifest_from, mirror_manifest_path, mirror_sqlite_path,
    resolve_default_source_dirs, scan_auto_update_manifest, write_manifest_to, AutoAsset,
    AutoUpdateManifest,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[allow(dead_code)]
const ALL_CATEGORIES: [&str; 9] = [
    "cosmetics",
    "passes",
    "storefront",
    "weapons",
    "bots",
    "bosses",
    "vehicles",
    "sidekicks",
    "abilities",
];

fn open_sqlite(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
    }
    let conn = Connection::open(path)
        .map_err(|e| format!("Failed to open SQLite index {}: {e}", path.display()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS manifest_meta (
             build_version TEXT PRIMARY KEY,
             manifest_json TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS assets (
             build_version TEXT NOT NULL,
             category TEXT NOT NULL,
             id TEXT NOT NULL,
             name TEXT NOT NULL,
             kind TEXT NOT NULL,
             template_id TEXT,
             path TEXT NOT NULL,
             source TEXT NOT NULL,
             PRIMARY KEY (build_version, category, id)
         );
         CREATE INDEX IF NOT EXISTS idx_assets_category_kind ON assets(category, kind);
         CREATE INDEX IF NOT EXISTS idx_assets_build ON assets(build_version);",
    )
    .map_err(|e| format!("Failed to initialize SQLite index: {e}"))?;
    Ok(conn)
}

fn asset_rows(manifest: &AutoUpdateManifest) -> Vec<(&'static str, &AutoAsset)> {
    let mut rows = Vec::new();
    for a in &manifest.cosmetics {
        rows.push(("cosmetics", a));
    }
    for a in &manifest.passes {
        rows.push(("passes", a));
    }
    for a in &manifest.storefront {
        rows.push(("storefront", a));
    }
    for a in &manifest.gameplay.weapons {
        rows.push(("weapons", a));
    }
    for a in &manifest.gameplay.bots {
        rows.push(("bots", a));
    }
    for a in &manifest.gameplay.bosses {
        rows.push(("bosses", a));
    }
    for a in &manifest.gameplay.vehicles {
        rows.push(("vehicles", a));
    }
    for a in &manifest.gameplay.sidekicks {
        rows.push(("sidekicks", a));
    }
    for a in &manifest.gameplay.abilities {
        rows.push(("abilities", a));
    }
    rows
}

pub fn persist_sqlite(path: &Path, manifest: &AutoUpdateManifest) -> Result<(), String> {
    let mut conn = open_sqlite(path)?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("SQLite transaction failed: {e}"))?;
    let build = if manifest.build_version.trim().is_empty() {
        "unknown".to_string()
    } else {
        manifest.build_version.trim().to_string()
    };
    let manifest_json = serde_json::to_string(manifest)
        .map_err(|e| format!("Failed to serialize manifest for SQLite: {e}"))?;
    tx.execute(
        "INSERT INTO manifest_meta (build_version, manifest_json, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(build_version) DO UPDATE SET manifest_json = excluded.manifest_json, updated_at = excluded.updated_at",
        params![build, manifest_json, manifest.updated_at],
    )
    .map_err(|e| format!("SQLite manifest_meta upsert failed: {e}"))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO assets (build_version, category, id, name, kind, template_id, path, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(build_version, category, id) DO UPDATE SET
                   name = excluded.name, kind = excluded.kind, template_id = excluded.template_id,
                   path = excluded.path, source = excluded.source",
            )
            .map_err(|e| format!("SQLite prepare failed: {e}"))?;
        for (category, asset) in asset_rows(manifest) {
            stmt.execute(params![
                build,
                category,
                asset.id,
                asset.name,
                asset.kind,
                asset.template_id,
                asset.path,
                asset.source
            ])
            .map_err(|e| format!("SQLite asset upsert failed: {e}"))?;
        }
    }
    tx.commit()
        .map_err(|e| format!("SQLite commit failed: {e}"))?;
    Ok(())
}

/// Read the newest manifest stored in the SQLite index (fallback loader).
pub fn load_latest_from_sqlite(path: &Path) -> Option<AutoUpdateManifest> {
    let conn = Connection::open(path).ok()?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT manifest_json FROM manifest_meta ORDER BY updated_at DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    raw.and_then(|s| serde_json::from_str::<AutoUpdateManifest>(&s).ok())
}

/// Query indexed assets by category (optionally filtering id/name/kind).
#[allow(dead_code)]
pub fn query_sqlite_assets(
    path: &Path,
    build_version: &str,
    category: &str,
    filter: &str,
) -> Result<Vec<AutoAsset>, String> {
    let conn = open_sqlite(path)?;
    let like = format!("%{}%", filter.trim().to_ascii_lowercase());
    let mut stmt = conn
        .prepare(
            "SELECT id, name, kind, template_id, path, source FROM assets
             WHERE build_version = ?1 AND category = ?2
               AND (?3 = '' OR lower(id) LIKE ?4 OR lower(name) LIKE ?4 OR lower(kind) LIKE ?4)
             ORDER BY id LIMIT 2000",
        )
        .map_err(|e| format!("SQLite prepare failed: {e}"))?;
    let rows = stmt
        .query_map(
            params![
                build_version,
                category,
                filter.trim().to_ascii_lowercase(),
                like
            ],
            |row| {
                Ok(AutoAsset {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    kind: row.get(2)?,
                    template_id: row.get(3)?,
                    path: row.get(4)?,
                    source: row.get(5)?,
                })
            },
        )
        .map_err(|e| format!("SQLite query failed: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("SQLite row failed: {e}"))?);
    }
    Ok(out)
}

fn resolve_scan_dirs(extra_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && !dirs.iter().any(|d| d == &p) {
            dirs.push(p);
        }
    };
    for d in extra_dirs {
        push(d.clone());
    }
    for d in resolve_default_source_dirs() {
        push(d);
    }
    dirs
}

/// Scan Fortnite files, merge with the previous manifest and persist JSON + SQLite.
pub fn scan_and_persist(
    build_version: &str,
    extra_dirs: &[PathBuf],
    database_dir: &str,
    manifest_override: Option<&Path>,
) -> Result<AutoUpdateManifest, String> {
    let manifest_path = manifest_override
        .map(Path::to_path_buf)
        .unwrap_or_else(canonical_manifest_path);
    let sqlite_path = if manifest_override.is_some() {
        manifest_path
            .parent()
            .map(|p| p.join("auto_update_index.sqlite"))
            .unwrap_or_else(canonical_sqlite_path)
    } else {
        canonical_sqlite_path()
    };

    let previous = load_manifest_from(&manifest_path)
        .or_else(load_existing_manifest)
        .or_else(|| {
            let mirror = mirror_manifest_path(database_dir);
            load_manifest_from(&mirror)
        })
        .or_else(|| load_latest_from_sqlite(&sqlite_path));

    let dirs = resolve_scan_dirs(extra_dirs);
    let mut fresh = scan_auto_update_manifest(build_version, &dirs, previous.as_ref());
    // scan_auto_update_manifest keeps previous assets; merge again so a manifest
    // loaded from a mirror or SQLite fallback is never lost.
    fresh = project_r_shared::auto_update::merge_manifests(previous.as_ref(), fresh);

    write_manifest_to(&manifest_path, &fresh)?;
    let mirror = mirror_manifest_path(database_dir);
    if mirror != manifest_path {
        let _ = write_manifest_to(&mirror, &fresh);
    }
    persist_sqlite(&sqlite_path, &fresh)?;
    let mirror_db = mirror_sqlite_path(database_dir);
    if mirror_db != sqlite_path {
        // Best-effort mirror so installed layouts that look under ProjectR_Data find it too.
        let _ = fs::copy(&sqlite_path, &mirror_db);
    }
    Ok(fresh)
}

/// Load the manifest at startup, scanning default folders when none exists yet.
pub fn load_or_scan_startup(build_version: &str, database_dir: &str) -> AutoUpdateManifest {
    if let Some(mut manifest) = load_manifest_from(&canonical_manifest_path())
        .or_else(|| load_manifest_from(&mirror_manifest_path(database_dir)))
        .or_else(|| load_latest_from_sqlite(&canonical_sqlite_path()))
    {
        if manifest.build_version.trim().is_empty() {
            manifest.build_version = build_version.to_string();
        }
        project_r_shared::auto_update::recount_manifest(&mut manifest);
        return manifest;
    }
    match scan_and_persist(build_version, &[], database_dir, None) {
        Ok(manifest) => manifest,
        Err(err) => {
            tracing::warn!("[ProjectR-Backend] Auto-update startup scan failed: {err}");
            AutoUpdateManifest {
                build_version: build_version.to_string(),
                ..AutoUpdateManifest::default()
            }
        }
    }
}

pub fn apply_manifest_to_state(state: &AppState, manifest: AutoUpdateManifest) {
    let manifest_version = manifest.build_version.trim().to_string();
    if let Ok(mut guard) = state.auto_update.write() {
        *guard = Arc::new(manifest);
    }
    if !manifest_version.is_empty() {
        if let Ok(mut active) = state.active_build_version.write() {
            if active.trim().is_empty() || is_newer_build_version(&manifest_version, &active) {
                *active = manifest_version.clone();
            }
        }
    }
    let _ = state.store.state_put(
        "auto_update_last",
        &json!({
            "at": Utc::now().to_rfc3339(),
            "buildVersion": manifest_version,
        }),
    );
}

const WATCH_SIGNATURE_KEY: &str = "auto_update_watch_signature";
const WATCH_FILE_LIMIT: usize = 6000;

fn is_watch_relevant(name: &str) -> bool {
    name.ends_with(".pak")
        || name.ends_with(".utoc")
        || name.ends_with(".ucas")
        || is_aes_key_file(name)
}

fn collect_watch_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 10 || out.len() >= WATCH_FILE_LIMIT {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.filter_map(|e| e.ok()) {
        if out.len() >= WATCH_FILE_LIMIT {
            return;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | "__pycache__"
            ) {
                continue;
            }
            collect_watch_files(&path, depth + 1, out);
        } else if meta.is_file() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if is_watch_relevant(&name) {
                out.push(path);
            }
        }
    }
}

fn source_signature(dirs: &[PathBuf]) -> u64 {
    // Collect only pak/utoc/ucas/AES files. The shared scanner cap sorts all
    // files before filtering, so large trees could drop relevant containers.
    let mut files = Vec::new();
    for dir in dirs {
        collect_watch_files(dir, 0, &mut files);
        if files.len() >= WATCH_FILE_LIMIT {
            break;
        }
    }
    files.sort();
    files.dedup();
    files.truncate(WATCH_FILE_LIMIT);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for path in files {
        path.to_string_lossy().hash(&mut hasher);
        if let Ok(meta) = fs::metadata(&path) {
            meta.len().hash(&mut hasher);
            if let Ok(modified) = meta.modified() {
                if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                    dur.as_nanos().hash(&mut hasher);
                }
            }
        }
    }
    hasher.finish()
}

async fn run_watcher_scan(state: &Arc<AppState>) -> bool {
    let build_version = state
        .active_build_version
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| state.config.project.build_version.clone());
    let database_dir = state.config.storage.database_dir.clone();
    let scanned = tokio::task::spawn_blocking(move || {
        scan_and_persist(&build_version, &[], &database_dir, None)
    })
    .await;
    match scanned {
        Ok(Ok(manifest)) => {
            tracing::info!(
                "[ProjectR-Backend] Auto-update watcher rescanned build {} ({} assets)",
                manifest.build_version,
                manifest.counts.get("total").copied().unwrap_or(0)
            );
            apply_manifest_to_state(state, manifest);
            true
        }
        Ok(Err(err)) => {
            tracing::warn!("[ProjectR-Backend] Auto-update watcher scan failed: {err}");
            false
        }
        Err(err) => {
            tracing::warn!("[ProjectR-Backend] Auto-update watcher task failed: {err}");
            false
        }
    }
}

fn record_watch_signature(state: &AppState, signature: u64) {
    let _ = state
        .store
        .state_put(WATCH_SIGNATURE_KEY, &json!(signature));
}

/// Watch Fortnite source folders and rescan when pak/utoc/ucas/AES files change.
pub fn spawn_watcher(state: Arc<AppState>) -> Option<tokio::task::JoinHandle<()>> {
    let interval_secs: u64 = std::env::var("PROJECTR_AUTO_UPDATE_WATCH_SECS")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(60);
    if interval_secs == 0 {
        return None;
    }
    let dirs = resolve_default_source_dirs();
    if dirs.is_empty() {
        return None;
    }
    let stored_signature = state
        .store
        .state_get(WATCH_SIGNATURE_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.as_u64());
    Some(tokio::spawn(async move {
        let initial_signature = {
            let dirs_clone = dirs.clone();
            tokio::task::spawn_blocking(move || source_signature(&dirs_clone))
                .await
                .unwrap_or(0)
        };
        // A stored signature is the baseline from the last scan. If it differs
        // (files changed while the backend was stopped), scan once immediately
        // instead of waiting for the next live filesystem change. With no stored
        // signature, startup has just scanned or loaded a manifest, so record the
        // current signature without doing a duplicate scan at startup.
        let mut last_scanned = match stored_signature {
            Some(sig) => Some(sig),
            None => {
                record_watch_signature(&state, initial_signature);
                Some(initial_signature)
            }
        };
        if last_scanned != Some(initial_signature) && run_watcher_scan(&state).await {
            record_watch_signature(&state, initial_signature);
            last_scanned = Some(initial_signature);
        }
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(interval_secs.max(5))).await;
            let dirs_clone = dirs.clone();
            let signature = tokio::task::spawn_blocking(move || source_signature(&dirs_clone))
                .await
                .unwrap_or_else(|_| last_scanned.unwrap_or(initial_signature));
            if Some(signature) == last_scanned {
                continue;
            }
            if run_watcher_scan(&state).await {
                record_watch_signature(&state, signature);
                last_scanned = Some(signature);
            }
        }
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    #[serde(default, alias = "build_folder")]
    pub build_folder: Option<String>,
    #[serde(default, alias = "build_version")]
    pub build_version: Option<String>,
    #[serde(default, alias = "extra_dirs", alias = "extraDirs")]
    pub extra_dirs: Vec<String>,
}

/// `POST /api/projectr/auto-update/scan`
pub async fn post_scan(
    State(state): State<Arc<AppState>>,
    body: Option<Json<ScanRequest>>,
) -> Response {
    let req = body.map(|b| b.0).unwrap_or_default();
    let mut extra_dirs: Vec<PathBuf> = Vec::new();
    if let Some(folder) = req
        .build_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let path = PathBuf::from(folder);
        if !path.exists() {
            return api_error(
                StatusCode::BAD_REQUEST,
                format!("Build folder does not exist: {}", path.display()),
            )
            .into_response();
        }
        extra_dirs.push(path);
    }
    for dir in req.extra_dirs {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.exists() {
                extra_dirs.push(path);
            }
        }
    }
    let build_version = req
        .build_version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            state
                .active_build_version
                .read()
                .map(|g| g.clone())
                .unwrap_or_else(|_| state.config.project.build_version.clone())
        });
    let database_dir = state.config.storage.database_dir.clone();
    let result = tokio::task::spawn_blocking(move || {
        scan_and_persist(&build_version, &extra_dirs, &database_dir, None)
    })
    .await;
    match result {
        Ok(Ok(manifest)) => {
            let view = manifest.api_view();
            apply_manifest_to_state(&state, manifest);
            (StatusCode::OK, Json(view)).into_response()
        }
        Ok(Err(err)) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Auto-update scan task failed: {err}"),
        )
        .into_response(),
    }
}

/// `GET /api/projectr/auto-update/manifest`
pub async fn get_manifest(State(state): State<Arc<AppState>>) -> Response {
    let manifest = state
        .auto_update
        .read()
        .map(|g| g.api_view())
        .unwrap_or_default();
    (StatusCode::OK, Json(manifest)).into_response()
}

/// `GET /api/projectr/catalog/cosmetics` (alias `/api/projectr/cosmetics`)
/// Merges built-in preseeded cosmetics with every cosmetic discovered by the
/// auto-update scanner, newest manifest entries first.
pub async fn get_cosmetics_catalog(State(state): State<Arc<AppState>>) -> Response {
    let manifest = state
        .auto_update
        .read()
        .map(|g| Arc::clone(&g))
        .unwrap_or_else(|_| Arc::new(AutoUpdateManifest::default()));
    let fingerprint = format!(
        "{}|{}|{}|{}|{}|{}",
        manifest.build_version,
        manifest.updated_at,
        manifest.cosmetics.len(),
        manifest.passes.len(),
        manifest.storefront.len(),
        manifest.counts.get("total").copied().unwrap_or(0)
    );
    if let Ok(cache) = state.catalog_cache.read() {
        if let Some((key, bytes)) = cache.as_ref() {
            if key == &fingerprint {
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "application/json")],
                    bytes.clone(),
                )
                    .into_response();
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut items: Vec<Value> = Vec::new();
    let mut push_item =
        |template_id: &str, id: &str, name: &str, kind: &str, path: &str, source: &str| {
            if !seen.insert(template_id.to_string()) {
                return;
            }
            items.push(json!({
                "templateId": template_id,
                "id": id,
                "name": name,
                "kind": kind,
                "path": path,
                "source": source,
            }));
        };

    for asset in &manifest.cosmetics {
        let template = asset
            .template_id
            .clone()
            .unwrap_or_else(|| format!("AthenaCharacter:{}", asset.id));
        push_item(
            &template,
            &asset.id,
            &asset.name,
            &asset.kind,
            &asset.path,
            &asset.source,
        );
    }
    for seed in crate::catalog::preseeded_cosmetic_catalog() {
        let (namespace, id) = seed
            .template_id
            .split_once(':')
            .map(|(ns, id)| (ns.to_string(), id.to_string()))
            .unwrap_or_else(|| ("AthenaCharacter".to_string(), seed.template_id.to_string()));
        push_item(seed.template_id, &id, &id, &namespace, "", "builtin");
    }
    let manifest_items = manifest.cosmetics.len();
    let body = json!({
        "buildVersion": manifest.build_version,
        "updatedAt": manifest.updated_at,
        "source": "builtin+auto_update_manifest",
        "manifestCosmeticCount": manifest_items,
        "total": items.len(),
        "items": items,
        "counts": manifest.counts,
        "passes": manifest.passes,
        "storefront": manifest.storefront,
    });
    let bytes =
        axum::body::Bytes::from(serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec()));
    if let Ok(mut cache) = state.catalog_cache.write() {
        *cache = Some((fingerprint, bytes.clone()));
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        bytes,
    )
        .into_response()
}

/// Helper for other backend modules: active build version (state -> manifest -> config).
pub fn active_build_version(state: &AppState) -> String {
    state
        .active_build_version
        .read()
        .ok()
        .map(|g| g.clone())
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            state
                .auto_update
                .read()
                .ok()
                .map(|m| m.build_version.clone())
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| state.config.project.build_version.clone())
}

/// Helper for other modules: category lookup from the in-memory manifest.
#[allow(dead_code)]
pub fn manifest_assets(manifest: &AutoUpdateManifest) -> BTreeMap<&'static str, &Vec<AutoAsset>> {
    let mut map = BTreeMap::new();
    map.insert("cosmetics", &manifest.cosmetics);
    map.insert("passes", &manifest.passes);
    map.insert("storefront", &manifest.storefront);
    map.insert("weapons", &manifest.gameplay.weapons);
    map.insert("bots", &manifest.gameplay.bots);
    map.insert("bosses", &manifest.gameplay.bosses);
    map.insert("vehicles", &manifest.gameplay.vehicles);
    map.insert("sidekicks", &manifest.gameplay.sidekicks);
    map.insert("abilities", &manifest.gameplay.abilities);
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("projectr_autoupdate_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_persists_manifest_and_sqlite_index() {
        let root = temp_dir("roundtrip");
        let paks = root.join("Paks");
        fs::create_dir_all(&paks).unwrap();
        fs::write(
            paks.join("pakchunk0.pak"),
            b"CID_321_TestHero\0WID_TestRifle\0",
        )
        .unwrap();
        fs::write(
            root.join("aes_keys.json"),
            r#"{"k":"00112233445566778899aabbccddeeff"}"#,
        )
        .unwrap();
        let db_dir = root.join("ProjectR_Data");
        let manifest_path = root.join("data").join("auto_update_manifest.json");

        let manifest = scan_and_persist(
            "46.00",
            std::slice::from_ref(&root),
            db_dir.to_str().unwrap(),
            Some(&manifest_path),
        )
        .unwrap();
        assert_eq!(manifest.build_version, "46.00");
        assert!(manifest
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_321_TestHero"));
        assert!(manifest
            .gameplay
            .weapons
            .iter()
            .any(|a| a.id == "WID_TestRifle"));
        assert!(manifest_path.is_file());
        let sqlite = root.join("data").join("auto_update_index.sqlite");
        assert!(sqlite.is_file());
        let loaded = load_latest_from_sqlite(&sqlite).unwrap();
        assert_eq!(loaded.build_version, "46.00");
        let rows = query_sqlite_assets(&sqlite, "46.00", "cosmetics", "321").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "CID_321_TestHero");
        assert!(
            query_sqlite_assets(&sqlite, "46.00", "weapons", "rifle")
                .unwrap()
                .len()
                == 1
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn source_signature_tracks_only_game_container_changes() {
        let root = temp_dir("watchsig");
        let paks = root.join("Paks");
        fs::create_dir_all(&paks).unwrap();
        let pak = paks.join("pakchunk0-WindowsClient.pak");
        fs::write(&pak, b"first").unwrap();
        fs::write(root.join("notes.txt"), b"ignore me").unwrap();
        let dirs = vec![root.clone()];
        let first = source_signature(&dirs);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(root.join("notes.txt"), b"still ignored, different length").unwrap();
        assert_eq!(first, source_signature(&dirs));
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&pak, b"second version").unwrap();
        assert_ne!(first, source_signature(&dirs));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn api_view_drops_file_scan_cache() {
        let mut manifest = AutoUpdateManifest {
            build_version: "45.00".to_string(),
            ..Default::default()
        };
        manifest.file_cache.insert(
            "pakchunk0.pak".to_string(),
            project_r_shared::auto_update::AutoUpdateScanCacheEntry::default(),
        );
        assert!(!manifest.file_cache.is_empty());
        let view = manifest.api_view();
        assert!(view.file_cache.is_empty());
        assert!(!manifest.file_cache.is_empty());
    }

    #[test]
    fn sqlite_index_keeps_versioned_rows() {
        let dir = temp_dir("versions");
        let sqlite = dir.join("auto_update_index.sqlite");
        let mut m1 = AutoUpdateManifest {
            build_version: "44.10".to_string(),
            ..Default::default()
        };
        m1.cosmetics.push(AutoAsset {
            id: "CID_1".into(),
            name: "CID_1".into(),
            kind: "AthenaCharacter".into(),
            template_id: Some("AthenaCharacter:CID_1".into()),
            path: "a.pak".into(),
            source: "filename".into(),
        });
        persist_sqlite(&sqlite, &m1).unwrap();
        let mut m2 = AutoUpdateManifest {
            build_version: "45.00".to_string(),
            ..Default::default()
        };
        m2.cosmetics.push(AutoAsset {
            id: "CID_2".into(),
            name: "CID_2".into(),
            kind: "AthenaCharacter".into(),
            template_id: Some("AthenaCharacter:CID_2".into()),
            path: "b.pak".into(),
            source: "filename".into(),
        });
        persist_sqlite(&sqlite, &m2).unwrap();
        assert_eq!(
            query_sqlite_assets(&sqlite, "44.10", "cosmetics", "")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            query_sqlite_assets(&sqlite, "45.00", "cosmetics", "")
                .unwrap()
                .len(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
