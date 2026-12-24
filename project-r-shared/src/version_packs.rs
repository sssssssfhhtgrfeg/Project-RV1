//! Version packs: one data file per supported build (OT1 – v44.10).
//!
//! A version pack describes what the launcher, backend and game server should
//! use for one Fortnite build: playlists, feature flags, engine label, season
//! number and the offline launch arguments for the mobile patch scripts.
//!
//! Built-in packs are generated from `supported_season_presets()`. A directory
//! (default `version-packs/`, override with `PROJECTR_VERSION_PACKS_DIR`) can
//! hold JSON files that override a built-in pack or add a new build. Adding a
//! pack is the "new season" path: add `<version>.json`, run the tests, ship.

use crate::{
    fortnite_offline_arguments, is_ot_build_version, is_supported_build_version, parse_major_minor,
    supported_season_presets, SeasonPreset, UeGeneration,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const PACK_SCHEMA_VERSION: u32 = 1;
/// Version-pack feed used by auto-sync when `PROJECTR_PACK_SYNC_URL` is unset.
pub const DEFAULT_PACK_FEED_URL: &str =
    "https://raw.githubusercontent.com/sssssssfhhtgrfeg/Project-RV1/main/version-packs";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VersionPackFeatures {
    pub locker_v4: bool,
    pub iostore: bool,
    pub creative_v2: bool,
    pub mobile_bridge: bool,
    pub shop_ai: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VersionPack {
    pub schema: u32,
    pub version: String,
    pub season_num: u32,
    pub label: String,
    pub engine_label: String,
    pub ue_generation: UeGeneration,
    pub default_playlist: String,
    pub playlists: Vec<String>,
    pub features: VersionPackFeatures,
    pub offline_args: String,
    #[serde(default)]
    pub notes: String,
}

/// Result of resolving a requested build version to a version pack.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PackResolution {
    pub requested_version: String,
    pub pack: VersionPack,
    pub exact: bool,
    pub fallback: bool,
    pub supported: bool,
    pub source: String,
    /// True when this pack was synthesized on demand for an unseen build.
    #[serde(default)]
    pub auto_generated: bool,
}

/// Canonical form used to match pack files to client versions:
/// `OT1` stays `OT1`, `v44.10` / `44.10` become `44.10`.
pub fn normalize_pack_version(version: &str) -> String {
    let raw = version.trim();
    if raw.len() >= 2 && raw[..2].eq_ignore_ascii_case("ot") {
        return raw.to_ascii_uppercase().replace(' ', "");
    }
    raw.trim_start_matches('v')
        .trim_start_matches('V')
        .trim()
        .to_string()
}

fn version_rank(version: &str) -> u32 {
    if version.len() >= 2 && version[..2].eq_ignore_ascii_case("ot") {
        // OT builds sort below every numbered build.
        let rest = version[2..].trim_start_matches(['-', '_', ' ']);
        let major = rest
            .split('.')
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        return major.min(99);
    }
    let (major, minor) = parse_major_minor(version);
    major * 100 + minor.min(99)
}

fn playlists_for(preset: &SeasonPreset) -> Vec<String> {
    let (major, _) = parse_major_minor(&preset.version);
    let mut playlists = vec![preset.default_playlist.clone()];
    for extra in ["Playlist_DefaultDuo", "Playlist_DefaultSquad"] {
        if !playlists.iter().any(|p| p == extra) {
            playlists.push(extra.to_string());
        }
    }
    if major >= 7 && !playlists.iter().any(|p| p == "Playlist_PlaygroundV2") {
        playlists.push("Playlist_PlaygroundV2".to_string());
    }
    if major >= 7 && !playlists.iter().any(|p| p == "Playlist_Creative_PlayOnly") {
        playlists.push("Playlist_Creative_PlayOnly".to_string());
    }
    playlists
}

fn pack_from_preset(preset: &SeasonPreset) -> VersionPack {
    let version = normalize_pack_version(&preset.version);
    let (major, _) = parse_major_minor(&version);
    VersionPack {
        schema: PACK_SCHEMA_VERSION,
        season_num: preset.season_num,
        label: preset.label.clone(),
        engine_label: preset.engine_label.clone(),
        ue_generation: preset.ue_generation,
        default_playlist: preset.default_playlist.clone(),
        playlists: playlists_for(preset),
        features: VersionPackFeatures {
            locker_v4: preset.uses_locker_v4,
            iostore: preset.uses_iostore,
            creative_v2: major >= 7,
            mobile_bridge: true,
            shop_ai: true,
        },
        offline_args: fortnite_offline_arguments(&version),
        notes: String::new(),
        version,
    }
}

/// Built-in packs, one per supported season preset (24 builds: OT1 – v44.10).
pub fn builtin_version_packs() -> Vec<VersionPack> {
    supported_season_presets()
        .iter()
        .map(pack_from_preset)
        .collect()
}

/// Check that a pack is complete and safe to use.
pub fn validate_version_pack(pack: &VersionPack) -> Result<(), String> {
    if pack.schema != PACK_SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema {} (expected {PACK_SCHEMA_VERSION})",
            pack.schema
        ));
    }
    if pack.version.trim().is_empty() {
        return Err("version is empty".to_string());
    }
    if pack.default_playlist.trim().is_empty() {
        return Err("defaultPlaylist is empty".to_string());
    }
    if pack.playlists.is_empty() {
        return Err("playlists is empty".to_string());
    }
    if !pack.playlists.iter().any(|p| p == &pack.default_playlist) {
        return Err("defaultPlaylist must also be listed in playlists".to_string());
    }
    if pack.season_num == 0 && pack.ue_generation != UeGeneration::Ue4Legacy {
        return Err("seasonNum must be greater than 0".to_string());
    }
    Ok(())
}

/// Load every `*.json` file in `dir` (files starting with `_` are templates and
/// are skipped). Returns the valid packs plus one message per rejected file.
pub fn load_packs_dir(dir: &Path) -> (Vec<VersionPack>, Vec<String>) {
    let mut packs = Vec::new();
    let mut errors = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            errors.push(format!("cannot read {}: {err}", dir.display()));
            return (packs, errors);
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
        })
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with('_') || n.eq_ignore_ascii_case("index.json"))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) => {
                errors.push(format!("{name}: cannot read file: {err}"));
                continue;
            }
        };
        match serde_json::from_str::<VersionPack>(&raw) {
            Ok(mut pack) => {
                pack.version = normalize_pack_version(&pack.version);
                match validate_version_pack(&pack) {
                    Ok(()) => packs.push(pack),
                    Err(err) => errors.push(format!("{name}: {err}")),
                }
            }
            Err(err) => errors.push(format!("{name}: invalid JSON: {err}")),
        }
    }
    (packs, errors)
}

/// `PROJECTR_VERSION_PACKS_DIR`, or `./version-packs` when that folder exists.
pub fn default_version_packs_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("PROJECTR_VERSION_PACKS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let local = PathBuf::from("version-packs");
    if local.is_dir() {
        Some(local)
    } else {
        None
    }
}

/// Resolve `version` to a pack. Directory packs override built-in packs with
/// the same version. If no exact pack exists, the nearest built-in/config pack
/// is returned with `exact = false` and `fallback = true`.
pub fn resolve_version_pack(dir: Option<&Path>, version: &str) -> Result<PackResolution, String> {
    let requested = normalize_pack_version(version);
    if requested.is_empty() {
        return Err("version is empty".to_string());
    }
    let supported = is_supported_build_version(&requested);
    let mut from_dir = Vec::new();
    if let Some(dir) = dir {
        if dir.is_dir() {
            let (packs, _errors) = load_packs_dir(dir);
            from_dir = packs;
        }
    }
    let dir_match = from_dir
        .iter()
        .find(|p| p.version.eq_ignore_ascii_case(&requested));
    if let Some(pack) = dir_match {
        return Ok(PackResolution {
            requested_version: requested,
            pack: pack.clone(),
            exact: true,
            fallback: false,
            supported,
            source: "directory".to_string(),
            auto_generated: false,
        });
    }
    let builtin = builtin_version_packs();
    if let Some(pack) = builtin
        .iter()
        .find(|p| p.version.eq_ignore_ascii_case(&requested))
    {
        return Ok(PackResolution {
            requested_version: requested,
            pack: pack.clone(),
            exact: true,
            fallback: false,
            supported,
            source: "builtin".to_string(),
            auto_generated: false,
        });
    }
    // Nearest pack by numeric build rank: prefer the closest lower or equal
    // pack, otherwise the closest higher pack.
    let wanted_rank = version_rank(&requested);
    let mut pool: Vec<(&VersionPack, &str)> = from_dir
        .iter()
        .map(|p| (p, "directory"))
        .chain(builtin.iter().map(|p| (p, "builtin")))
        .collect();
    if pool.is_empty() {
        return Err("no version packs are available".to_string());
    }
    pool.sort_by_key(|(p, source)| {
        let rank = version_rank(&p.version);
        let lower = if rank <= wanted_rank { 0u8 } else { 1u8 };
        let distance = rank.abs_diff(wanted_rank);
        // Directory packs win ties over built-ins.
        let source_rank = if *source == "directory" { 0u8 } else { 1u8 };
        (lower, distance, source_rank)
    });
    let (pack, source) = pool[0];
    Ok(PackResolution {
        requested_version: requested,
        pack: pack.clone(),
        exact: false,
        fallback: true,
        supported,
        source: source.to_string(),
        auto_generated: false,
    })
}

/// Convenience wrapper using [`default_version_packs_dir`].
pub fn resolve_version_pack_from_env(version: &str) -> Result<PackResolution, String> {
    let dir = default_version_packs_dir();
    resolve_version_pack(dir.as_deref(), version)
}

/// True unless `PROJECTR_AUTO_PACKS` is set to a clear "off" value.
pub fn auto_packs_enabled() -> bool {
    !matches!(
        std::env::var("PROJECTR_AUTO_PACKS")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref(),
        Some("0") | Some("false") | Some("off") | Some("no")
    )
}

/// Folder for auto-generated packs and packs pulled from the feed.
/// `PROJECTR_AUTO_PACKS_DIR`, else `./ProjectR_Data/version-packs`.
pub fn auto_packs_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("PROJECTR_AUTO_PACKS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from("ProjectR_Data").join("version-packs")
}

/// Normalize any version that can get a pack to canonical form:
/// `OT1`..`OT15` stay upper-case; numeric builds use two minor digits
/// (`45` → `45.00`, `46.2` → `46.02`). Returns `None` for values that are not
/// build versions.
pub fn auto_pack_version(version: &str) -> Option<String> {
    let raw = version.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.len() >= 2 && raw[..2].eq_ignore_ascii_case("ot") {
        return if is_ot_build_version(raw) {
            Some(normalize_pack_version(raw))
        } else {
            None
        };
    }
    let cleaned = raw.trim_start_matches('v').trim_start_matches('V');
    let mut parts = cleaned.split('.');
    let major_s = parts.next()?;
    if major_s.is_empty() || !major_s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let major: u32 = major_s.parse().ok()?;
    if major > 999 {
        return None;
    }
    let minor = match parts.next() {
        Some(m) => {
            if m.is_empty() || !m.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let val: u32 = m.parse().ok()?;
            if val > 99 {
                return None;
            }
            val
        }
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(format!("{major}.{minor:02}"))
}

fn playlists_with_default(default_playlist: &str, version: &str) -> Vec<String> {
    let (major, _) = parse_major_minor(version);
    let mut playlists = vec![default_playlist.to_string()];
    for extra in ["Playlist_DefaultDuo", "Playlist_DefaultSquad"] {
        if !playlists.iter().any(|p| p == extra) {
            playlists.push(extra.to_string());
        }
    }
    if major >= 7 {
        for extra in ["Playlist_PlaygroundV2", "Playlist_Creative_PlayOnly"] {
            if !playlists.iter().any(|p| p == extra) {
                playlists.push(extra.to_string());
            }
        }
    }
    playlists
}

/// Build a complete pack for any valid build version that has no curated pack
/// yet (for example a new season such as `45.00`). Feature flags, engine label
/// and the default playlist come from the nearest lower curated preset.
/// The result is honest about its status: the label says "auto pack" and the
/// notes say it was not tested on real hardware.
pub fn synth_version_pack(version: &str) -> Option<VersionPack> {
    let version = auto_pack_version(version)?;
    let is_ot = version.starts_with("OT");
    let (major, _) = parse_major_minor(&version);
    let wanted_rank = version_rank(&version);

    // Nearest lower preset (by build rank) gives engine label, generation,
    // default playlist and locker/store flags. Future builds inherit from the
    // newest preset they are above.
    let mut nearest: Option<(u32, SeasonPreset)> = None;
    for preset in supported_season_presets() {
        let preset_version = normalize_pack_version(&preset.version);
        let rank = version_rank(&preset_version);
        if rank <= wanted_rank && nearest.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
            nearest = Some((rank, preset));
        }
    }

    let (engine_label, ue_generation, default_playlist, locker_v4, iostore) = match nearest {
        Some((_, preset)) => (
            preset.engine_label.clone(),
            preset.ue_generation,
            preset.default_playlist.clone(),
            preset.uses_locker_v4,
            preset.uses_iostore,
        ),
        None => match major {
            0..=11 => (
                "UE 4.24".to_string(),
                UeGeneration::Ue4Legacy,
                "Playlist_DefaultSolo".to_string(),
                false,
                false,
            ),
            12..=18 => (
                "UE 4.27".to_string(),
                UeGeneration::Ue4Late,
                "Playlist_DefaultSolo".to_string(),
                false,
                false,
            ),
            19..=27 => (
                "UE 5.3".to_string(),
                UeGeneration::Ue5Early,
                "Playlist_DefaultSolo".to_string(),
                true,
                true,
            ),
            28..=32 => (
                "UE 5.4".to_string(),
                UeGeneration::Ue5Four,
                "Playlist_DefaultSolo".to_string(),
                true,
                true,
            ),
            33..=43 => (
                "UE 5.5".to_string(),
                UeGeneration::Ue5Current,
                "Playlist_DefaultSolo".to_string(),
                true,
                true,
            ),
            _ => (
                "UE 5.6".to_string(),
                UeGeneration::Ue5Current,
                "Playlist_DefaultSolo".to_string(),
                true,
                true,
            ),
        },
    };

    let season_num = if is_ot { 0 } else { major };
    let label = if is_ot {
        format!("{} — auto pack (not tested)", version)
    } else {
        format!("Season {season_num} (v{version}) — auto pack (not tested)")
    };
    let pack = VersionPack {
        schema: PACK_SCHEMA_VERSION,
        version: version.clone(),
        season_num,
        label,
        engine_label,
        ue_generation,
        default_playlist: default_playlist.clone(),
        playlists: playlists_with_default(&default_playlist, &version),
        features: VersionPackFeatures {
            locker_v4,
            iostore,
            creative_v2: major >= 7,
            mobile_bridge: true,
            shop_ai: true,
        },
        offline_args: fortnite_offline_arguments(&version),
        notes: "Auto-generated when this build was first seen. Not tested on real hardware. Add a reviewed pack in version-packs/ to replace it.".to_string(),
    };
    validate_version_pack(&pack).ok()?;
    Some(pack)
}

/// Resolve a build to a pack without touching the disk and without creating
/// anything. Exact packs win; otherwise an auto pack is described; otherwise
/// the nearest lower pack is returned as a fallback.
pub fn preview_version_pack(
    primary_dir: Option<&Path>,
    version: &str,
    allow_auto: bool,
) -> Result<PackResolution, String> {
    let resolved = resolve_version_pack(primary_dir, version)?;
    if resolved.exact {
        return Ok(resolved);
    }
    if allow_auto {
        if let Some(pack) = synth_version_pack(version) {
            let requested = pack.version.clone();
            return Ok(PackResolution {
                requested_version: requested,
                pack,
                exact: true,
                fallback: false,
                supported: false,
                source: "auto".to_string(),
                auto_generated: true,
            });
        }
    }
    Ok(resolved)
}

/// Resolve a build to a pack, creating and saving an auto pack when needed.
///
/// Search order: exact pack in `primary_dir`, exact pack in `auto_dir`, exact
/// built-in pack. If none match and auto packs are enabled, a pack is
/// synthesized and saved (primary folder first, then `auto_dir`).
pub fn ensure_version_pack_with(
    version: &str,
    primary_dir: Option<&Path>,
    auto_dir: &Path,
    allow_auto: bool,
) -> Result<PackResolution, String> {
    let requested = auto_pack_version(version).unwrap_or_else(|| normalize_pack_version(version));
    if requested.is_empty() {
        return Err("version is empty".to_string());
    }
    let official = is_supported_build_version(&requested);

    let exact_in = |packs: Vec<VersionPack>, source: &str| -> Option<PackResolution> {
        packs
            .into_iter()
            .find(|p| p.version.eq_ignore_ascii_case(&requested))
            .map(|pack| PackResolution {
                requested_version: requested.clone(),
                pack,
                exact: true,
                fallback: false,
                supported: official,
                source: source.to_string(),
                auto_generated: false,
            })
    };

    if let Some(dir) = primary_dir {
        if dir.is_dir() {
            let (packs, _) = load_packs_dir(dir);
            if let Some(hit) = exact_in(packs, "directory") {
                return Ok(hit);
            }
        }
    }
    if auto_dir.is_dir() {
        let (packs, _) = load_packs_dir(auto_dir);
        if let Some(hit) = exact_in(packs, "auto") {
            return Ok(hit);
        }
    }
    if let Some(hit) = exact_in(builtin_version_packs(), "builtin") {
        return Ok(hit);
    }

    if allow_auto {
        if let Some(pack) = synth_version_pack(&requested) {
            let file_name = format!("{}.json", pack.version);
            let body = serde_json::to_string_pretty(&pack).ok().map(|mut s| {
                s.push('\n');
                s
            });
            if let Some(body) = body {
                // Auto packs always go to the auto folder so the curated
                // `version-packs/` folder stays clean for reviewed packs.
                if fs::create_dir_all(auto_dir).is_ok() {
                    let _ = fs::write(auto_dir.join(&file_name), &body);
                }
            }
            let requested_version = pack.version.clone();
            return Ok(PackResolution {
                requested_version,
                pack,
                exact: true,
                fallback: false,
                supported: official || allow_auto,
                source: "auto".to_string(),
                auto_generated: true,
            });
        }
    }
    if auto_pack_version(&requested).is_none() && !official {
        return Err(format!("'{version}' is not a supported build version"));
    }
    resolve_version_pack(primary_dir, &requested)
}

/// Resolve a build using the environment (`PROJECTR_VERSION_PACKS_DIR` /
/// `./version-packs`, `PROJECTR_AUTO_PACKS_DIR` / `./ProjectR_Data/version-packs`
/// and `PROJECTR_AUTO_PACKS`). Creates an auto pack for unseen builds.
pub fn ensure_version_pack(version: &str) -> Result<PackResolution, String> {
    let primary = default_version_packs_dir();
    let auto = auto_packs_dir();
    ensure_version_pack_with(version, primary.as_deref(), &auto, auto_packs_enabled())
}

/// Summary for `/api/projectr/versions`: resolved pack for `version` plus the
/// list of available packs and any directory errors.
pub fn versions_catalog(dir: Option<&Path>, active_version: &str) -> serde_json::Value {
    let builtin = builtin_version_packs();
    let (dir_packs, errors) = match dir {
        Some(dir) if dir.is_dir() => load_packs_dir(dir),
        _ => (Vec::new(), Vec::new()),
    };
    let auto_dir = auto_packs_dir();
    let (auto_packs, auto_errors) = if auto_dir.is_dir() {
        load_packs_dir(&auto_dir)
    } else {
        (Vec::new(), Vec::new())
    };
    let mut versions: Vec<String> = Vec::new();
    for pack in dir_packs
        .iter()
        .chain(auto_packs.iter())
        .chain(builtin.iter())
    {
        if !versions
            .iter()
            .any(|v| v.eq_ignore_ascii_case(&pack.version))
        {
            versions.push(pack.version.clone());
        }
    }
    let auto_enabled = auto_packs_enabled();
    let resolved = ensure_version_pack_with(
        &normalize_pack_version(active_version),
        dir,
        &auto_dir,
        auto_enabled,
    )
    .ok();
    let pack_list: Vec<serde_json::Value> = versions
        .iter()
        .map(|v| {
            let from_dir = dir_packs.iter().find(|p| p.version.eq_ignore_ascii_case(v));
            let from_auto = auto_packs
                .iter()
                .find(|p| p.version.eq_ignore_ascii_case(v));
            let from_builtin = builtin.iter().find(|p| p.version.eq_ignore_ascii_case(v));
            let (pack, source) = if let Some(p) = from_dir {
                (Some(p), "directory")
            } else if let Some(p) = from_auto {
                (Some(p), "auto")
            } else {
                (from_builtin, "builtin")
            };
            match pack {
                Some(p) => serde_json::json!({
                    "version": p.version,
                    "label": p.label,
                    "seasonNum": p.season_num,
                    "engineLabel": p.engine_label,
                    "source": source,
                }),
                None => serde_json::json!({ "version": v }),
            }
        })
        .collect();
    serde_json::json!({
        "packsDir": dir.map(|d| d.display().to_string()),
        "autoPacksDir": auto_dir.display().to_string(),
        "autoPacksEnabled": auto_enabled,
        "directoryPackCount": dir_packs.len(),
        "autoPackCount": auto_packs.len(),
        "builtinPackCount": builtin.len(),
        "totalPackCount": versions.len(),
        "versions": pack_list,
        "errors": errors,
        "autoErrors": auto_errors,
        "activeVersion": active_version,
        "resolved": resolved,
    })
}

// ---------------------------------------------------------------------------
// Pack index and feed sync (new seasons without updating the app)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackIndexEntry {
    pub version: String,
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackIndex {
    pub schema: u32,
    pub packs: Vec<PackIndexEntry>,
}

/// Write `index.json` for the packs in `dir` so clients can sync from a feed.
pub fn write_pack_index(dir: &Path) -> Result<usize, String> {
    let (mut packs, _) = load_packs_dir(dir);
    packs.sort_by(|a, b| a.version.cmp(&b.version));
    let index = PackIndex {
        schema: 1,
        packs: packs
            .iter()
            .map(|p| PackIndexEntry {
                version: p.version.clone(),
                file: format!("{}.json", p.version),
            })
            .collect(),
    };
    let body = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())? + "\n";
    fs::write(dir.join("index.json"), body).map_err(|e| format!("cannot write index.json: {e}"))?;
    Ok(index.packs.len())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub added: Vec<String>,
    pub skipped_existing: usize,
    pub feed_pack_count: usize,
    pub feed_errors: Vec<String>,
}

/// Copy packs from a feed folder (for example a downloaded GitHub folder) into
/// `target_dir`. Existing files are never overwritten, so local edits stay.
pub fn sync_packs_from_feed_dir(feed_dir: &Path, target_dir: &Path) -> Result<SyncReport, String> {
    if !feed_dir.is_dir() {
        return Err(format!(
            "pack feed folder {} does not exist",
            feed_dir.display()
        ));
    }
    let (feed_packs, feed_errors) = load_packs_dir(feed_dir);
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("cannot create {}: {e}", target_dir.display()))?;
    let mut report = SyncReport {
        feed_pack_count: feed_packs.len(),
        feed_errors,
        ..SyncReport::default()
    };
    for pack in feed_packs {
        let path = target_dir.join(format!("{}.json", pack.version));
        if path.exists() {
            report.skipped_existing += 1;
            continue;
        }
        let body = serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())? + "\n";
        fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        report.added.push(pack.version);
    }
    Ok(report)
}

fn curl_download(url: &str, dest: &Path) -> Result<(), String> {
    let status = Command::new("curl")
        .args(["-fsSL", "--max-time", "25", "--retry", "1", "-o"])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("cannot start curl (install curl or set the feed URL): {e}"))?;
    if !status.success() {
        return Err(format!("download failed: {url} ({status})"));
    }
    Ok(())
}

/// Download `index.json` and every listed pack file from `base_url` into
/// `dest_dir` using the system `curl` command (curl.exe ships with Windows 10+).
pub fn fetch_pack_feed_to_dir(base_url: &str, dest_dir: &Path) -> Result<usize, String> {
    let base = base_url.trim().trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err("pack feed URL must start with http:// or https://".to_string());
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("cannot create {}: {e}", dest_dir.display()))?;
    let index_path = dest_dir.join("index.json");
    curl_download(&format!("{base}/index.json"), &index_path)?;
    let raw =
        fs::read_to_string(&index_path).map_err(|e| format!("cannot read index.json: {e}"))?;
    let index: PackIndex =
        serde_json::from_str(&raw).map_err(|e| format!("invalid feed index.json: {e}"))?;
    let mut count = 0;
    for entry in index.packs {
        let file = entry.file.trim();
        let safe = !file.is_empty()
            && file.ends_with(".json")
            && !file.starts_with('_')
            && !file.eq_ignore_ascii_case("index.json")
            && file
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if !safe {
            return Err(format!("unsafe pack file name in feed index: {file}"));
        }
        curl_download(&format!("{base}/{file}"), &dest_dir.join(file))?;
        count += 1;
    }
    Ok(count)
}

/// Download the feed with curl into a temp folder, then merge its packs into
/// `target_dir` (existing files are kept).
pub fn sync_packs_from_feed_url(base_url: &str, target_dir: &Path) -> Result<SyncReport, String> {
    let tmp = std::env::temp_dir().join(format!(
        "projectr_pack_feed_{}",
        uuid::Uuid::new_v4().simple()
    ));
    let result = (|| {
        fetch_pack_feed_to_dir(base_url, &tmp)?;
        sync_packs_from_feed_dir(&tmp, target_dir)
    })();
    let _ = fs::remove_dir_all(&tmp);
    result
}

/// `PROJECTR_PACK_SYNC_URL`, else [`DEFAULT_PACK_FEED_URL`].
pub fn default_pack_feed_url() -> String {
    std::env::var("PROJECTR_PACK_SYNC_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_PACK_FEED_URL.to_string())
}

/// True unless `PROJECTR_PACK_SYNC` is set to a clear "off" value.
pub fn pack_sync_enabled() -> bool {
    !matches!(
        std::env::var("PROJECTR_PACK_SYNC")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref(),
        Some("0") | Some("false") | Some("off") | Some("no")
    )
}

/// Sync packs from the default feed into the primary pack folder (or the auto
/// folder when the primary folder is missing). Never overwrites existing files.
pub fn sync_packs_from_default_feed() -> Result<SyncReport, String> {
    let target = default_version_packs_dir().unwrap_or_else(auto_packs_dir);
    sync_packs_from_feed_url(&default_pack_feed_url(), &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_packs_cover_every_supported_preset() {
        let presets = supported_season_presets();
        let packs = builtin_version_packs();
        assert_eq!(packs.len(), presets.len());
        assert!(packs.len() >= 20);
        for pack in &packs {
            validate_version_pack(pack).unwrap_or_else(|e| panic!("{}: {e}", pack.version));
        }
        let latest = packs
            .iter()
            .find(|p| p.version == "44.10")
            .expect("44.10 pack");
        assert_eq!(latest.season_num, 44);
        assert!(latest.features.locker_v4);
        assert!(latest.features.mobile_bridge);
        assert!(latest
            .playlists
            .iter()
            .any(|p| p == &latest.default_playlist));
        assert!(latest.offline_args.contains("-projectr-version=44.10"));
    }

    #[test]
    fn resolves_exact_and_fallback_packs() {
        let exact = resolve_version_pack(None, "v44.10").unwrap();
        assert!(exact.exact && !exact.fallback && exact.supported);
        assert_eq!(exact.pack.version, "44.10");
        assert_eq!(exact.source, "builtin");

        let ot = resolve_version_pack(None, "OT1").unwrap();
        assert!(ot.exact);
        assert_eq!(ot.pack.version, "OT1");

        // Unlisted build inside the supported range falls back to the nearest
        // lower final-update pack (43.10 -> 42.40 Ch7S4; Ch7MS1 is 43.11).
        let fallback = resolve_version_pack(None, "43.10").unwrap();
        assert!(!fallback.exact && fallback.fallback && fallback.supported);
        assert_eq!(fallback.pack.version, "42.40");

        // Future builds (v45.00+ / Chapter 8+) are supported dynamically and
        // fall back to the nearest pack until a dedicated pack is generated.
        let future = resolve_version_pack(None, "45.00").unwrap();
        assert!(future.supported && future.fallback);
        assert_eq!(future.pack.version, "44.10");

        assert!(resolve_version_pack(None, "  ").is_err());
    }

    #[test]
    fn directory_pack_overrides_builtin_and_reports_errors() {
        let dir = std::env::temp_dir().join(format!("projectr_packs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut pack = builtin_version_packs()
            .into_iter()
            .find(|p| p.version == "44.10")
            .unwrap();
        pack.label = "Custom Season 45 Pack".to_string();
        pack.version = "45.00".to_string();
        pack.season_num = 45;
        fs::write(
            dir.join("45.00.json"),
            serde_json::to_string_pretty(&pack).unwrap(),
        )
        .unwrap();
        // Broken file and template file must be reported / skipped.
        fs::write(dir.join("broken.json"), "{ not json").unwrap();
        fs::write(dir.join("_template.json"), "{}").unwrap();

        let (packs, errors) = load_packs_dir(&dir);
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].version, "45.00");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("broken.json"));

        let resolved = resolve_version_pack(Some(&dir), "45.00").unwrap();
        assert!(resolved.exact);
        assert_eq!(resolved.source, "directory");
        assert_eq!(resolved.pack.label, "Custom Season 45 Pack");
        // New directory pack above 44.10 is now the nearest fallback for 46.00.
        let next = resolve_version_pack(Some(&dir), "46.00").unwrap();
        assert!(!next.exact);
        assert_eq!(next.pack.version, "45.00");

        let catalog = versions_catalog(Some(&dir), "45.00");
        assert_eq!(catalog["directoryPackCount"], 1);
        assert_eq!(catalog["errors"].as_array().unwrap().len(), 1);
        assert_eq!(catalog["resolved"]["source"], "directory");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_incomplete_packs() {
        let mut pack = builtin_version_packs().into_iter().next().unwrap();
        pack.schema = 2;
        assert!(validate_version_pack(&pack).is_err());
        let mut pack = builtin_version_packs().into_iter().next().unwrap();
        pack.default_playlist = "Playlist_Not_In_List".to_string();
        assert!(validate_version_pack(&pack).is_err());
        let mut pack = builtin_version_packs().into_iter().next().unwrap();
        pack.playlists.clear();
        assert!(validate_version_pack(&pack).is_err());
    }

    #[test]
    fn synthesizes_packs_for_new_seasons_and_unseen_builds() {
        assert_eq!(auto_pack_version("45.00").as_deref(), Some("45.00"));
        assert_eq!(auto_pack_version("v46.2").as_deref(), Some("46.02"));
        assert_eq!(auto_pack_version("OT12").as_deref(), Some("OT12"));
        assert_eq!(auto_pack_version("not-a-version"), None);
        assert_eq!(auto_pack_version("1.2.3"), None);
        assert_eq!(auto_pack_version("45.200"), None);

        let pack = synth_version_pack("45.00").expect("synth 45.00");
        validate_version_pack(&pack).unwrap();
        assert_eq!(pack.version, "45.00");
        assert_eq!(pack.season_num, 45);
        assert_eq!(pack.engine_label, "UE 5.6");
        assert!(pack.features.locker_v4 && pack.features.iostore && pack.features.creative_v2);
        assert!(pack.features.mobile_bridge && pack.features.shop_ai);
        assert!(pack.playlists.iter().any(|p| p == &pack.default_playlist));
        assert!(pack.offline_args.contains("-projectr-version=45.00"));
        assert!(pack.label.contains("auto pack"));
        assert!(pack.notes.contains("Not tested"));

        // Future builds keep inheriting from the newest preset they are above.
        let future = synth_version_pack("52.30").expect("synth 52.30");
        assert_eq!(future.season_num, 52);
        assert_eq!(future.engine_label, "UE 5.6");
        assert_eq!(future.default_playlist, "Playlist_DefaultSolo");

        // In-range but unlisted builds get a pack too.
        let unlisted = synth_version_pack("43.10").expect("synth 43.10");
        assert_eq!(unlisted.season_num, 43);
        assert!(unlisted.features.locker_v4);

        let ot = synth_version_pack("OT12").expect("synth OT12");
        assert_eq!(ot.season_num, 0);
        assert!(!ot.features.creative_v2);
        assert!(synth_version_pack("garbage").is_none());
    }

    #[test]
    fn ensure_creates_auto_pack_once_then_reads_it_back() {
        let base = std::env::temp_dir().join(format!("projectr_autopack_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let primary = base.join("primary");
        let auto_dir = base.join("auto");
        fs::create_dir_all(&primary).unwrap();

        // Disabled auto → falls back to the nearest pack and writes nothing.
        let fallback = ensure_version_pack_with("45.00", Some(&primary), &auto_dir, false).unwrap();
        assert!(!fallback.exact && fallback.fallback);
        assert!(!primary.join("45.00.json").exists());

        // Enabled auto → synthesized and saved to the auto folder (the curated
        // primary folder stays untouched), marked auto.
        let created = ensure_version_pack_with("45.00", Some(&primary), &auto_dir, true).unwrap();
        assert!(created.exact && created.auto_generated && created.source == "auto");
        assert_eq!(created.pack.version, "45.00");
        assert!(created.supported);
        assert!(auto_dir.join("45.00.json").exists());
        assert!(!primary.join("45.00.json").exists());

        // The second call reads the saved file from the auto folder.
        let again = ensure_version_pack_with("45.00", Some(&primary), &auto_dir, true).unwrap();
        assert!(again.exact && !again.auto_generated && again.source == "auto");
        assert_eq!(again.pack.label, created.pack.label);

        // Non-canonical requests canonicalize first and find the saved pack
        // instead of re-synthesizing and rewriting it.
        let short = ensure_version_pack_with("45", Some(&primary), &auto_dir, true).unwrap();
        assert!(short.exact && !short.auto_generated && short.source == "auto");
        assert_eq!(short.pack.version, "45.00");
        let created_v = ensure_version_pack_with("v47.2", None, &auto_dir, true).unwrap();
        assert_eq!(created_v.pack.version, "47.02");
        let alias = ensure_version_pack_with("47.2", Some(&primary), &auto_dir, true).unwrap();
        assert!(alias.exact && !alias.auto_generated && alias.source == "auto");
        assert_eq!(alias.pack.version, "47.02");

        // Without a primary folder packs also go to the auto folder.
        let created2 = ensure_version_pack_with("46.10", None, &auto_dir, true).unwrap();
        assert!(created2.auto_generated && created2.source == "auto");
        assert!(auto_dir.join("46.10.json").exists());
        let again2 = ensure_version_pack_with("46.10", Some(&primary), &auto_dir, true).unwrap();
        assert!(again2.exact && !again2.auto_generated && again2.source == "auto");

        // Invalid version strings never create packs.
        assert!(ensure_version_pack_with("banana", Some(&primary), &auto_dir, true).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn preview_does_not_write_and_index_is_not_loaded_as_a_pack() {
        let base = std::env::temp_dir().join(format!("projectr_preview_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let primary = base.join("primary");
        let auto_dir = base.join("auto");
        fs::create_dir_all(&primary).unwrap();

        let preview = preview_version_pack(Some(&primary), "45.00", true).unwrap();
        assert!(preview.exact && preview.auto_generated && preview.source == "auto");
        assert!(!primary.join("45.00.json").exists());
        assert!(!auto_dir.exists());

        // Index files are metadata and must never be parsed as packs.
        let dir = base.join("indexed");
        fs::create_dir_all(&dir).unwrap();
        let pack = synth_version_pack("45.00").unwrap();
        fs::write(
            dir.join("45.00.json"),
            serde_json::to_string_pretty(&pack).unwrap(),
        )
        .unwrap();
        let count = write_pack_index(&dir).unwrap();
        assert_eq!(count, 1);
        let index = fs::read_to_string(dir.join("index.json")).unwrap();
        assert!(index.contains("\"45.00.json\""));
        let (packs, errors) = load_packs_dir(&dir);
        assert_eq!(packs.len(), 1);
        assert!(errors.is_empty(), "{errors:?}");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn feed_sync_adds_new_packs_and_keeps_local_files() {
        let base = std::env::temp_dir().join(format!("projectr_sync_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let feed = base.join("feed");
        let target = base.join("target");
        fs::create_dir_all(&feed).unwrap();
        fs::create_dir_all(&target).unwrap();
        for v in ["45.00", "46.00"] {
            let pack = synth_version_pack(v).unwrap();
            fs::write(
                feed.join(format!("{v}.json")),
                serde_json::to_string_pretty(&pack).unwrap(),
            )
            .unwrap();
        }
        // A local edited 45.00 must survive the sync.
        let mut local = synth_version_pack("45.00").unwrap();
        local.label = "My edited 45.00".to_string();
        fs::write(
            target.join("45.00.json"),
            serde_json::to_string_pretty(&local).unwrap(),
        )
        .unwrap();

        let report = sync_packs_from_feed_dir(&feed, &target).unwrap();
        assert_eq!(report.added, vec!["46.00".to_string()]);
        assert_eq!(report.skipped_existing, 1);
        assert_eq!(report.feed_pack_count, 2);
        assert!(report.feed_errors.is_empty());
        assert!(target.join("46.00.json").exists());
        let kept = fs::read_to_string(target.join("45.00.json")).unwrap();
        assert!(kept.contains("My edited 45.00"));

        let again = sync_packs_from_feed_dir(&feed, &target).unwrap();
        assert!(again.added.is_empty());
        assert_eq!(again.skipped_existing, 2);

        assert!(sync_packs_from_feed_dir(&base.join("missing"), &target).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
