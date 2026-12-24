//! Multi-build folder detection (OT1 / Chapter 1 through the latest season).
//!
//! Scans the immediate subdirectories of each root (plus a few default roots)
//! for Fortnite build folders and detects the build version from the folder
//! name and path.

use crate::setup::detect_version_from_folder;
use project_r_shared::{is_supported_build_version, supported_season_presets};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedBuild {
    pub path: PathBuf,
    pub version: String,
    pub label: String,
}

/// Common install locations that exist on this machine.
pub fn default_scan_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        roots.push(PathBuf::from(r"C:\Games"));
        roots.push(PathBuf::from(r"C:\Fortnite"));
    }
    roots.push(PathBuf::from("builds"));
    roots.push(PathBuf::from("."));
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join("Games"));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(profile).join("Games"));
    }
    roots
}

/// Returns `true` when `path` looks like a Fortnite build folder.
pub fn is_fortnite_build_dir(path: &Path) -> bool {
    let game = path.join("FortniteGame");
    if !game.is_dir() {
        return false;
    }
    if game.join("FortniteGame.uproject").is_file() {
        return true;
    }
    if game.join("Content").join("Paks").is_dir() {
        return true;
    }
    let win64 = game.join("Binaries").join("Win64");
    if let Ok(entries) = fs::read_dir(&win64) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".exe") && name.contains("fortnite") && name.contains("shipping") {
                return true;
            }
        }
    }
    game.join("Binaries").join("Mac").is_dir()
}

/// Extract a supported build version from a folder name, for example
/// `Fortnite_44.10`, `Fortnite OT6.5`, `v12.61-backport`, `Ch1_S3_3.50`.
pub fn detect_version_from_name(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    let mut candidates: Vec<String> = Vec::new();

    // 1. OT tokens: OT1, OT6.5, OT11.
    let mut i = 0usize;
    while i + 2 <= bytes.len() {
        if (bytes[i] == b'o' || bytes[i] == b'O') && (bytes[i + 1] == b't' || bytes[i + 1] == b'T')
        {
            let start = i;
            let mut j = i + 2;
            let mut seen_dot = false;
            while j < bytes.len() {
                let c = bytes[j];
                if c.is_ascii_digit() {
                    j += 1;
                } else if c == b'.'
                    && !seen_dot
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_digit()
                {
                    seen_dot = true;
                    j += 1;
                } else {
                    break;
                }
            }
            if j > start + 2 {
                candidates.push(name[start..j].to_ascii_uppercase());
            }
            i = j.max(i + 2);
        } else {
            i += 1;
        }
    }

    // 2. Dotted numeric tokens: 44.10, 12.61, 3.5, v31.40.
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            let mut j = i;
            let mut dots = 0usize;
            while j < bytes.len() {
                let c = bytes[j];
                if c.is_ascii_digit() {
                    j += 1;
                } else if c == b'.'
                    && dots < 2
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_digit()
                {
                    dots += 1;
                    j += 1;
                } else {
                    break;
                }
            }
            if dots >= 1 {
                let token = &name[start..j];
                candidates.push(token.to_string());
                // A second form keeps two decimal places when the folder used
                // "3.5" style for a preset that is written as "3.50".
                if token.split('.').nth(1).map(|p| p.len()).unwrap_or(0) == 1 {
                    candidates.push(format!("{token}0"));
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }

    // 3. Chapter/season style tokens (Ch1S3, Ch2_S4) → try a trailing season
    //    number only through the preset list is not reliable, so skip.
    for candidate in candidates {
        if is_supported_build_version(&candidate) {
            return Some(normalize_known_preset(&candidate));
        }
    }
    None
}

fn normalize_known_preset(version: &str) -> String {
    let presets = supported_season_presets();
    let mut candidates = vec![version.to_string()];
    // "3.5" matches the preset written as "3.50".
    if version.matches('.').count() == 1
        && version.split('.').nth(1).map(|p| p.len()).unwrap_or(0) == 1
    {
        candidates.push(format!("{version}0"));
    }
    for candidate in candidates {
        if let Some(found) = presets
            .iter()
            .find(|p| p.version.eq_ignore_ascii_case(&candidate))
        {
            return found.version.clone();
        }
    }
    version.to_string()
}

fn label_for_version(version: &str) -> String {
    supported_season_presets()
        .iter()
        .find(|p| p.version == version)
        .map(|p| format!("{} — {}", p.version, p.label))
        .unwrap_or_else(|| format!("v{version}"))
}

fn detect_for_path(path: &Path) -> Option<DetectedBuild> {
    if !is_fortnite_build_dir(path) {
        return None;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let version = detect_version_from_folder(path)
        .or_else(|| detect_version_from_name(&name))
        .filter(|v| is_supported_build_version(v))?;
    Some(DetectedBuild {
        path: path.to_path_buf(),
        label: label_for_version(&version),
        version,
    })
}

/// Scan `roots` (and the default roots) one level deep and return every
/// recognisable Fortnite build folder with a supported version.
pub fn scan_build_folders(roots: &[PathBuf]) -> Vec<DetectedBuild> {
    let mut all_roots: Vec<PathBuf> = roots.to_vec();
    all_roots.extend(default_scan_roots());
    let mut seen_roots: HashSet<PathBuf> = HashSet::new();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in all_roots {
        let Ok(canon) = fs::canonicalize(&root) else {
            continue;
        };
        if !seen_roots.insert(canon.clone()) || !canon.is_dir() {
            continue;
        }
        candidates.push(canon.clone());
        if let Ok(entries) = fs::read_dir(&canon) {
            for entry in entries.flatten() {
                let child = entry.path();
                if child.is_dir() {
                    if let Ok(canon_child) = fs::canonicalize(&child) {
                        candidates.push(canon_child);
                    }
                }
            }
        }
    }
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut builds: Vec<DetectedBuild> = Vec::new();
    for path in candidates {
        if !seen_paths.insert(path.clone()) {
            continue;
        }
        if let Some(build) = detect_for_path(&path) {
            builds.push(build);
        }
    }
    builds.sort_by(|a, b| a.path.cmp(&b.path));
    builds
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(1);

    fn temp_root(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "projectr_launcher_builds_{tag}_{}_{}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_build(dir: &Path, with_exe: bool) {
        let game = dir.join("FortniteGame");
        fs::create_dir_all(game.join("Content").join("Paks")).unwrap();
        fs::create_dir_all(game.join("Binaries").join("Win64")).unwrap();
        if with_exe {
            fs::write(
                game.join("Binaries")
                    .join("Win64")
                    .join("FortniteClient-Win64-Shipping.exe"),
                b"MZ",
            )
            .unwrap();
        }
    }

    #[test]
    fn version_from_folder_names() {
        assert_eq!(
            detect_version_from_name("Fortnite_44.10").as_deref(),
            Some("44.10")
        );
        assert_eq!(
            detect_version_from_name("Fortnite OT6.5").as_deref(),
            Some("OT6.5")
        );
        assert_eq!(
            detect_version_from_name("Backport_v12.61-Release").as_deref(),
            Some("12.61")
        );
        assert_eq!(
            detect_version_from_name("Fortnite_3.5_Ch1S3").as_deref(),
            Some("3.50")
        );
        assert_eq!(
            detect_version_from_name("Fortnite_OT11_Alpha"),
            Some("OT11".to_string())
        );
        assert_eq!(detect_version_from_name("random_folder"), None);
        // Future builds (v45.00+ / Chapter 8+) are supported dynamically.
        assert_eq!(
            detect_version_from_name("Fortnite_45.00").as_deref(),
            Some("45.00")
        );
        assert_eq!(
            detect_version_from_name("Fortnite_99.99").as_deref(),
            Some("99.99")
        );
    }

    #[test]
    fn scanner_finds_builds_and_rejects_non_builds() {
        let root = temp_root("scan");
        let games = root.join("Games");
        fs::create_dir_all(&games).unwrap();
        make_build(&games.join("Fortnite_44.10"), true);
        make_build(&games.join("Fortnite OT6.5"), false);
        make_build(&games.join("Fortnite_3.5_Ch1S3"), true);
        fs::create_dir_all(games.join("NotAFortniteGame")).unwrap();
        // Version-less build folder must be skipped.
        make_build(&games.join("MysteryBuild"), true);

        let found = scan_build_folders(std::slice::from_ref(&games));
        let by_name = |name: &str| found.iter().find(|b| b.path.ends_with(name));
        let v44 = by_name("Fortnite_44.10").expect("44.10 build must be detected");
        assert_eq!(v44.version, "44.10");
        assert!(v44.label.contains("44.10"));
        let ot = by_name("Fortnite OT6.5").expect("OT6.5 build must be detected");
        assert_eq!(ot.version, "OT6.5");
        let ch1 = by_name("Fortnite_3.5_Ch1S3").expect("3.5 build must be detected");
        assert_eq!(ch1.version, "3.50");
        assert!(by_name("NotAFortniteGame").is_none());
        assert!(by_name("MysteryBuild").is_none());

        // Passing the parent root also works: its direct child `Games` is
        // inspected, and the default roots never break explicit scanning.
        let direct = scan_build_folders(&[root.clone(), games.clone()]);
        assert!(direct.iter().any(|b| b.version == "44.10"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scanner_deduplicates_overlapping_roots() {
        let root = temp_root("dedupe");
        let builds = root.join("builds");
        fs::create_dir_all(&builds).unwrap();
        make_build(&builds.join("Fortnite_31.40"), true);
        let found = scan_build_folders(&[root.clone(), builds.clone()]);
        let matches: Vec<_> = found.iter().filter(|b| b.version == "31.40").collect();
        assert_eq!(matches.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}
