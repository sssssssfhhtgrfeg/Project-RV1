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
    fortnite_offline_arguments, is_supported_build_version, parse_major_minor,
    supported_season_presets, SeasonPreset, UeGeneration,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const PACK_SCHEMA_VERSION: u32 = 1;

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
}

/// Canonical form used to match pack files to client versions:
/// `OT1` stays `OT1`, `v44.10` / `44.10` become `44.10`.
pub fn normalize_pack_version(version: &str) -> String {
    let raw = version.trim();
    if raw.len() >= 2 && raw[..2].eq_ignore_ascii_case("ot") {
        return raw.to_ascii_uppercase().replace(' ', "");
    }
    raw.trim_start_matches('v').trim_start_matches('V').trim().to_string()
}

fn version_rank(version: &str) -> u32 {
    if version.len() >= 2 && version[..2].eq_ignore_ascii_case("ot") {
        // OT builds sort below every numbered build.
        let rest = version[2..].trim_start_matches(['-', '_', ' ']);
        let major = rest.split('.').next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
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
    supported_season_presets().iter().map(pack_from_preset).collect()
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
        .filter(|p| p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("json")).unwrap_or(false))
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with('_'))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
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
pub fn resolve_version_pack(
    dir: Option<&Path>,
    version: &str,
) -> Result<PackResolution, String> {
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
        });
    }
    let builtin = builtin_version_packs();
    if let Some(pack) = builtin.iter().find(|p| p.version.eq_ignore_ascii_case(&requested)) {
        return Ok(PackResolution {
            requested_version: requested,
            pack: pack.clone(),
            exact: true,
            fallback: false,
            supported,
            source: "builtin".to_string(),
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
    })
}

/// Convenience wrapper using [`default_version_packs_dir`].
pub fn resolve_version_pack_from_env(version: &str) -> Result<PackResolution, String> {
    let dir = default_version_packs_dir();
    resolve_version_pack(dir.as_deref(), version)
}

/// Summary for `/api/projectr/versions`: resolved pack for `version` plus the
/// list of available packs and any directory errors.
pub fn versions_catalog(dir: Option<&Path>, active_version: &str) -> serde_json::Value {
    let builtin = builtin_version_packs();
    let (dir_packs, errors) = match dir {
        Some(dir) if dir.is_dir() => load_packs_dir(dir),
        _ => (Vec::new(), Vec::new()),
    };
    let mut versions: Vec<String> = Vec::new();
    for pack in dir_packs.iter().chain(builtin.iter()) {
        if !versions.iter().any(|v| v.eq_ignore_ascii_case(&pack.version)) {
            versions.push(pack.version.clone());
        }
    }
    let resolved = resolve_version_pack(dir, active_version).ok();
    let pack_list: Vec<serde_json::Value> = versions
        .iter()
        .map(|v| {
            let from_dir = dir_packs.iter().find(|p| p.version.eq_ignore_ascii_case(v));
            let pack = from_dir
                .or_else(|| builtin.iter().find(|p| p.version.eq_ignore_ascii_case(v)));
            match pack {
                Some(p) => serde_json::json!({
                    "version": p.version,
                    "label": p.label,
                    "seasonNum": p.season_num,
                    "engineLabel": p.engine_label,
                    "source": if from_dir.is_some() { "directory" } else { "builtin" },
                }),
                None => serde_json::json!({ "version": v }),
            }
        })
        .collect();
    serde_json::json!({
        "packsDir": dir.map(|d| d.display().to_string()),
        "directoryPackCount": dir_packs.len(),
        "builtinPackCount": builtin.len(),
        "totalPackCount": versions.len(),
        "versions": pack_list,
        "errors": errors,
        "activeVersion": active_version,
        "resolved": resolved,
    })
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
        let latest = packs.iter().find(|p| p.version == "44.10").expect("44.10 pack");
        assert_eq!(latest.season_num, 44);
        assert!(latest.features.locker_v4);
        assert!(latest.features.mobile_bridge);
        assert!(latest.playlists.iter().any(|p| p == &latest.default_playlist));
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
        // lower pack (43.10 -> 40.00).
        let fallback = resolve_version_pack(None, "43.10").unwrap();
        assert!(!fallback.exact && fallback.fallback && fallback.supported);
        assert_eq!(fallback.pack.version, "40.00");

        // A future build above the range is flagged as unsupported.
        let future = resolve_version_pack(None, "45.00").unwrap();
        assert!(!future.supported && future.fallback);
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
        fs::write(dir.join("45.00.json"), serde_json::to_string_pretty(&pack).unwrap()).unwrap();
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
}
