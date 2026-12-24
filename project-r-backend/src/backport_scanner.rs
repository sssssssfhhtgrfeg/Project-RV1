#![allow(dead_code)]

//! Backported `.pak` / `.utoc` archive scanner.
//!
//! Scans ONLY `Backports/`. `CustomCosmetics/` and custom-cosmetic code are
//! explicitly out of scope and skipped. Every discovered archive is verified
//! against the currently active chapter finale build so legacy clients
//! (`v10.40`, `v18.40`, ...) never receive unsupported assets. Verified
//! bundles are tagged into the Shop / Arena / Monthly Cup / FNCS pools and can
//! be replicated to connected players by `McpLoadoutApplier`.

use crate::db::DbPool;
use crate::season_timeline::{effective_build_version, load_server_state};
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use project_r_shared::era::parse_build_version;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const BACKPORTS_DIR_NAME: &str = "Backports";
pub const CUSTOM_COSMETICS_DIR_NAME: &str = "CustomCosmetics";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackportBundle {
    pub bundle_id: String,
    pub name: String,
    pub archive_path: String,
    pub file_name: String,
    pub extension: String,
    pub template_ids: Vec<String>,
    pub chapter: u32,
    pub min_build_version: String,
    pub available_on_build: bool,
    pub verified_build_version: String,
    pub pool_tags: Vec<String>,
    pub scanned_at: String,
    #[serde(default)]
    pub unsupported_templates: Vec<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

impl BackportBundle {
    /// True when this bundle may be shown/equipped on the active build.
    pub fn usable_on_active_build(&self) -> bool {
        self.available_on_build && self.unsupported_templates.is_empty() && self.reason.is_none()
    }

    pub fn tag(&self, tag: &str) -> bool {
        self.pool_tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackportManifest {
    #[serde(default, alias = "bundle_id", alias = "id")]
    pub bundle_id: Option<String>,
    #[serde(default, alias = "displayName", alias = "title")]
    pub name: Option<String>,
    #[serde(default, alias = "template_ids", alias = "templates", alias = "items")]
    pub template_ids: Vec<String>,
    #[serde(
        default,
        alias = "min_build_version",
        alias = "minBuild",
        alias = "build"
    )]
    pub min_build_version: Option<String>,
    #[serde(default, alias = "requiredChapter", alias = "chapter")]
    pub chapter: Option<u32>,
    #[serde(default, alias = "pool_tags", alias = "pools", alias = "tags")]
    pub pool_tags: Vec<String>,
    #[serde(default, alias = "verified_builds")]
    pub verified_builds: Vec<String>,
    #[serde(default, alias = "edit_styles", alias = "styles")]
    pub edit_styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackportScanReport {
    pub root: String,
    pub active_build_version: String,
    pub active_chapter: u32,
    pub scanned: usize,
    pub available: usize,
    pub unavailable: usize,
    pub skipped_custom: usize,
    pub scanned_at: String,
    pub bundles: Vec<BackportBundle>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuildAvailability {
    pub available: bool,
    pub active_build_version: String,
    pub active_chapter: u32,
    pub min_build_version: String,
    pub required_chapter: u32,
    pub supported_templates: Vec<String>,
    pub unsupported_templates: Vec<String>,
    pub reason: Option<String>,
}

fn version_pair(raw: &str) -> Option<(u32, u32)> {
    let parsed = parse_build_version(raw)?;
    Some((parsed.major, parsed.minor))
}

fn parse_min_build(raw: &str) -> (u32, u32) {
    version_pair(raw).unwrap_or((1, 0))
}

/// Verify that a backported bundle's assets exist for the active chapter
/// build. Legacy builds never accept bundles whose minimum build, chapter, or
/// catalog templates are newer than the live build.
pub fn verify_assets_for_build(
    bundle_id: &str,
    template_ids: &[String],
    min_build_version: &str,
    required_chapter: u32,
    verified_builds: &[String],
    active_build_version: &str,
    active_chapter: u32,
) -> BuildAvailability {
    let active_chapter = active_chapter.max(1);
    let required_chapter = required_chapter.max(1);
    let min_build = parse_min_build(min_build_version);
    let mut unsupported = Vec::new();
    let mut supported = Vec::new();
    let mut reason: Option<String> = None;

    let active_pair = version_pair(active_build_version);
    let build_is_older = match active_pair {
        Some((maj, min)) => (maj, min) < min_build,
        None => false,
    };
    if build_is_older {
        reason = Some(format!(
            "active build v{} is older than bundle minBuildVersion v{}",
            active_build_version, min_build_version
        ));
    } else if active_chapter < required_chapter {
        reason = Some(format!(
            "bundle requires Chapter {required_chapter}; active chapter is {active_chapter}"
        ));
    }

    // Known catalog templates are checked against the active chapter so an
    // asset introduced in a newer chapter is never sent to a legacy build.
    let catalog: HashMap<String, u32> = known_catalog_chapters();
    let explicit_verified = verified_builds.iter().any(|b| {
        version_pair(b)
            .zip(active_pair)
            .map(|(a, b)| a == b)
            .unwrap_or_else(|| b.eq_ignore_ascii_case(active_build_version))
    });
    for tid in template_ids {
        let key = tid.to_ascii_lowercase();
        if let Some(catalog_chapter) = catalog.get(&key).copied() {
            if catalog_chapter > active_chapter && catalog_chapter > 1 {
                unsupported.push(tid.clone());
            } else {
                supported.push(tid.clone());
            }
            continue;
        }
        // Unknown/synthetic archive assets: accepted when the archive itself
        // passes the min-build/chapter gates and either the build is modern
        // (Chapter 7+ open-ended) or the manifest explicitly verified it.
        if active_chapter >= 7 || explicit_verified || bundle_id.starts_with("backport_") {
            supported.push(tid.clone());
        } else {
            unsupported.push(tid.clone());
        }
    }
    if reason.is_none() && !unsupported.is_empty() {
        reason = Some(format!(
            "{} template(s) are not present on the active build v{} (Chapter {active_chapter})",
            unsupported.len(),
            active_build_version
        ));
    }
    BuildAvailability {
        available: reason.is_none() && unsupported.is_empty(),
        active_build_version: active_build_version.to_string(),
        active_chapter,
        min_build_version: min_build_version.to_string(),
        required_chapter,
        supported_templates: supported,
        unsupported_templates: unsupported,
        reason,
    }
}

fn known_catalog_chapters() -> HashMap<String, u32> {
    let mut map = HashMap::new();
    for bundle in crate::cosmetics_sync::all_bundles() {
        for item in &bundle.items {
            map.entry(item.template_id.to_ascii_lowercase())
                .or_insert(item.chapter.max(1));
        }
        for tid in &bundle.template_ids {
            map.entry(tid.to_ascii_lowercase())
                .or_insert(bundle.chapter.max(1));
        }
    }
    map
}

fn is_custom_path(path: &Path) -> bool {
    path.components().any(|component| {
        let text = component.as_os_str().to_string_lossy().to_ascii_lowercase();
        text.contains("customcosmetic") || text.contains("custom_cosmetic")
    })
}

fn sanitize_id(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "bundle".to_string()
    } else {
        trimmed
    }
}

fn extract_chapter_from_text(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if lower[i..].starts_with("chapter") {
            let rest = &lower[i + "chapter".len()..];
            let digits: String = rest
                .trim_start_matches(['_', '-', ' ', 'v'])
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(ch) = digits.parse::<u32>() {
                if ch >= 1 {
                    return Some(ch);
                }
            }
        }
        if lower[i..].starts_with("ch")
            && (i == 0 || !bytes[i - 1].is_ascii_alphabetic())
            && i + 2 < bytes.len()
            && bytes[i + 2].is_ascii_digit()
        {
            let digits: String = lower[i + 2..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(ch) = digits.parse::<u32>() {
                if (1..=20).contains(&ch) {
                    return Some(ch);
                }
            }
        }
        i += 1;
    }
    None
}

fn extract_min_build_from_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'v' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            let rest = &lower[i + 1..];
            let mut parts = Vec::new();
            for part in rest.split(['_', '-', '.']) {
                let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
                if digits.is_empty() {
                    break;
                }
                parts.push(digits);
                if parts.len() == 2 {
                    break;
                }
            }
            if parts.len() == 2 {
                return Some(format!("{}.{}", parts[0], parts[1]));
            }
        }
    }
    None
}

fn extract_template_ids_from_text(text: &str) -> Vec<String> {
    let prefixes: [(&str, &str); 11] = [
        ("AthenaCharacter", "CID_"),
        ("AthenaBackpack", "BID_"),
        ("AthenaPickaxe", "Pickaxe_ID_"),
        ("AthenaGlider", "Glider_ID_"),
        ("AthenaDance", "EID_"),
        ("AthenaItemWrap", "Wrap_"),
        ("AthenaSpray", "SPID_"),
        ("AthenaLoadingScreen", "LSID_"),
        ("AthenaBanner", "BannerToken_"),
        ("AthenaMusicPack", "MusicPack_"),
        ("AthenaSkyDiveContrail", "Trails_ID_"),
    ];
    let mut out = Vec::new();
    for (category, prefix) in prefixes {
        let mut search_from = 0usize;
        while let Some(idx) = text[search_from..].find(prefix) {
            let start = search_from + idx;
            let rest = &text[start..];
            let token: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let tid = format!("{category}:{token}");
            if !out.iter().any(|t: &String| t.eq_ignore_ascii_case(&tid)) {
                out.push(tid);
            }
            search_from = start + token.len().max(prefix.len());
        }
    }
    out
}

fn infer_pool_tags(file_name: &str, chapter: u32) -> Vec<String> {
    let lower = file_name.to_ascii_lowercase();
    let mut tags = Vec::new();
    if lower.contains("fncs") || lower.contains("champion") {
        tags.push("fncs".to_string());
    }
    if lower.contains("cup") || lower.contains("creator") || lower.contains("tournament") {
        tags.push("cup".to_string());
        tags.push("creator_cup".to_string());
    }
    if lower.contains("arena") || lower.contains("ranked") || lower.contains("habanero") {
        tags.push("arena".to_string());
        tags.push("ranked".to_string());
    }
    if lower.contains("shop") || lower.contains("store") || lower.contains("bundle") {
        tags.push("shop".to_string());
    }
    if tags.is_empty() {
        tags.push("shop".to_string());
        if chapter >= 1 {
            tags.push("cup".to_string());
        }
    }
    tags.sort();
    tags.dedup();
    tags
}

fn sidecar_paths(archive: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut json = archive.to_path_buf();
    json.set_extension("json");
    out.push(json);
    if let Some(stem) = archive.file_stem().and_then(|s| s.to_str()) {
        if let Some(parent) = archive.parent() {
            out.push(parent.join(format!("{stem}.manifest.json")));
            out.push(parent.join(format!("{stem}.backport.json")));
        }
    }
    out
}

fn load_sidecar(archive: &Path) -> Option<BackportManifest> {
    for path in sidecar_paths(archive) {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<BackportManifest>(&text) {
                return Some(manifest);
            }
        }
    }
    None
}

fn relative_archive_path(root: &Path, archive: &Path) -> String {
    archive
        .strip_prefix(root)
        .unwrap_or(archive)
        .to_string_lossy()
        .replace('\\', "/")
}

fn build_bundle_from_file(
    root: &Path,
    archive: &Path,
    active_build: &str,
    active_chapter: u32,
    now: DateTime<Utc>,
) -> Option<BackportBundle> {
    let extension = archive
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if extension != "pak" && extension != "utoc" {
        return None;
    }
    let file_name = archive.file_name()?.to_string_lossy().to_string();
    let stem = archive
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("backport_bundle");
    let manifest = load_sidecar(archive).unwrap_or_default();
    let rel_path = relative_archive_path(root, archive);

    let inferred_chapter =
        extract_chapter_from_text(&format!("{file_name} {rel_path}")).unwrap_or(1);
    let chapter = manifest.chapter.unwrap_or(inferred_chapter).max(1);
    let min_build_version = manifest
        .min_build_version
        .clone()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| extract_min_build_from_text(&format!("{file_name} {rel_path}")))
        .unwrap_or_else(|| "10.40".to_string());
    let mut template_ids = manifest.template_ids.clone();
    for tid in &mut template_ids {
        *tid = tid.trim().to_string();
    }
    template_ids.retain(|t| !t.is_empty());
    if template_ids.is_empty() {
        template_ids = extract_template_ids_from_text(&format!("{file_name} {rel_path}"));
    }
    if template_ids.is_empty() {
        template_ids.push(format!(
            "AthenaCharacter:CID_Backport_{}",
            sanitize_id(stem)
        ));
    }
    let bundle_id = manifest
        .bundle_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("backport_{}", sanitize_id(&rel_path)));
    let name = manifest
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            stem.replace(['_', '-'], " ")
                .split_whitespace()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        });
    let mut pool_tags = manifest.pool_tags.clone();
    if pool_tags.is_empty() {
        pool_tags = infer_pool_tags(&file_name, chapter);
    } else {
        pool_tags = pool_tags
            .into_iter()
            .map(|t| t.trim().to_ascii_lowercase().replace('-', "_"))
            .filter(|t| !t.is_empty())
            .collect();
        pool_tags.sort();
        pool_tags.dedup();
    }

    let mut availability = verify_assets_for_build(
        &bundle_id,
        &template_ids,
        &min_build_version,
        chapter,
        &manifest.verified_builds,
        active_build,
        active_chapter,
    );
    // Empty or unreadable archives can never be verified for any build.
    if let Ok(meta) = fs::metadata(archive) {
        if meta.len() == 0 {
            availability.available = false;
            availability.reason = Some("empty archive".to_string());
        }
    } else {
        availability.available = false;
        availability.reason = Some("archive is unreadable".to_string());
    }

    Some(BackportBundle {
        bundle_id,
        name,
        archive_path: rel_path,
        file_name,
        extension,
        template_ids,
        chapter,
        min_build_version,
        available_on_build: availability.available,
        verified_build_version: active_build.to_string(),
        pool_tags,
        scanned_at: now.to_rfc3339(),
        unsupported_templates: availability.unsupported_templates,
        reason: availability.reason,
    })
}

#[allow(clippy::only_used_in_recursion)]
fn walk_archives(
    root: &Path,
    dir: &Path,
    skipped_custom: &mut usize,
    out: &mut Vec<(PathBuf, DateTime<Utc>)>,
) -> Result<(), String> {
    if is_custom_path(dir) {
        *skipped_custom += 1;
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read entry in {}: {e}", dir.display()))?;
        let path = entry.path();
        if is_custom_path(&path) {
            *skipped_custom += 1;
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|e| format!("file type {}: {e}", path.display()))?;
        if file_type.is_dir() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    n.eq_ignore_ascii_case(CUSTOM_COSMETICS_DIR_NAME)
                        || n.to_ascii_lowercase().starts_with("custom")
                })
                .unwrap_or(false)
            {
                *skipped_custom += 1;
                continue;
            }
            walk_archives(root, &path, skipped_custom, out)?;
        } else if file_type.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "pak" || ext == "utoc" {
                out.push((path, Utc::now()));
            }
        }
    }
    Ok(())
}

fn upsert_bundle(db: &DbPool, bundle: &BackportBundle) -> Result<(), String> {
    let templates =
        serde_json::to_string(&bundle.template_ids).unwrap_or_else(|_| "[]".to_string());
    let tags = serde_json::to_string(&bundle.pool_tags).unwrap_or_else(|_| "[]".to_string());
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO backport_bundles (bundle_id, name, archive_path, file_name, extension, \
             template_ids_json, chapter, min_build_version, available_on_build, \
             verified_build_version, pool_tags_json, scanned_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
             ON CONFLICT(bundle_id) DO UPDATE SET name = excluded.name, \
             archive_path = excluded.archive_path, file_name = excluded.file_name, \
             extension = excluded.extension, template_ids_json = excluded.template_ids_json, \
             chapter = excluded.chapter, min_build_version = excluded.min_build_version, \
             available_on_build = excluded.available_on_build, \
             verified_build_version = excluded.verified_build_version, \
             pool_tags_json = excluded.pool_tags_json, scanned_at = excluded.scanned_at",
            params![
                bundle.bundle_id,
                bundle.name,
                bundle.archive_path,
                bundle.file_name,
                bundle.extension,
                templates,
                bundle.chapter as i64,
                bundle.min_build_version,
                i64::from(bundle.available_on_build),
                bundle.verified_build_version,
                tags,
                bundle.scanned_at,
            ],
        )
        .map_err(|e| format!("backport upsert failed: {e}"))?;
        Ok(())
    })
}

/// Scan a `Backports/` directory tree and persist verified bundles. Never
/// descends into `CustomCosmetics/` or any `custom*` directory/file.
pub fn scan_backports(
    root: &Path,
    db: &DbPool,
    active_build: &str,
    active_chapter: u32,
    now: DateTime<Utc>,
) -> Result<BackportScanReport, String> {
    if is_custom_path(root)
        || root
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("custom")
    {
        return Err(
            "CustomCosmetics is cut and is never scanned; scan the Backports/ folder only."
                .to_string(),
        );
    }
    let mut skipped_custom = 0usize;
    let mut files = Vec::new();
    if root.is_dir() {
        walk_archives(root, root, &mut skipped_custom, &mut files)?;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut bundles = Vec::new();
    for (path, _) in &files {
        if let Some(bundle) = build_bundle_from_file(root, path, active_build, active_chapter, now)
        {
            upsert_bundle(db, &bundle)?;
            bundles.push(bundle);
        }
    }
    let available = bundles.iter().filter(|b| b.available_on_build).count();
    let unavailable = bundles.len().saturating_sub(available);
    Ok(BackportScanReport {
        root: root.to_string_lossy().to_string(),
        active_build_version: active_build.to_string(),
        active_chapter: active_chapter.max(1),
        scanned: bundles.len(),
        available,
        unavailable,
        skipped_custom,
        scanned_at: now.to_rfc3339(),
        bundles,
    })
}

fn row_to_bundle(row: &rusqlite::Row<'_>) -> rusqlite::Result<BackportBundle> {
    let templates_raw: String = row.get(5)?;
    let tags_raw: String = row.get(10)?;
    Ok(BackportBundle {
        bundle_id: row.get(0)?,
        name: row.get(1)?,
        archive_path: row.get(2)?,
        file_name: row.get(3)?,
        extension: row.get(4)?,
        template_ids: serde_json::from_str(&templates_raw).unwrap_or_default(),
        chapter: row.get::<_, i64>(6)? as u32,
        min_build_version: row.get(7)?,
        available_on_build: row.get::<_, i64>(8)? != 0,
        verified_build_version: row.get(9)?,
        pool_tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
        scanned_at: row.get(11)?,
        unsupported_templates: Vec::new(),
        reason: None,
    })
}

/// Load all persisted backport bundles and re-verify each one against the
/// currently active build (`server_state`).
pub fn load_backports(db: &DbPool) -> Result<Vec<BackportBundle>, String> {
    let (active_build, active_chapter) = active_build_and_chapter(db);
    let mut rows: Vec<BackportBundle> = db.with_read(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT bundle_id, name, archive_path, file_name, extension, template_ids_json, \
                 chapter, min_build_version, available_on_build, verified_build_version, \
                 pool_tags_json, scanned_at FROM backport_bundles ORDER BY bundle_id ASC",
            )
            .map_err(|e| format!("backport list prepare failed: {e}"))?;
        let mapped = stmt
            .query_map([], row_to_bundle)
            .map_err(|e| format!("backport list query failed: {e}"))?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row.map_err(|e| format!("backport row failed: {e}"))?);
        }
        Ok(out)
    })?;
    for bundle in &mut rows {
        if is_custom_path(Path::new(&bundle.archive_path)) {
            bundle.available_on_build = false;
            bundle.reason = Some("custom cosmetics are cut".to_string());
            continue;
        }
        let availability = verify_assets_for_build(
            &bundle.bundle_id,
            &bundle.template_ids,
            &bundle.min_build_version,
            bundle.chapter,
            &[],
            &active_build,
            active_chapter,
        );
        bundle.available_on_build = availability.available;
        bundle.verified_build_version = active_build.clone();
        bundle.unsupported_templates = availability.unsupported_templates;
        bundle.reason = availability.reason;
    }
    Ok(rows)
}

/// Only bundles verified for the active chapter build, ready for Shop / Arena
/// / Monthly Cup / FNCS pools and `McpLoadoutApplier`.
pub fn pool_bundles(db: &DbPool) -> Vec<BackportBundle> {
    load_backports(db)
        .unwrap_or_default()
        .into_iter()
        .filter(|bundle| bundle.usable_on_active_build())
        .collect()
}

/// Loadout-ready templates for the active build (used by `McpLoadoutApplier`
/// replication so connected players never receive unsupported assets).
pub fn active_loadout_templates(db: &DbPool) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for bundle in pool_bundles(db) {
        for tid in bundle.template_ids {
            if seen.insert(tid.to_ascii_lowercase()) {
                out.push(tid);
            }
        }
    }
    out
}

pub fn active_build_and_chapter(db: &DbPool) -> (String, u32) {
    match load_server_state(db) {
        Ok(state) => (effective_build_version(&state), state.active_chapter.max(1)),
        Err(_) => ("10.40".to_string(), 1),
    }
}

fn default_backports_root() -> PathBuf {
    if let Ok(dir) = std::env::var("PROJECTR_BACKPORTS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(BACKPORTS_DIR_NAME))
        .unwrap_or(false)
    {
        return cwd;
    }
    let direct = cwd.join(BACKPORTS_DIR_NAME);
    if direct.is_dir() {
        return direct;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join(BACKPORTS_DIR_NAME);
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    for candidate in [
        cwd.join("../Backports"),
        cwd.join("../../Backports"),
        cwd.join("dist/Backports"),
    ] {
        if candidate.is_dir() {
            return candidate;
        }
    }
    direct
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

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

async fn http_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let now = Utc::now();
    let db = state.store.db();
    let active = query
        .get("active")
        .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no"))
        .unwrap_or(false);
    let bundles = if active {
        pool_bundles(db)
    } else {
        load_backports(db).unwrap_or_default()
    };
    let (build, chapter) = active_build_and_chapter(db);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "activeBuildVersion": build,
            "activeChapter": chapter,
            "activeOnly": active,
            "count": bundles.len(),
            "bundles": bundles,
            "poolTemplates": active_loadout_templates(db),
            "customCosmeticsEnabled": false,
            "checkedAt": now.to_rfc3339(),
        })),
    )
        .into_response()
}

async fn http_scan(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = require_admin(&state, &headers) {
        return resp;
    }
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    let root = payload
        .get("root")
        .or_else(|| payload.get("dir"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_backports_root);
    let (build, chapter) = active_build_and_chapter(state.store.db());
    let now = Utc::now();
    match scan_backports(&root, state.store.db(), &build, chapter, now) {
        Ok(report) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "customCosmeticsEnabled": false, "report": report })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/projectr/backports", get(http_list))
        .route("/api/projectr/backports/scan", post(http_scan))
        .route("/api/projectr/backports/pool", get(http_list))
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProjectRConfig;

    fn temp_setup() -> (Arc<crate::db::VaultStore>, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_backport_test_{}",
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
    fn scan_verifies_per_build_and_skips_custom_cosmetics() {
        let (store, dir) = temp_setup();
        let db = store.db();
        let root = dir.join("Backports");
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::create_dir_all(root.join("CustomCosmetics")).unwrap();
        fs::write(
            root.join("CustomCosmetics").join("MyCustomSkin.pak"),
            b"custom",
        )
        .unwrap();
        fs::write(root.join("nested").join("Galaxy_Chapter5.pak"), b"x").unwrap();
        fs::write(
            root.join("nested").join("Galaxy_Chapter5.json"),
            br#"{
            "bundleId": "backport_galaxy_ch5",
            "name": "Galaxy Chapter 5 Backport",
            "minBuildVersion": "26.30",
            "chapter": 5,
            "poolTags": ["cup", "shop"]
        }"#,
        )
        .unwrap();
        fs::write(root.join("Chapter7_FNCS.utoc"), b"x").unwrap();
        fs::write(
            root.join("Chapter7_FNCS.json"),
            br#"{
            "bundleId": "backport_fncs_ch7",
            "name": "FNCS Chapter 7 Backport",
            "minBuildVersion": "43.11",
            "chapter": 7,
            "poolTags": ["fncs"]
        }"#,
        )
        .unwrap();

        // Active build is legacy Chapter 1 v10.40: all newer bundles verified
        // unavailable so legacy clients never crash on unsupported assets.
        let now = Utc::now();
        let report = scan_backports(&root, db, "10.40", 1, now).unwrap();
        assert_eq!(report.scanned, 2);
        assert_eq!(report.skipped_custom, 1);
        assert_eq!(report.available, 0);
        assert_eq!(report.unavailable, 2);
        assert!(report.bundles.iter().all(|b| !b.available_on_build));
        let ch5 = report
            .bundles
            .iter()
            .find(|b| b.bundle_id == "backport_galaxy_ch5")
            .unwrap();
        assert_eq!(ch5.chapter, 5);
        assert_eq!(
            ch5.template_ids,
            vec!["AthenaCharacter:CID_Backport_galaxy_chapter5"]
        );
        assert!(ch5.pool_tags.contains(&"cup".to_string()));
        assert!(ch5.pool_tags.contains(&"shop".to_string()));
        assert!(pool_bundles(db).is_empty());

        // Same archives verified while the live chapter is Chapter 5 (v31.40):
        // only Galaxy becomes available; Chapter 7 FNCS stays unavailable.
        crate::season_timeline::set_optional_toggle(db, false, Some("CH5")).unwrap();
        let (build5, chapter5) = active_build_and_chapter(db);
        assert_eq!(build5, "31.40");
        let report5 = scan_backports(&root, db, &build5, chapter5, now).unwrap();
        assert_eq!(report5.available, 1);
        assert_eq!(report5.unavailable, 1);
        let active = pool_bundles(db);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].bundle_id, "backport_galaxy_ch5");
        assert_eq!(active[0].verified_build_version, "31.40");

        // Chapter 7+ open-ended build v45.00 verifies both.
        crate::season_timeline::set_optional_toggle(db, false, Some("CH7+")).unwrap();
        crate::season_timeline::set_open_ended_build(db, "45.00").unwrap();
        let (build7, chapter7) = active_build_and_chapter(db);
        assert_eq!(build7, "45.00");
        let report7 = scan_backports(&root, db, &build7, chapter7, now).unwrap();
        assert_eq!(report7.available, 2);
        assert_eq!(pool_bundles(db).len(), 2);
        assert!(active_loadout_templates(db).len() >= 2);

        // Scanning CustomCosmetics directly is refused.
        assert!(scan_backports(&root.join("CustomCosmetics"), db, "45.00", chapter7, now).is_err());
        // Refresh against the live CH1 state invalidates newer backports.
        crate::season_timeline::set_optional_toggle(db, false, Some("CH1")).unwrap();
        assert!(pool_bundles(db).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pure_verification_checks_build_chapter_and_known_templates() {
        let ok = verify_assets_for_build("backport_test", &[], "26.30", 5, &[], "26.30", 5);
        assert!(ok.available);
        let old_build = verify_assets_for_build("backport_test", &[], "26.30", 5, &[], "10.40", 5);
        assert!(!old_build.available);
        assert!(old_build.reason.unwrap().contains("26.30"));
        let old_chapter =
            verify_assets_for_build("backport_test", &[], "10.40", 5, &[], "18.40", 2);
        assert!(!old_chapter.available);
        let known_new = verify_assets_for_build(
            "backport_test",
            &["AthenaCharacter:CID_A_365_Athena_Commando_F_FNCS_Blue".to_string()],
            "10.40",
            1,
            &[],
            "10.40",
            1,
        );
        assert!(!known_new.available);
        assert!(!known_new.unsupported_templates.is_empty());
        assert!(
            verify_assets_for_build(
                "backport_test",
                &["AthenaCharacter:CID_Backport_Test".to_string()],
                "10.40",
                1,
                &[],
                "10.40",
                1
            )
            .available
        );
    }
}
