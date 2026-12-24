//! Automatic Fortnite build / pak / AES-key scanner and versioned asset manifest.
//!
//! The scanner indexes candidates from file names, from bounded printable ASCII
//! and UTF-16LE string regions, from decrypted `.pak` directory indexes (through
//! the `unpak` reader with AES-256 keys loaded from `aes_keys.json` / `*.aes`),
//! and from `.utoc` directory indexes through an optional `retoc` sidecar.
//! AES key material stays in memory and is never written to the manifest (only
//! the count and key file paths are stored).

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const SCHEMA_VERSION: u32 = 1;
pub const MANIFEST_ENV: &str = "PROJECTR_AUTO_UPDATE_MANIFEST";
pub const SQLITE_ENV: &str = "PROJECTR_AUTO_UPDATE_SQLITE";
pub const DEFAULT_MANIFEST_REL: &str = "data/auto_update_manifest.json";
pub const DEFAULT_SQLITE_REL: &str = "data/auto_update_index.sqlite";
const MAX_SCAN_BYTES_PER_FILE: u64 = 4 * 1024 * 1024;
const HALF_SCAN_BYTES: u64 = MAX_SCAN_BYTES_PER_FILE / 2;
const MAX_FILES: usize = 5000;
const MAX_ASSETS: usize = 20_000;
const MAX_TOKEN_LEN: usize = 160;
const DEFAULT_RETOC_BUDGET_SECS: u64 = 90;
const MAX_RETOC_BUDGET_SECS: u64 = 3600;
const RETOC_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(30);

fn default_schema() -> u32 {
    SCHEMA_VERSION
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoAsset {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub template_id: Option<String>,
    pub path: String,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoUpdateFileStats {
    pub pak: usize,
    pub utoc: usize,
    pub ucas: usize,
    pub total: usize,
    pub scanned: usize,
    /// Pak files whose encrypted index was opened with a loaded AES key.
    pub decrypted_pak: usize,
    /// IoStore containers whose directory index was opened by `retoc` with a key.
    pub decrypted_utoc: usize,
}

/// File identity used for incremental scanning. It stores metadata only, never
/// file content or key material.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoUpdateFileFingerprint {
    pub len: u64,
    pub modified_secs: Option<u64>,
    pub modified_nanos: u32,
}

/// Cached contribution of one scanned file so unchanged files can be skipped.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoUpdateScanCacheEntry {
    pub fingerprint: AutoUpdateFileFingerprint,
    pub scanned: bool,
    pub decrypted_pak: bool,
    pub decrypted_utoc: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoGameplayAssets {
    pub weapons: Vec<AutoAsset>,
    pub bots: Vec<AutoAsset>,
    pub bosses: Vec<AutoAsset>,
    pub vehicles: Vec<AutoAsset>,
    pub sidekicks: Vec<AutoAsset>,
    pub abilities: Vec<AutoAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoUpdateManifest {
    #[serde(default = "default_schema")]
    pub schema: u32,
    pub updated_at: String,
    pub build_version: String,
    pub aes_key_count: usize,
    pub aes_key_files: Vec<String>,
    pub source_dirs: Vec<String>,
    pub files: AutoUpdateFileStats,
    pub cosmetics: Vec<AutoAsset>,
    pub passes: Vec<AutoAsset>,
    pub storefront: Vec<AutoAsset>,
    pub gameplay: AutoGameplayAssets,
    pub counts: BTreeMap<String, usize>,
    /// Per-file fingerprints from the previous scan so unchanged files are not
    /// read or indexed again. Older manifests without this map still load.
    #[serde(default)]
    pub file_cache: BTreeMap<String, AutoUpdateScanCacheEntry>,
    /// Source dirs walked by the scan that produced this manifest. Local only
    /// (never serialized) so `merge_manifests` can tell which cached paths the
    /// fresh scan actually covered.
    #[serde(skip)]
    pub scanned_dirs: Vec<String>,
}

impl Default for AutoUpdateManifest {
    fn default() -> Self {
        let mut manifest = Self {
            schema: SCHEMA_VERSION,
            updated_at: String::new(),
            build_version: String::new(),
            aes_key_count: 0,
            aes_key_files: Vec::new(),
            source_dirs: Vec::new(),
            files: AutoUpdateFileStats::default(),
            cosmetics: Vec::new(),
            passes: Vec::new(),
            storefront: Vec::new(),
            gameplay: AutoGameplayAssets::default(),
            counts: BTreeMap::new(),
            file_cache: BTreeMap::new(),
            scanned_dirs: Vec::new(),
        };
        recount_manifest(&mut manifest);
        manifest
    }
}

impl AutoUpdateManifest {
    /// Clone for HTTP API responses. Drops the internal file-scan cache so it
    /// never bloats manifest responses; persistence keeps the full struct.
    pub fn api_view(&self) -> Self {
        let mut view = self.clone();
        view.file_cache.clear();
        view
    }
}

pub fn recount_manifest(manifest: &mut AutoUpdateManifest) {
    manifest.schema = SCHEMA_VERSION;
    let mut counts = BTreeMap::new();
    counts.insert("cosmetics".to_string(), manifest.cosmetics.len());
    counts.insert("passes".to_string(), manifest.passes.len());
    counts.insert("storefront".to_string(), manifest.storefront.len());
    counts.insert("weapons".to_string(), manifest.gameplay.weapons.len());
    counts.insert("bots".to_string(), manifest.gameplay.bots.len());
    counts.insert("bosses".to_string(), manifest.gameplay.bosses.len());
    counts.insert("vehicles".to_string(), manifest.gameplay.vehicles.len());
    counts.insert("sidekicks".to_string(), manifest.gameplay.sidekicks.len());
    counts.insert("abilities".to_string(), manifest.gameplay.abilities.len());
    let total: usize = counts.values().sum();
    counts.insert("total".to_string(), total);
    manifest.counts = counts;
}

/// Canonical manifest path. Defaults to `data/auto_update_manifest.json`.
pub fn canonical_manifest_path() -> PathBuf {
    std::env::var(MANIFEST_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data").join("auto_update_manifest.json"))
}

/// Canonical SQLite index path. Defaults to `data/auto_update_index.sqlite`.
pub fn canonical_sqlite_path() -> PathBuf {
    if let Ok(v) = std::env::var(SQLITE_ENV) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let manifest = canonical_manifest_path();
    manifest
        .parent()
        .map(|p| p.join("auto_update_index.sqlite"))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SQLITE_REL))
}

pub fn mirror_manifest_path(database_dir: &str) -> PathBuf {
    PathBuf::from(database_dir).join("auto_update_manifest.json")
}

pub fn mirror_sqlite_path(database_dir: &str) -> PathBuf {
    PathBuf::from(database_dir).join("auto_update_index.sqlite")
}

pub fn load_manifest_from(path: &Path) -> Option<AutoUpdateManifest> {
    let raw = fs::read_to_string(path).ok()?;
    let mut manifest: AutoUpdateManifest = serde_json::from_str(&raw).ok()?;
    recount_manifest(&mut manifest);
    Some(manifest)
}

pub fn load_existing_manifest() -> Option<AutoUpdateManifest> {
    load_manifest_from(&canonical_manifest_path())
}

pub fn write_manifest_to(path: &Path, manifest: &AutoUpdateManifest) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
    }
    let body = serde_json::to_string_pretty(manifest)
        .map_err(|e| format!("Failed to serialize auto-update manifest: {e}"))?;
    fs::write(path, body).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

/// Compare dotted numeric build versions (`44.10` > `31.40`, `v45.0` > `44.99`).
pub fn is_newer_build_version(candidate: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    }
    let a = parts(candidate);
    let b = parts(current);
    if a.is_empty() && b.is_empty() {
        return false;
    }
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// Default Fortnite search roots. Missing directories are skipped.
pub fn resolve_default_source_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push_if_dir = |candidate: PathBuf| {
        if candidate.is_dir() && !dirs.iter().any(|d| d == &candidate) {
            dirs.push(candidate);
        }
    };
    if let Ok(env_dir) = std::env::var("PROJECTR_FORTNITE_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            push_if_dir(PathBuf::from(trimmed));
        }
    }
    push_if_dir(PathBuf::from("ProjectR_Data/builds"));
    push_if_dir(PathBuf::from("ProjectR_Data/paks"));
    push_if_dir(PathBuf::from("ProjectR_Data/FortniteGame/Content/Paks"));
    push_if_dir(PathBuf::from("data/fortnite"));
    push_if_dir(PathBuf::from("FortniteGame/Content/Paks"));
    dirs
}

fn walk_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 10 || out.len() >= MAX_FILES * 4 {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for path in entries {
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
            walk_files(&path, depth + 1, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

/// Collect files under the source directories (bounded, sorted, deduplicated).
pub fn collect_source_files(source_dirs: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for dir in source_dirs {
        walk_files(dir, 0, &mut all);
    }
    all.sort();
    all.dedup();
    all.truncate(limit.max(1));
    all
}

fn is_scan_container(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".pak") || lower.ends_with(".utoc") || lower.ends_with(".ucas")
}

fn is_scan_text(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".json")
        || lower.ends_with(".ini")
        || lower.ends_with(".txt")
        || lower.ends_with(".aes")
        || lower.ends_with(".manifest")
}

pub fn is_aes_key_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "aes_keys.json"
        || lower == "aeskeys.json"
        || lower.ends_with(".aes")
        || (lower.starts_with("clientsettings")
            && (lower.ends_with(".ini") || lower.ends_with(".json")))
}

fn is_hex_byte(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// Decode one base64 AES-256 key (43 or 44 chars) into 32 bytes.
fn decode_base64_key(text: &str) -> Option<[u8; 32]> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() < 43 || clean.len() > 44 {
        return None;
    }
    let mut values = Vec::with_capacity(44);
    for (index, &byte) in clean.iter().enumerate() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' if index >= 43 => 0,
            _ => return None,
        };
        values.push(value);
    }
    while values.len() < 44 {
        values.push(0);
    }
    let mut out = [0u8; 32];
    let mut written = 0usize;
    for chunk in values.as_chunks::<4>().0 {
        let triple = ((chunk[0] as u32) << 18)
            | ((chunk[1] as u32) << 12)
            | ((chunk[2] as u32) << 6)
            | (chunk[3] as u32);
        for byte in [(triple >> 16) as u8, (triple >> 8) as u8, triple as u8] {
            if written < out.len() {
                out[written] = byte;
                written += 1;
            }
        }
    }
    (written == out.len()).then_some(out)
}

/// Extract usable AES-256 keys from key-file bytes. Keys stay in memory only.
pub fn extract_aes_keys(bytes: &[u8]) -> Vec<[u8; 32]> {
    let mut keys: Vec<[u8; 32]> = Vec::new();
    let push_hex = |hex: &[u8], keys: &mut Vec<[u8; 32]>| {
        if hex.len() >= 64 && hex.len().is_multiple_of(64) {
            for chunk in hex.as_chunks::<64>().0 {
                let mut key = [0u8; 32];
                let mut ok = true;
                for (i, pair) in chunk.as_chunks::<2>().0.iter().enumerate() {
                    let hi = (pair[0] as char).to_digit(16);
                    let lo = (pair[1] as char).to_digit(16);
                    match (hi, lo) {
                        (Some(h), Some(l)) => key[i] = ((h << 4) | l) as u8,
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok && !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
    };
    let lower: Vec<u8> = bytes.iter().map(|b| b.to_ascii_lowercase()).collect();
    let mut i = 0usize;
    while i < lower.len() {
        if lower[i].is_ascii_hexdigit() {
            let start = i;
            while i < lower.len() && lower[i].is_ascii_hexdigit() {
                i += 1;
            }
            let run = &lower[start..i];
            if run.len() >= 64 {
                push_hex(run, &mut keys);
            }
        } else {
            i += 1;
        }
    }
    let mut i = 0usize;
    while i < bytes.len() {
        let is_b64 = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=';
        if is_b64(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_b64(bytes[i]) {
                i += 1;
            }
            let run = &bytes[start..i];
            if (43..=44).contains(&run.len()) && !run.iter().all(|b| b.is_ascii_hexdigit()) {
                if let Ok(text) = std::str::from_utf8(run) {
                    if let Some(key) = decode_base64_key(text) {
                        if !keys.contains(&key) {
                            keys.push(key);
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    keys
}

/// Count hex key candidates (>= 32 hex chars, even length) without storing them.
pub fn count_aes_keys(bytes: &[u8]) -> usize {
    let lower: Vec<u8> = bytes.iter().map(|b| b.to_ascii_lowercase()).collect();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let mut i = 0;
    while i < lower.len() {
        if is_hex_byte(lower[i]) {
            let start = i;
            while i < lower.len() && is_hex_byte(lower[i]) {
                i += 1;
            }
            let len = i - start;
            if len >= 32 && len % 2 == 0 && len <= 128 {
                if let Ok(s) = std::str::from_utf8(&lower[start..i]) {
                    keys.insert(s.to_string());
                }
            }
        } else {
            i += 1;
        }
    }
    keys.len()
}

fn read_bounded(path: &Path, offset: u64, len: usize) -> Vec<u8> {
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return Vec::new();
    }
    let mut buf = vec![0u8; len];
    let mut read = 0usize;
    while read < len {
        match file.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => break,
        }
    }
    buf.truncate(read);
    buf
}

fn read_scan_sample(path: &Path, size: u64) -> Vec<u8> {
    if size <= MAX_SCAN_BYTES_PER_FILE {
        return read_bounded(path, 0, size as usize);
    }
    let mut out = read_bounded(path, 0, HALF_SCAN_BYTES as usize);
    let tail = read_bounded(
        path,
        size.saturating_sub(HALF_SCAN_BYTES),
        HALF_SCAN_BYTES as usize,
    );
    out.extend_from_slice(&tail);
    out
}

fn extract_ascii_runs(bytes: &[u8]) -> Vec<String> {
    let mut runs = Vec::new();
    let mut current = String::new();
    for &b in bytes {
        if (0x20..=0x7e).contains(&b) {
            current.push(b as char);
            if current.len() > 4096 {
                runs.push(std::mem::take(&mut current));
            }
        } else {
            if current.len() >= 4 {
                runs.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.len() >= 4 {
        runs.push(current);
    }
    runs
}

fn extract_utf16le_runs(bytes: &[u8]) -> Vec<String> {
    let mut runs = Vec::new();
    let mut current = String::new();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        let lo = bytes[i];
        let hi = bytes[i + 1];
        if hi == 0 && (0x20..=0x7e).contains(&lo) {
            // Reject false starts where a printable ASCII byte is followed by its NUL terminator.
            if i > 0 && bytes[i - 1] != 0 && (0x20..=0x7e).contains(&bytes[i - 1]) {
                current.clear();
                i += 1;
                continue;
            }
            current.push(lo as char);
            i += 2;
            if current.len() > 4096 {
                runs.push(std::mem::take(&mut current));
            }
        } else {
            if current.len() >= 4 {
                runs.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            i += 1;
        }
    }
    if current.len() >= 4 {
        runs.push(current);
    }
    runs
}

fn normalize_identifier(token: &str) -> &str {
    let mut t = token.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | ',' | ';' | ')' | '(' | ']' | '[' | '{' | '}' | '<' | '>' | '='
        )
    });
    // Trim trailing punctuation that commonly follows paths in text.
    while t.ends_with('.') || t.ends_with('-') {
        t = &t[..t.len() - 1];
    }
    t
}

fn strip_asset_ext(token: &str) -> &str {
    let lower = token.to_ascii_lowercase();
    for ext in [
        ".uasset", ".uexp", ".ubulk", ".umap", ".json", ".ini", ".txt",
    ] {
        if lower.ends_with(ext) {
            return &token[..token.len() - ext.len()];
        }
    }
    token
}

fn has_suffix(token: &str, keyword_len: usize) -> bool {
    token.len() > keyword_len + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Cosmetics,
    Passes,
    Storefront,
    Weapons,
    Bots,
    Bosses,
    Vehicles,
    Sidekicks,
    Abilities,
}

struct Candidate {
    category: Category,
    id: String,
    kind: String,
    template_id: Option<String>,
}

fn candidate(
    category: Category,
    id: &str,
    kind: &str,
    template_prefix: Option<&str>,
) -> Option<Candidate> {
    let id = strip_asset_ext(normalize_identifier(id));
    if id.len() < 3 || id.len() > MAX_TOKEN_LEN {
        return None;
    }
    if id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(Candidate {
        category,
        id: id.to_string(),
        kind: kind.to_string(),
        template_id: template_prefix.map(|p| format!("{p}:{id}")),
    })
}

fn classify_namespaced(left: &str, right: &str) -> Option<Candidate> {
    let right = normalize_identifier(right);
    if right.len() < 2 || right.len() > MAX_TOKEN_LEN {
        return None;
    }
    let (category, kind, prefix, _) = match left {
        "AthenaCharacter" => (
            Category::Cosmetics,
            "AthenaCharacter",
            Some("AthenaCharacter"),
            false,
        ),
        "AthenaBackpack" => (
            Category::Cosmetics,
            "AthenaBackpack",
            Some("AthenaBackpack"),
            false,
        ),
        "AthenaPickaxe" => (
            Category::Cosmetics,
            "AthenaPickaxe",
            Some("AthenaPickaxe"),
            false,
        ),
        "AthenaDance" => (
            Category::Cosmetics,
            "AthenaDance",
            Some("AthenaDance"),
            false,
        ),
        "AthenaItemWrap" => (
            Category::Cosmetics,
            "AthenaItemWrap",
            Some("AthenaItemWrap"),
            false,
        ),
        "AthenaGlider" => (
            Category::Cosmetics,
            "AthenaGlider",
            Some("AthenaGlider"),
            false,
        ),
        "AthenaSkyDiveContrail" => (
            Category::Cosmetics,
            "AthenaSkyDiveContrail",
            Some("AthenaSkyDiveContrail"),
            false,
        ),
        "CosmeticShoes" => (
            Category::Cosmetics,
            "CosmeticShoes",
            Some("CosmeticShoes"),
            false,
        ),
        "SparksSong" => (Category::Cosmetics, "SparksSong", Some("SparksSong"), false),
        "CosmeticCompanion" => (
            Category::Cosmetics,
            "CosmeticCompanion",
            Some("CosmeticCompanion"),
            false,
        ),
        "AthenaSeason" => (
            Category::Passes,
            "AthenaSeasonItemDefinition",
            Some("AthenaSeason"),
            false,
        ),
        "AthenaSeasonItemDefinition" => (
            Category::Passes,
            "AthenaSeasonItemDefinition",
            Some("AthenaSeason"),
            false,
        ),
        "FortCatalogOffer" => (Category::Storefront, "FortCatalogOffer", None, false),
        "FortMtxOfferData" => (Category::Storefront, "FortMtxOfferData", None, false),
        "Weapon" | "WID" => (
            Category::Weapons,
            "UFortWeaponItemDefinition",
            Some("WorldItem"),
            false,
        ),
        "UFortWeaponItemDefinition" => (
            Category::Weapons,
            "UFortWeaponItemDefinition",
            Some("WorldItem"),
            false,
        ),
        "UFortWeaponRangedItemDefinition" => (
            Category::Weapons,
            "UFortWeaponItemDefinition",
            Some("WorldItem"),
            false,
        ),
        "UFortWeaponMeleeItemDefinition" => (
            Category::Weapons,
            "UFortWeaponItemDefinition",
            Some("WorldItem"),
            false,
        ),
        "UFortWorldItemDefinition" => (
            Category::Weapons,
            "UFortWorldItemDefinition",
            Some("WorldItem"),
            false,
        ),
        "Vehicle" => (Category::Vehicles, "Vehicle", None, false),
        "Sidekick" | "PetStimuliBank" | "SidekickData" | "UFortPetStimuliBank" => (
            Category::Sidekicks,
            "Sidekick",
            Some("CosmeticCompanion"),
            false,
        ),
        "UFortAthenaAIBotCustomizationData" | "BotCustomization" | "AthenaAIBot" => {
            if right.to_ascii_lowercase().contains("boss") {
                (
                    Category::Bosses,
                    "UFortAthenaAIBotCustomizationData",
                    None,
                    false,
                )
            } else {
                (
                    Category::Bots,
                    "UFortAthenaAIBotCustomizationData",
                    None,
                    false,
                )
            }
        }
        "GameplayAbility" => (
            Category::Abilities,
            "GameplayAbility",
            Some("GameplayAbility"),
            false,
        ),
        _ => return None,
    };
    candidate(category, right, kind, prefix)
}

/// Classify one token (a file name, a path, or an embedded string) into an asset.
fn classify_token(raw_token: &str) -> Vec<Candidate> {
    let token = strip_asset_ext(normalize_identifier(raw_token));
    if token.len() < 4 || token.len() > MAX_TOKEN_LEN * 2 {
        return Vec::new();
    }
    let mut out: Vec<Candidate> = Vec::new();

    // Namespaced asset reference such as `AthenaCharacter:CID_123`.
    if let Some((left, right)) = token.split_once(':') {
        if let Some(c) = classify_namespaced(normalize_identifier(left), right) {
            out.push(c);
        }
        // Also classify the right side on its own (for example
        // `UFortAthenaAIBotCustomizationData:Boss_Titan` or
        // `AthenaSeason:SeasonTier_900`).
        for segment in right.split(':') {
            if let Some(c) = classify_single_segment(segment) {
                out.push(c);
            }
        }
        // Companion and sidekick names belong to both the cosmetic catalog and
        // the gameplay sidekick list.
        let lower = token.to_ascii_lowercase();
        let is_companion = lower.contains("companion_") || lower.contains("cosmeticcompanion:");
        let is_sidekick = lower.contains("sidekick_") || lower.contains("petstimulibank");
        if (is_companion || is_sidekick)
            && !out
                .iter()
                .any(|c| matches!(c.category, Category::Sidekicks))
        {
            let right_clean = normalize_identifier(right.split(':').next().unwrap_or(right));
            let id = right_clean
                .split_once('_')
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_else(|| right_clean.to_string());
            if let Some(c) = candidate(
                Category::Sidekicks,
                &id,
                "Sidekick",
                Some("CosmeticCompanion"),
            ) {
                out.push(c);
            }
        }
    }

    // Asset paths: inspect each path segment as its own token.
    let segments: Vec<&str> = token.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let names: Vec<&str> = if segments.len() > 1 {
        segments
    } else {
        vec![token]
    };

    for segment in names {
        // Object paths often carry a class suffix after a dot: `Foo.Foo_C`.
        let subsegments: Vec<&str> = segment.split('.').filter(|s| !s.is_empty()).collect();
        for s in subsegments {
            if let Some(c) = classify_single_segment(s) {
                out.push(c);
            }
        }
    }
    out
}

fn classify_single_segment(seg: &str) -> Option<Candidate> {
    let seg = normalize_identifier(seg);
    if seg.len() < 4 || seg.len() > MAX_TOKEN_LEN {
        return None;
    }
    if let Some((left, right)) = seg.split_once(':') {
        return classify_namespaced(left, right);
    }
    let lower = seg.to_ascii_lowercase();
    if lower.ends_with(".uasset") || lower.ends_with(".uexp") || lower.ends_with(".ubulk") {
        return None;
    }

    // ---- Cosmetics ----
    let cosmetic_prefixes: [(&str, &str, &str); 11] = [
        ("CID_", "AthenaCharacter", "AthenaCharacter"),
        ("BID_", "AthenaBackpack", "AthenaBackpack"),
        ("Pickaxe_", "AthenaPickaxe", "AthenaPickaxe"),
        ("EID_", "AthenaDance", "AthenaDance"),
        ("Wrap_", "AthenaItemWrap", "AthenaItemWrap"),
        ("Glider_", "AthenaGlider", "AthenaGlider"),
        (
            "Contrail_",
            "AthenaSkyDiveContrail",
            "AthenaSkyDiveContrail",
        ),
        ("Shoes_", "CosmeticShoes", "CosmeticShoes"),
        ("SparksSong_", "SparksSong", "SparksSong"),
        ("Companion_", "CosmeticCompanion", "CosmeticCompanion"),
        ("Sidekick_", "CosmeticCompanion", "CosmeticCompanion"),
    ];
    for (prefix, kind, template_prefix) in cosmetic_prefixes {
        if seg.starts_with(prefix) && seg.len() > prefix.len() + 1 {
            return candidate(Category::Cosmetics, seg, kind, Some(template_prefix));
        }
    }
    for (keyword, kind, template_prefix) in [
        ("AthenaCharacter", "AthenaCharacter", "AthenaCharacter"),
        ("AthenaBackpack", "AthenaBackpack", "AthenaBackpack"),
        ("AthenaPickaxe", "AthenaPickaxe", "AthenaPickaxe"),
        ("AthenaDance", "AthenaDance", "AthenaDance"),
        ("AthenaItemWrap", "AthenaItemWrap", "AthenaItemWrap"),
        ("AthenaGlider", "AthenaGlider", "AthenaGlider"),
        (
            "AthenaSkyDiveContrail",
            "AthenaSkyDiveContrail",
            "AthenaSkyDiveContrail",
        ),
        ("CosmeticShoes", "CosmeticShoes", "CosmeticShoes"),
        ("SparksSong", "SparksSong", "SparksSong"),
        (
            "CosmeticCompanion",
            "CosmeticCompanion",
            "CosmeticCompanion",
        ),
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            // Avoid treating bare container folder names as items.
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return candidate(Category::Cosmetics, seg, kind, Some(template_prefix));
            }
        }
    }

    // ---- Passes ----
    if seg.starts_with("AthenaSeason")
        && (seg.starts_with("AthenaSeasonItemDefinition")
            || seg.starts_with("AthenaSeason_")
            || seg.starts_with("AthenaSeason-"))
        && has_suffix(seg, "AthenaSeason".len())
    {
        return candidate(
            Category::Passes,
            seg,
            "AthenaSeasonItemDefinition",
            Some("AthenaSeason"),
        );
    }
    for keyword in ["SeasonPass", "BattlePass", "RewardTrack"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return candidate(
                    Category::Passes,
                    seg,
                    "AthenaSeasonItemDefinition",
                    Some("AthenaSeason"),
                );
            }
        }
    }
    if (seg.starts_with("Tier_") || seg.contains("_Tier_") || seg.ends_with("_Tier"))
        && seg.chars().any(|c| c.is_ascii_digit())
    {
        return candidate(
            Category::Passes,
            seg,
            "AthenaSeasonItemDefinition",
            Some("AthenaSeason"),
        );
    }

    // ---- Storefront ----
    for keyword in [
        "FortCatalogOffer",
        "FortMtxOfferData",
        "CatalogOffer",
        "Storefront",
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let kind = if keyword == "FortMtxOfferData" {
                    "FortMtxOfferData"
                } else {
                    "FortCatalogOffer"
                };
                return candidate(Category::Storefront, seg, kind, None);
            }
        }
    }
    if (seg.starts_with("Bundle_")
        || seg.contains("_Bundle")
        || seg.ends_with("Bundle") && seg.len() > 8)
        && seg.chars().any(|c| c.is_ascii_digit() || c == '_')
    {
        return candidate(Category::Storefront, seg, "FortCatalogOffer", None);
    }

    // ---- Weapons / world items ----
    if seg.starts_with("WID_") && seg.len() > 5 {
        return candidate(
            Category::Weapons,
            seg,
            "UFortWeaponItemDefinition",
            Some("WorldItem"),
        );
    }
    for keyword in [
        "UFortWeaponRangedItemDefinition",
        "UFortWeaponMeleeItemDefinition",
        "UFortWeaponItemDefinition",
        "UFortWorldItemDefinition",
        "FortWeapon",
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let kind = if keyword.contains("WorldItem") {
                    "UFortWorldItemDefinition"
                } else {
                    "UFortWeaponItemDefinition"
                };
                return candidate(Category::Weapons, seg, kind, Some("WorldItem"));
            }
        }
    }

    // ---- Bots and bosses ----
    for keyword in [
        "UFortAthenaAIBotCustomizationData",
        "BotCustomization",
        "AthenaAIBot",
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return candidate(
                    Category::Bots,
                    seg,
                    "UFortAthenaAIBotCustomizationData",
                    None,
                );
            }
        }
    }
    if (seg.starts_with("Bot_") || seg.starts_with("Bot-") || seg.starts_with("BotCustomization_"))
        && seg.len() > 5
    {
        return candidate(
            Category::Bots,
            seg,
            "UFortAthenaAIBotCustomizationData",
            None,
        );
    }
    if (seg.starts_with("Boss_") || seg.starts_with("BOSS_") || seg.starts_with("Boss-"))
        && seg.len() > 6
    {
        return candidate(
            Category::Bosses,
            seg,
            "UFortAthenaAIBotCustomizationData",
            None,
        );
    }
    if seg.contains("Boss")
        && seg.len() > 8
        && (seg.contains('_') || seg.contains('-') || seg.chars().any(|c| c.is_ascii_digit()))
    {
        return candidate(
            Category::Bosses,
            seg,
            "UFortAthenaAIBotCustomizationData",
            None,
        );
    }

    // ---- Vehicles ----
    for keyword in [
        "RebootVan",
        "GolfCart",
        "Helicopter",
        "Vehicle",
        "Valet",
        "Boat",
        "Plane",
        "Tank",
        "Train",
        "ATK",
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return candidate(Category::Vehicles, seg, "Vehicle", None);
            }
        }
    }

    // ---- Sidekicks ----
    for keyword in ["UFortPetStimuliBank", "PetStimuliBank", "Sidekick"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                return candidate(
                    Category::Sidekicks,
                    seg,
                    "Sidekick",
                    Some("CosmeticCompanion"),
                );
            }
        }
    }
    if seg.starts_with("Companion_") && seg.len() > 10 {
        return candidate(
            Category::Sidekicks,
            seg,
            "Sidekick",
            Some("CosmeticCompanion"),
        );
    }

    // ---- Gameplay abilities ----
    if seg.starts_with("GA_") && seg.len() > 4 {
        return candidate(
            Category::Abilities,
            seg,
            "GameplayAbility",
            Some("GameplayAbility"),
        );
    }
    for keyword in ["AbilitySet", "GameplayAbility"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_')
                || rest.starts_with('-')
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
                || rest.starts_with("BP")
            {
                return candidate(
                    Category::Abilities,
                    seg,
                    "GameplayAbility",
                    Some("GameplayAbility"),
                );
            }
        }
    }
    if seg.starts_with("Wingsuit") && has_suffix(seg, "Wingsuit".len()) {
        return candidate(
            Category::Abilities,
            seg,
            "GameplayAbility",
            Some("GameplayAbility"),
        );
    }
    if seg == "Athena_SelfRevive" || seg.starts_with("Athena_SelfRevive_") {
        return candidate(
            Category::Abilities,
            seg,
            "UFortWorldItemDefinition",
            Some("Athena_SelfRevive"),
        );
    }
    None
}

struct ScanCollector {
    seen: BTreeMap<&'static str, BTreeSet<String>>,
    total: usize,
    manifest: AutoUpdateManifest,
}

impl ScanCollector {
    fn new(manifest: AutoUpdateManifest) -> Self {
        let mut seen = BTreeMap::new();
        for cat in [
            "cosmetics",
            "passes",
            "storefront",
            "weapons",
            "bots",
            "bosses",
            "vehicles",
            "sidekicks",
            "abilities",
        ] {
            seen.insert(cat, BTreeSet::new());
        }
        let mut collector = Self {
            seen,
            total: 0,
            manifest,
        };
        // Reset the manifest first, then seed de-dup sets from the old manifest
        // so old entries are kept in the fresh output.
        let old = std::mem::take(&mut collector.manifest);
        collector.manifest = AutoUpdateManifest {
            schema: SCHEMA_VERSION,
            updated_at: old.updated_at,
            build_version: old.build_version,
            aes_key_count: old.aes_key_count,
            aes_key_files: old.aes_key_files,
            source_dirs: old.source_dirs,
            files: AutoUpdateFileStats::default(),
            cosmetics: Vec::new(),
            passes: Vec::new(),
            storefront: Vec::new(),
            gameplay: AutoGameplayAssets::default(),
            counts: BTreeMap::new(),
            file_cache: old.file_cache,
            scanned_dirs: Vec::new(),
        };
        for asset in old.cosmetics {
            collector.insert_existing("cosmetics", asset);
        }
        for asset in old.passes {
            collector.insert_existing("passes", asset);
        }
        for asset in old.storefront {
            collector.insert_existing("storefront", asset);
        }
        for (cat, assets) in [
            ("weapons", old.gameplay.weapons),
            ("bots", old.gameplay.bots),
            ("bosses", old.gameplay.bosses),
            ("vehicles", old.gameplay.vehicles),
            ("sidekicks", old.gameplay.sidekicks),
            ("abilities", old.gameplay.abilities),
        ] {
            for asset in assets {
                collector.insert_existing(cat, asset);
            }
        }
        collector
    }

    fn insert_existing(&mut self, category: &'static str, asset: AutoAsset) {
        if asset.id.is_empty() {
            return;
        }
        if self
            .seen
            .get_mut(category)
            .is_some_and(|s| s.insert(asset.id.clone()))
        {
            self.push(category, asset);
            self.total += 1;
        }
    }

    fn push(&mut self, category: &'static str, asset: AutoAsset) {
        match category {
            "cosmetics" => self.manifest.cosmetics.push(asset),
            "passes" => self.manifest.passes.push(asset),
            "storefront" => self.manifest.storefront.push(asset),
            "weapons" => self.manifest.gameplay.weapons.push(asset),
            "bots" => self.manifest.gameplay.bots.push(asset),
            "bosses" => self.manifest.gameplay.bosses.push(asset),
            "vehicles" => self.manifest.gameplay.vehicles.push(asset),
            "sidekicks" => self.manifest.gameplay.sidekicks.push(asset),
            "abilities" => self.manifest.gameplay.abilities.push(asset),
            _ => {}
        }
    }

    fn category_key(category: Category) -> &'static str {
        match category {
            Category::Cosmetics => "cosmetics",
            Category::Passes => "passes",
            Category::Storefront => "storefront",
            Category::Weapons => "weapons",
            Category::Bots => "bots",
            Category::Bosses => "bosses",
            Category::Vehicles => "vehicles",
            Category::Sidekicks => "sidekicks",
            Category::Abilities => "abilities",
        }
    }

    fn add_candidate(&mut self, cand: Candidate, path: &str, source: &str) {
        if self.total >= MAX_ASSETS {
            return;
        }
        let key = Self::category_key(cand.category);
        let Some(set) = self.seen.get_mut(key) else {
            return;
        };
        if set.contains(&cand.id) {
            return;
        }
        if set.len() >= MAX_ASSETS {
            return;
        }
        set.insert(cand.id.clone());
        self.total += 1;
        self.push(
            key,
            AutoAsset {
                name: cand.id.clone(),
                id: cand.id,
                kind: cand.kind,
                template_id: cand.template_id,
                path: path.to_string(),
                source: source.to_string(),
            },
        );
    }

    fn feed_text(&mut self, text: &str, path: &str, source: &str) {
        if self.total >= MAX_ASSETS {
            return;
        }
        // Bound per-run work; tokens longer than MAX_TOKEN_LEN are ignored.
        let mut token = String::new();
        let flush = |token: &mut String, collector: &mut ScanCollector| {
            if token.len() >= 4 && token.len() <= MAX_TOKEN_LEN * 2 {
                for cand in classify_token(token) {
                    collector.add_candidate(cand, path, source);
                }
            }
            token.clear();
        };
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | '\\' | ':') {
                if token.len() <= MAX_TOKEN_LEN * 2 {
                    token.push(ch);
                }
            } else {
                flush(&mut token, self);
                if self.total >= MAX_ASSETS {
                    return;
                }
            }
        }
        flush(&mut token, self);
    }
}

fn hex_key(key: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in key {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Open a pak with version guessing. `unpak::Pak::new_any` stops early on some
/// I/O errors (for example tiny files where a high-version footer seek is
/// before the start of the file), so retry each known version explicitly.
fn open_pak_with_key(path: &Path, key: Option<&[u8]>) -> Option<unpak::Pak> {
    let guessed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        unpak::Pak::new_any(path, key)
    }));
    if let Ok(Ok(pak)) = guessed {
        return Some(pak);
    }
    for version in unpak::Version::iter().rev() {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            unpak::Pak::new(path, version, key)
        }));
        if let Ok(Ok(pak)) = result {
            return Some(pak);
        }
    }
    None
}

/// Open a `.pak` with `unpak` (all UE4/UE5 index versions, AES-256 encrypted
/// index supported). Returns the entry paths and whether an AES key was used.
fn scan_pak_index(path: &Path, keys: &[[u8; 32]]) -> (Vec<String>, bool) {
    // Try without a key first: an unencrypted index opens without a key and
    // must not be counted in decrypted_pak when key files happen to exist.
    for (key, uses_key) in
        std::iter::once((None, false)).chain(keys.iter().map(|k| (Some(k), true)))
    {
        if let Some(pak) = open_pak_with_key(path, key.map(|k| k.as_slice())) {
            let mut entries = pak.entries();
            entries.sort();
            entries.dedup();
            return (entries, uses_key);
        }
    }
    (Vec::new(), false)
}

/// Parse a boolean opt-in flag. Only `1`, `true`, `yes` and `on` enable it.
fn env_flag_enabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true") | Some("yes") | Some("on")
    )
}

/// retoc has no stdin, environment or key-file option: `--aes-key` is the only
/// key input and it is visible in process listings. Do not pass any AES key to
/// retoc unless the operator explicitly opts in with
/// `PROJECTR_RETOC_ALLOW_ARGV_KEY=1`.
fn retoc_key_argv_allowed_from(value: Option<&str>) -> bool {
    env_flag_enabled(value)
}

fn retoc_key_argv_allowed() -> bool {
    retoc_key_argv_allowed_from(
        std::env::var("PROJECTR_RETOC_ALLOW_ARGV_KEY")
            .ok()
            .as_deref(),
    )
}

/// Searching PATH is disabled by default so a planted `retoc` cannot receive
/// containers or keys. Set `PROJECTR_RETOC_ALLOW_PATH=1` to opt in.
fn retoc_path_lookup_allowed_from(value: Option<&str>) -> bool {
    env_flag_enabled(value)
}

/// Return a canonical, absolute path to an existing file. Relative paths and
/// unresolved symlinks are rejected so the sidecar location is unambiguous.
fn trusted_retoc_path(candidate: &Path) -> Option<PathBuf> {
    if !candidate.is_absolute() || !candidate.is_file() {
        return None;
    }
    let canonical = candidate.canonicalize().ok()?;
    canonical.is_file().then_some(canonical)
}

fn find_retoc_on_path() -> Option<PathBuf> {
    let raw = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&raw) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let dir = if dir.is_absolute() {
            dir
        } else {
            std::env::current_dir().ok()?.join(dir)
        };
        for name in ["retoc", "retoc.exe"] {
            if let Some(path) = trusted_retoc_path(&dir.join(name)) {
                return Some(path);
            }
        }
    }
    None
}

fn retoc_binary() -> Option<PathBuf> {
    static BIN: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    BIN.get_or_init(|| {
        if let Ok(configured) = std::env::var("PROJECTR_RETOC") {
            let trimmed = configured.trim();
            if !trimmed.is_empty() {
                if let Some(path) = trusted_retoc_path(Path::new(trimmed)) {
                    return Some(path);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                for name in ["retoc", "retoc.exe"] {
                    if let Some(path) = trusted_retoc_path(&parent.join(name)) {
                        return Some(path);
                    }
                }
            }
        }
        let allow_path = retoc_path_lookup_allowed_from(
            std::env::var("PROJECTR_RETOC_ALLOW_PATH").ok().as_deref(),
        );
        if allow_path {
            return find_retoc_on_path();
        }
        None
    })
    .clone()
}

/// Total time budget for all retoc attempts in one manifest scan. A hung or
/// failing sidecar cannot stall a scan for hours.
#[derive(Debug, Clone)]
struct RetocBudget {
    remaining: Duration,
}

impl RetocBudget {
    fn new(total_secs: u64) -> Self {
        Self {
            remaining: Duration::from_secs(total_secs.min(MAX_RETOC_BUDGET_SECS)),
        }
    }

    fn from_env() -> Self {
        let secs = std::env::var("PROJECTR_RETOC_BUDGET_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_RETOC_BUDGET_SECS);
        Self::new(secs)
    }

    fn is_exhausted(&self) -> bool {
        self.remaining.is_zero()
    }

    fn next_timeout(&self) -> Duration {
        self.remaining.min(RETOC_ATTEMPT_TIMEOUT)
    }

    fn charge(&mut self, elapsed: Duration) {
        self.remaining = self.remaining.saturating_sub(elapsed);
    }
}

/// Private temporary directory for one retoc invocation. It is removed when
/// dropped, including on spawn errors and timeouts.
struct RetocTempDir {
    path: PathBuf,
}

static RETOC_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static SCAN_CACHE_HITS: AtomicU64 = AtomicU64::new(0);

impl RetocTempDir {
    fn new() -> Option<Self> {
        let base = std::env::temp_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        for _ in 0..8 {
            let seq = RETOC_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!(
                "projectr_retoc_{}_{}_{}",
                std::process::id(),
                stamp,
                seq
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Some(Self { path }),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            }
        }
        None
    }

    fn create_private_file(&self, name: &str) -> Option<fs::File> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(self.path.join(name)).ok()
    }

    fn read_file(&self, name: &str) -> String {
        fs::read_to_string(self.path.join(name)).unwrap_or_default()
    }
}

impl Drop for RetocTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

enum RetocRun {
    Output(Vec<String>),
    Failed,
    TimedOut,
}

/// Call `retoc [--aes-key KEY] list --path <utoc>` with a bounded timeout.
/// Key material is never placed in stdout/stderr files, and temporary files
/// live in a private directory that is removed on return.
fn run_retoc_list(bin: &Path, utoc: &Path, key: Option<&[u8; 32]>, timeout: Duration) -> RetocRun {
    let Some(temp) = RetocTempDir::new() else {
        return RetocRun::Failed;
    };
    let (Some(out_file), Some(err_file)) = (
        temp.create_private_file("stdout"),
        temp.create_private_file("stderr"),
    ) else {
        return RetocRun::Failed;
    };
    let mut cmd = Command::new(bin);
    if let Some(key) = key {
        cmd.arg("--aes-key").arg(hex_key(key));
    }
    cmd.arg("list")
        .arg("--path")
        .arg(utoc)
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file));
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(_) => return RetocRun::Failed,
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return RetocRun::Failed;
                }
                let stdout = temp.read_file("stdout");
                return RetocRun::Output(
                    stdout
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .map(str::to_string)
                        .collect(),
                );
            }
            Ok(None) => {}
            Err(_) => return RetocRun::Failed,
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return RetocRun::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// List a `.utoc` directory index with the optional `retoc` sidecar.
/// Returns `(Some(paths), used_key)` on success, `(None, false)` when `retoc`
/// is missing or cannot open the container. The no-key attempt runs first so
/// unencrypted containers are never counted as decrypted. Key attempts require
/// an explicit `PROJECTR_RETOC_ALLOW_ARGV_KEY=1` opt-in and share one time
/// budget across the whole scan.
fn scan_utoc_index(
    path: &Path,
    keys: &[[u8; 32]],
    budget: &mut RetocBudget,
) -> (Option<Vec<String>>, bool) {
    let Some(bin) = retoc_binary() else {
        return (None, false);
    };
    let mut attempts: Vec<Option<&[u8; 32]>> = vec![None];
    if retoc_key_argv_allowed() {
        attempts.extend(keys.iter().map(Some));
    }
    for (index, key) in attempts.into_iter().enumerate() {
        if budget.is_exhausted() {
            return (None, false);
        }
        let timeout = budget.next_timeout();
        let start = Instant::now();
        match run_retoc_list(&bin, path, key, timeout) {
            RetocRun::Output(mut lines) => {
                budget.charge(start.elapsed());
                lines.sort();
                lines.dedup();
                return (Some(lines), index > 0);
            }
            RetocRun::Failed => {
                budget.charge(start.elapsed());
            }
            RetocRun::TimedOut => {
                budget.charge(start.elapsed().max(timeout));
                // Do not retry this container with more keys after a timeout.
                return (None, false);
            }
        }
    }
    (None, false)
}

fn archive_seed_candidates(manifest: &AutoUpdateManifest) -> Vec<String> {
    let mut seeds = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_asset = |asset: &AutoAsset| {
        if !asset.id.trim().is_empty() && seen.insert(asset.id.clone()) {
            seeds.push(asset.id.clone());
        }
        if let Some(template_id) = &asset.template_id {
            if !template_id.trim().is_empty() && seen.insert(template_id.clone()) {
                seeds.push(template_id.clone());
            }
        }
        if !asset.path.trim().is_empty() && seen.insert(asset.path.clone()) {
            seeds.push(asset.path.clone());
        }
    };
    for asset in manifest
        .cosmetics
        .iter()
        .chain(manifest.passes.iter())
        .chain(manifest.storefront.iter())
        .chain(manifest.gameplay.weapons.iter())
        .chain(manifest.gameplay.bots.iter())
        .chain(manifest.gameplay.bosses.iter())
        .chain(manifest.gameplay.vehicles.iter())
        .chain(manifest.gameplay.sidekicks.iter())
        .chain(manifest.gameplay.abilities.iter())
    {
        push_asset(asset);
    }
    seeds
}

fn fingerprint_from_metadata(meta: &fs::Metadata) -> Option<AutoUpdateFileFingerprint> {
    if !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok()?;
    let since_epoch = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(AutoUpdateFileFingerprint {
        len: meta.len(),
        modified_secs: Some(since_epoch.as_secs()),
        modified_nanos: since_epoch.subsec_nanos(),
    })
}

fn cache_entry_reusable(
    entry: &AutoUpdateScanCacheEntry,
    fingerprint: &AutoUpdateFileFingerprint,
    force_rescan: bool,
) -> bool {
    !force_rescan && entry.fingerprint == *fingerprint && entry.fingerprint.modified_secs.is_some()
}

fn filename_tokens(path: &Path) -> Vec<String> {
    let mut tokens = Vec::new();
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        tokens.push(name.to_string());
        if let Some((stem, _)) = name.rsplit_once('.') {
            tokens.push(stem.to_string());
        }
    }
    if let Some(parent) = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    {
        tokens.push(parent.to_string());
    }
    tokens
}

/// Scan source directories and merge hits with an existing manifest (if any).
pub fn scan_auto_update_manifest(
    build_version: &str,
    source_dirs: &[PathBuf],
    previous: Option<&AutoUpdateManifest>,
) -> AutoUpdateManifest {
    let previous = previous.cloned().unwrap_or_default();
    let previous_cache = previous.file_cache.clone();
    let archive_options = crate::archive::ArchiveScanOptions {
        extra_candidates: archive_seed_candidates(&previous),
        ..crate::archive::ArchiveScanOptions::default()
    };
    let mut new_cache: BTreeMap<String, AutoUpdateScanCacheEntry> = BTreeMap::new();
    let mut collector = ScanCollector::new(previous.clone());

    let mut dirs: Vec<String> = previous.source_dirs.clone();
    for dir in source_dirs {
        let display = dir.to_string_lossy().to_string();
        if !dirs.contains(&display) {
            dirs.push(display);
        }
    }
    collector.manifest.source_dirs = dirs;
    collector.manifest.scanned_dirs = source_dirs
        .iter()
        .map(|dir| dir.to_string_lossy().to_string())
        .collect();
    collector.manifest.build_version = if build_version.trim().is_empty() {
        previous.build_version.clone()
    } else {
        build_version.trim().to_string()
    };
    collector.manifest.aes_key_count = previous.aes_key_count;
    collector.manifest.aes_key_files = previous.aes_key_files.clone();
    collector.manifest.files = AutoUpdateFileStats::default();

    let files = collect_source_files(source_dirs, MAX_FILES);

    // Pass 1: collect AES-256 keys from `aes_keys.json` / `*.aes` in memory.
    // Key files are tiny, so they are always read; their fingerprints only decide
    // whether unchanged encrypted containers need to be rescanned.
    let mut aes_keys: Vec<[u8; 32]> = Vec::new();
    let mut current_key_files: BTreeSet<String> = BTreeSet::new();
    let mut keys_changed = false;
    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !is_aes_key_file(&name) {
            continue;
        }
        let path_str = path.to_string_lossy().to_string();
        current_key_files.insert(path_str.clone());
        let meta = fs::metadata(path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let fingerprint = meta.as_ref().and_then(fingerprint_from_metadata);
        let unchanged = fingerprint.as_ref().is_some_and(|fp| {
            fp.modified_secs.is_some()
                && previous_cache
                    .get(&path_str)
                    .is_some_and(|entry| entry.fingerprint == *fp)
        });
        if !unchanged {
            keys_changed = true;
        }
        if let Some(fp) = fingerprint {
            new_cache.insert(
                path_str.clone(),
                AutoUpdateScanCacheEntry {
                    fingerprint: fp,
                    ..Default::default()
                },
            );
        }
        let sample = read_scan_sample(path, size.min(MAX_SCAN_BYTES_PER_FILE));
        let count = count_aes_keys(&sample);
        if count > 0 {
            collector.manifest.aes_key_count = collector.manifest.aes_key_count.max(count);
        } else if name.to_ascii_lowercase().ends_with(".aes") && size > 0 {
            collector.manifest.aes_key_count = collector.manifest.aes_key_count.max(1);
        }
        for key in extract_aes_keys(&sample) {
            if !aes_keys.contains(&key) {
                aes_keys.push(key);
            }
        }
        if !collector.manifest.aes_key_files.contains(&path_str) {
            collector.manifest.aes_key_files.push(path_str.clone());
        }
    }
    // A removed key file can unlock/lock different containers, so invalidate
    // cached container results when the key-file set shrinks too.
    if !keys_changed {
        for old_path in previous_cache.keys() {
            if current_key_files.contains(old_path) {
                continue;
            }
            let old_name = Path::new(old_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if is_aes_key_file(old_name) {
                keys_changed = true;
                break;
            }
        }
    }
    let mut retoc_budget = RetocBudget::from_env();

    // Pass 2: scan containers (decrypted directory indexes first) and text files.
    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let path_str = path.to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();

        if is_scan_container(&name) {
            collector.manifest.files.total += 1;
            if lower.ends_with(".pak") {
                collector.manifest.files.pak += 1;
            } else if lower.ends_with(".utoc") {
                collector.manifest.files.utoc += 1;
            } else if lower.ends_with(".ucas") {
                collector.manifest.files.ucas += 1;
            }
        }

        for token in filename_tokens(path) {
            for cand in classify_token(&token) {
                collector.add_candidate(cand, &path_str, "filename");
            }
        }

        let scan_body = is_scan_container(&name) || is_scan_text(&name);
        if !scan_body || collector.total >= MAX_ASSETS {
            continue;
        }
        let meta = fs::metadata(path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let fingerprint = meta.as_ref().and_then(fingerprint_from_metadata);

        // Incremental scan: reuse the previous result when size and mtime are
        // unchanged. Container indexes are invalidated when AES key files change.
        let cached = fingerprint.as_ref().and_then(|fp| {
            previous_cache.get(&path_str).filter(|entry| {
                let force_rescan = keys_changed
                    && (lower.ends_with(".pak")
                        || lower.ends_with(".utoc")
                        || is_aes_key_file(&name));
                cache_entry_reusable(entry, fp, force_rescan)
            })
        });
        if let Some(entry) = cached {
            #[cfg(test)]
            SCAN_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
            collector.manifest.files.scanned += usize::from(entry.scanned);
            collector.manifest.files.decrypted_pak += usize::from(entry.decrypted_pak);
            collector.manifest.files.decrypted_utoc += usize::from(entry.decrypted_utoc);
            new_cache.insert(path_str.clone(), entry.clone());
            continue;
        }
        if size > 2 * 1024 * 1024 * 1024 {
            // Skip absurdly large containers beyond the scan budget.
            if let Some(fp) = fingerprint {
                new_cache.insert(
                    path_str.clone(),
                    AutoUpdateScanCacheEntry {
                        fingerprint: fp,
                        ..Default::default()
                    },
                );
            }
            continue;
        }

        let mut indexed = false;
        let mut decrypted_pak = false;
        let mut decrypted_utoc = false;
        let mut scanned = false;
        if lower.ends_with(".pak") {
            let (entries, used_key) = scan_pak_index(path, &aes_keys);
            if !entries.is_empty() {
                indexed = true;
                if used_key {
                    decrypted_pak = true;
                    collector.manifest.files.decrypted_pak += 1;
                }
                for entry in entries {
                    collector.feed_text(&entry, &path_str, "pak-index");
                    if collector.total >= MAX_ASSETS {
                        break;
                    }
                }
            }
        } else if lower.ends_with(".utoc") {
            let (entries, used_key) = scan_utoc_index(path, &aes_keys, &mut retoc_budget);
            if let Some(entries) = entries {
                indexed = true;
                if used_key {
                    decrypted_utoc = true;
                    collector.manifest.files.decrypted_utoc += 1;
                }
                for entry in entries {
                    collector.feed_text(&entry, &path_str, "utoc-index");
                    if collector.total >= MAX_ASSETS {
                        break;
                    }
                }
            }
        }
        // Safe built-in archive pipeline. Corrupt entries/blocks are logged by
        // the scanner and skipped; an unsupported archive leaves the existing
        // unpak/retoc results untouched.
        if lower.ends_with(".pak") || lower.ends_with(".utoc") {
            if let Ok(scan) = crate::archive::scan_archive_path(path, &aes_keys, &archive_options) {
                if scan.entries_scanned > 0 {
                    indexed = true;
                }
                for item in &scan.items {
                    collector.feed_text(&item.text, &path_str, "archive-scan");
                    if collector.total >= MAX_ASSETS {
                        break;
                    }
                }
            }
        }

        let sample = if size > 0 {
            read_scan_sample(path, size)
        } else {
            Vec::new()
        };
        if is_scan_container(&name) && !indexed {
            collector.manifest.files.scanned += 1;
            scanned = true;
        }
        if !sample.is_empty() {
            let source = if is_scan_container(&name) {
                "pak-strings"
            } else {
                "file-strings"
            };
            for run in extract_ascii_runs(&sample) {
                collector.feed_text(&run, &path_str, source);
                if collector.total >= MAX_ASSETS {
                    break;
                }
            }
            if collector.total < MAX_ASSETS {
                for run in extract_utf16le_runs(&sample) {
                    collector.feed_text(&run, &path_str, source);
                    if collector.total >= MAX_ASSETS {
                        break;
                    }
                }
            }
        }
        // A .utoc that did not index (missing retoc, key opt-in off, timeout,
        // or exhausted budget) must not be cached as final. Leaving it out lets
        // the next scan retry it with a fresh budget.
        let skip_cache = lower.ends_with(".utoc") && !indexed;
        if let (Some(fp), false) = (fingerprint, skip_cache) {
            new_cache.insert(
                path_str.clone(),
                AutoUpdateScanCacheEntry {
                    fingerprint: fp,
                    scanned,
                    decrypted_pak,
                    decrypted_utoc,
                },
            );
        }
    }

    collector.manifest.file_cache = new_cache;
    if collector.manifest.build_version.is_empty() {
        collector.manifest.build_version = "44.10".to_string();
    }
    collector.manifest.updated_at = Utc::now().to_rfc3339();
    collector.manifest.aes_key_files.sort();
    collector.manifest.aes_key_files.dedup();
    collector.manifest.source_dirs.sort();
    collector.manifest.source_dirs.dedup();
    recount_manifest(&mut collector.manifest);
    collector.manifest
}

/// Merge two manifests, keeping union of assets (fresh entries win on id clashes).
pub fn merge_manifests(
    previous: Option<&AutoUpdateManifest>,
    fresh: AutoUpdateManifest,
) -> AutoUpdateManifest {
    let Some(previous) = previous else {
        let mut fresh = fresh;
        fresh.updated_at = Utc::now().to_rfc3339();
        recount_manifest(&mut fresh);
        return fresh;
    };
    let mut merged = previous.clone();
    if !fresh.build_version.trim().is_empty() {
        merged.build_version = fresh.build_version.trim().to_string();
    }
    merged.schema = SCHEMA_VERSION;
    merged.updated_at = Utc::now().to_rfc3339();
    merged.aes_key_count = merged.aes_key_count.max(fresh.aes_key_count);
    for file in fresh.aes_key_files {
        if !merged.aes_key_files.contains(&file) {
            merged.aes_key_files.push(file);
        }
    }
    for dir in fresh.source_dirs {
        if !merged.source_dirs.contains(&dir) {
            merged.source_dirs.push(dir);
        }
    }
    if fresh.files.total > 0 {
        merged.files = fresh.files;
    }
    merge_category(&mut merged.cosmetics, fresh.cosmetics);
    merge_category(&mut merged.passes, fresh.passes);
    merge_category(&mut merged.storefront, fresh.storefront);
    merge_category(&mut merged.gameplay.weapons, fresh.gameplay.weapons);
    merge_category(&mut merged.gameplay.bots, fresh.gameplay.bots);
    merge_category(&mut merged.gameplay.bosses, fresh.gameplay.bosses);
    merge_category(&mut merged.gameplay.vehicles, fresh.gameplay.vehicles);
    merge_category(&mut merged.gameplay.sidekicks, fresh.gameplay.sidekicks);
    merge_category(&mut merged.gameplay.abilities, fresh.gameplay.abilities);
    // Keep previous cache entries only for files that still exist and were not
    // covered by the fresh scan (for example a previously scanned source dir
    // that this run did not walk). Fresh entries win. Deleted files are pruned,
    // and a path the fresh scan covered but did not cache (such as a .utoc that
    // timed out or had no retoc) is left out so the next scan retries it.
    let fresh_scanned_dirs = fresh.scanned_dirs;
    let mut cache = fresh.file_cache;
    for (path, entry) in std::mem::take(&mut merged.file_cache) {
        if cache.contains_key(&path) {
            continue;
        }
        let file_path = Path::new(&path);
        if !file_path.is_file() {
            continue;
        }
        if !fresh_scanned_dirs.is_empty()
            && fresh_scanned_dirs
                .iter()
                .any(|dir| file_path.starts_with(dir))
        {
            continue;
        }
        cache.insert(path, entry);
    }
    merged.file_cache = cache;
    merged.aes_key_files.sort();
    merged.source_dirs.sort();
    recount_manifest(&mut merged);
    merged
}

fn merge_category(target: &mut Vec<AutoAsset>, incoming: Vec<AutoAsset>) {
    let mut index: BTreeMap<String, usize> = target
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    for asset in incoming {
        if asset.id.is_empty() {
            continue;
        }
        if let Some(&existing) = index.get(&asset.id) {
            target[existing] = asset;
        } else {
            index.insert(asset.id.clone(), target.len());
            target.push(asset);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cosmetics_weapons_bots_vehicles_abilities() {
        let ids = |t: &str| {
            classify_token(t)
                .into_iter()
                .map(|c| (c.id, c.kind))
                .collect::<Vec<_>>()
        };
        assert!(ids("CID_123_Athena_Commando_F_Test")
            .iter()
            .any(|(id, k)| id == "CID_123_Athena_Commando_F_Test" && k == "AthenaCharacter"));
        assert!(
            ids("/Game/Athena/Items/Cosmetics/Backpacks/BID_456_Test.BID_456_Test")
                .iter()
                .any(|(id, _)| id == "BID_456_Test")
        );
        assert!(ids("WID_Assault_Auto_Athena_SR")
            .iter()
            .any(|(_, k)| k == "UFortWeaponItemDefinition"));
        assert!(ids("Boss_StormKing")
            .iter()
            .any(|(_, k)| k == "UFortAthenaAIBotCustomizationData"));
        assert!(ids("Vehicle_RebootVan").iter().any(|(_, k)| k == "Vehicle"));
        assert!(ids("GA_Wingsuit_Glide")
            .iter()
            .any(|(_, k)| k == "GameplayAbility"));
        assert!(ids("AthenaCharacter:CID_999_Test")
            .iter()
            .any(|(id, _)| id == "CID_999_Test"));
        // Bare class names do not become assets.
        assert!(ids("AthenaCharacter").is_empty());
        assert!(ids("UFortWeaponItemDefinition").is_empty());
    }

    #[test]
    fn scans_filenames_embedded_strings_and_aes_keys() {
        let dir = std::env::temp_dir().join(format!("projectr_auto_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Paks")).unwrap();
        let pak = dir.join("Paks").join("pakchunk0-WindowsClient.pak");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(
            b"junk\0/Game/Items/CID_777_NewHero.CID_777_NewHero\0WID_NewRifle\0",
        );
        for ch in "Boss_IceKing".chars() {
            bytes.push(ch as u8);
            bytes.push(0);
        }
        fs::write(&pak, bytes).unwrap();
        fs::write(
            dir.join("aes_keys.json"),
            r#"{"mainKey":"0123456789abcdef0123456789abcdef","secondary":"fedcba9876543210fedcba9876543210"}"#,
        )
        .unwrap();
        fs::write(dir.join("AthenaSeasonItemDefinition_S44.utoc"), b"").unwrap();

        let manifest = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        assert_eq!(manifest.build_version, "45.00");
        assert_eq!(manifest.files.pak, 1);
        assert_eq!(manifest.files.utoc, 1);
        assert_eq!(manifest.files.utoc, 1);
        assert_eq!(manifest.aes_key_count, 2);
        assert!(manifest.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        assert!(manifest
            .passes
            .iter()
            .any(|a| a.id.contains("AthenaSeasonItemDefinition_S44")));
        assert!(manifest
            .gameplay
            .bosses
            .iter()
            .any(|a| a.id == "Boss_IceKing"));
        assert!(manifest
            .passes
            .iter()
            .any(|a| a.id.contains("AthenaSeasonItemDefinition_S44")));
        assert!(manifest
            .gameplay
            .weapons
            .iter()
            .any(|a| a.id == "WID_NewRifle"));

        // Merge keeps old assets when a second scan finds a different file.
        fs::remove_file(&pak).unwrap();
        let pak2 = dir.join("Paks").join("pakchunk1-WindowsClient.pak");
        fs::write(&pak2, b"CID_888_SecondHero\0").unwrap();
        let mut second = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        assert!(!second.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        second = merge_manifests(Some(&manifest), second);
        assert!(second.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        assert!(second
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_888_SecondHero"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_hex_and_base64_aes_keys() {
        let hex = "42".repeat(32);
        let from_hex = extract_aes_keys(format!("0x{hex}").as_bytes());
        assert_eq!(from_hex, vec![[0x42u8; 32]]);
        let b64 = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";
        let from_b64 = extract_aes_keys(format!("{{\"mainKey\":\"{b64}\"}}").as_bytes());
        assert_eq!(from_b64, vec![[0x42u8; 32]]);
    }

    fn build_test_pak(entries: &[&str], key: Option<[u8; 32]>) -> Vec<u8> {
        let mut index = Vec::new();
        let mount = b"C:/test/\0";
        index.extend_from_slice(&(mount.len() as i32).to_le_bytes());
        index.extend_from_slice(mount);
        index.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for entry in entries {
            let mut name = entry.as_bytes().to_vec();
            name.push(0);
            index.extend_from_slice(&(name.len() as i32).to_le_bytes());
            index.extend_from_slice(&name);
            index.extend_from_slice(&0u64.to_le_bytes());
            index.extend_from_slice(&1u64.to_le_bytes());
            index.extend_from_slice(&1u64.to_le_bytes());
            index.extend_from_slice(&0u32.to_le_bytes());
            index.extend_from_slice(&[0u8; 20]);
            index.push(0);
            index.extend_from_slice(&0u32.to_le_bytes());
        }
        while index.len() % 16 != 0 {
            index.push(0);
        }
        let index_size = index.len() as u64;
        #[allow(deprecated)]
        // aes 0.8 re-exports generic-array 0.14 Block; upgrading AES is out of scope.
        let payload = if let Some(key) = key {
            use aes::cipher::{BlockEncrypt, KeyInit};
            let cipher = aes::Aes256::new_from_slice(&key).unwrap();
            for chunk in index.chunks_mut(16) {
                cipher.encrypt_block(aes::Block::from_mut_slice(chunk));
            }
            index
        } else {
            index
        };
        let mut pak = vec![0u8; 16];
        pak.extend_from_slice(&payload);
        pak.push(u8::from(key.is_some()));
        pak.extend_from_slice(&0x5A6F12E1u32.to_le_bytes());
        pak.extend_from_slice(&4u32.to_le_bytes());
        pak.extend_from_slice(&16u64.to_le_bytes());
        pak.extend_from_slice(&index_size.to_le_bytes());
        pak.extend_from_slice(&[0u8; 20]);
        pak
    }

    #[test]
    fn decrypts_encrypted_pak_index_with_aes_key_file() {
        let dir = std::env::temp_dir().join(format!("projectr_auto_enc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Paks")).unwrap();
        let key = [0x42u8; 32];
        let key_hex = "42".repeat(32);
        let pak = build_test_pak(
            &[
                "../../../FortniteGame/Content/Items/Cosmetics/Characters/CID_4242_EncryptedHero.uasset",
                "../../../FortniteGame/Content/Weapons/WID_EncryptedRifle.uasset",
            ],
            Some(key),
        );
        fs::write(dir.join("Paks").join("pakchunk0-WindowsClient.pak"), pak).unwrap();
        fs::write(
            dir.join("aes_keys.json"),
            format!("{{\"mainKey\":\"{key_hex}\"}}"),
        )
        .unwrap();

        let manifest = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        assert_eq!(manifest.files.decrypted_pak, 1);
        assert!(manifest
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_4242_EncryptedHero" && a.source == "pak-index"));
        assert!(manifest
            .gameplay
            .weapons
            .iter()
            .any(|a| a.id == "WID_EncryptedRifle" && a.source == "pak-index"));
        let serialized = serde_json::to_string(&manifest).unwrap();
        assert!(!serialized.contains(&key_hex));

        // Without any key file the encrypted index must stay closed.
        let no_key_dir =
            std::env::temp_dir().join(format!("projectr_auto_nokey_{}", std::process::id()));
        let _ = fs::remove_dir_all(&no_key_dir);
        fs::create_dir_all(no_key_dir.join("Paks")).unwrap();
        fs::write(
            no_key_dir.join("Paks").join("pakchunk0-WindowsClient.pak"),
            build_test_pak(
                &["../../../FortniteGame/Content/Items/CID_4243_LockedHero.uasset"],
                Some(key),
            ),
        )
        .unwrap();
        let locked = scan_auto_update_manifest("45.00", std::slice::from_ref(&no_key_dir), None);
        assert_eq!(locked.files.decrypted_pak, 0);
        assert!(!locked
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_4243_LockedHero"));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&no_key_dir);
    }

    #[test]
    fn unencrypted_pak_with_keys_is_not_counted_as_decrypted() {
        let dir = std::env::temp_dir().join(format!("projectr_auto_plain_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Paks")).unwrap();
        let key_hex = "42".repeat(32);
        let pak_path = dir.join("Paks").join("pakchunk0-WindowsClient.pak");
        fs::write(
            &pak_path,
            build_test_pak(
                &["../../../FortniteGame/Content/Items/CID_5151_PlainHero.uasset"],
                None,
            ),
        )
        .unwrap();
        fs::write(
            dir.join("aes_keys.json"),
            format!("{{\"mainKey\":\"{key_hex}\"}}"),
        )
        .unwrap();

        // Keys present: direct call must try no-key first and report uses_key=false.
        let (entries, used_key) = scan_pak_index(&pak_path, &[[0x42u8; 32]]);
        assert!(entries.iter().any(|e| e.contains("CID_5151_PlainHero")));
        assert!(!used_key);

        let manifest = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        assert_eq!(manifest.files.pak, 1);
        assert_eq!(manifest.files.decrypted_pak, 0);
        assert!(manifest
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_5151_PlainHero"));
        assert!(!serde_json::to_string(&manifest).unwrap().contains(&key_hex));

        // Second unchanged scan reuses the cache and keeps stats without a rescan.
        let hits_before = SCAN_CACHE_HITS.load(Ordering::Relaxed);
        let second =
            scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), Some(&manifest));
        assert!(SCAN_CACHE_HITS.load(Ordering::Relaxed) > hits_before);
        assert_eq!(second.files.decrypted_pak, 0);
        assert!(second
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_5151_PlainHero"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_scan_detects_changed_and_new_files() {
        let dir = std::env::temp_dir().join(format!("projectr_auto_incr_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first_path = dir.join("notes.txt");
        fs::write(&first_path, b"CID_6161_CacheHero").unwrap();
        let first = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        let first_key = first_path.to_string_lossy().to_string();
        let first_fp = first
            .file_cache
            .get(&first_key)
            .expect("cached text file")
            .fingerprint
            .clone();
        assert!(first_fp.modified_secs.is_some());
        assert!(first.cosmetics.iter().any(|a| a.id == "CID_6161_CacheHero"));

        // Unchanged file is skipped via cache.
        let hits_before = SCAN_CACHE_HITS.load(Ordering::Relaxed);
        let mut second =
            scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), Some(&first));
        assert!(SCAN_CACHE_HITS.load(Ordering::Relaxed) > hits_before);
        assert_eq!(
            second.file_cache.get(&first_key).unwrap().fingerprint,
            first_fp
        );

        // Changed file (new size) and a new file are scanned. Old assets stay
        // available through the existing union-merge behavior.
        fs::write(&first_path, b"CID_6262_ChangedHero\0CID_6363_SecondHero").unwrap();
        let added_path = dir.join("paks.ini");
        fs::write(&added_path, b"WID_CacheRifle").unwrap();
        let third = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), Some(&second));
        assert_ne!(
            third.file_cache.get(&first_key).unwrap().fingerprint,
            first_fp
        );
        assert!(third
            .file_cache
            .contains_key(&added_path.to_string_lossy().to_string()));
        assert!(merge_manifests(Some(&first), third.clone())
            .cosmetics
            .iter()
            .any(|a| a.id == "CID_6262_ChangedHero"));
        assert!(third
            .gameplay
            .weapons
            .iter()
            .any(|a| a.id == "WID_CacheRifle"));
        let _ = fs::remove_dir_all(&dir);

        // Keep second used for clarity that merge_manifests preserves the cache.
        second = merge_manifests(Some(&first), second);
        assert!(second.file_cache.contains_key(&first_key));
    }

    #[test]
    fn failed_utoc_is_rechecked_and_merge_drops_deleted_cache_entries() {
        let dir = std::env::temp_dir().join(format!("projectr_auto_utoc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let utoc_path = dir.join("broken.utoc");
        fs::write(&utoc_path, b"not a real container").unwrap();
        let utoc_key = utoc_path.to_string_lossy().to_string();

        let first = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), None);
        assert!(
            !first.file_cache.contains_key(&utoc_key),
            "failed .utoc must not be cached as final"
        );
        let second = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir), Some(&first));
        assert!(!second.file_cache.contains_key(&utoc_key));

        let mut previous = first.clone();
        previous.file_cache.insert(
            "deleted-key-file.aes".to_string(),
            AutoUpdateScanCacheEntry::default(),
        );
        // A previous entry for the covered .utoc path must not come back either.
        previous
            .file_cache
            .insert(utoc_key.clone(), AutoUpdateScanCacheEntry::default());
        let merged = merge_manifests(Some(&previous), second.clone());
        assert!(
            !merged.file_cache.contains_key("deleted-key-file.aes"),
            "deleted cache entry must be dropped"
        );
        assert!(
            !merged.file_cache.contains_key(&utoc_key),
            "covered failed .utoc must stay uncached"
        );
        assert_eq!(merged.file_cache.len(), second.file_cache.len());

        // Previous source dirs not walked by the fresh scan keep their cache
        // entries while their files still exist, and lose them once deleted.
        let dir_a = dir.join("a");
        let dir_b = dir.join("b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        let file_a = dir_a.join("notes.txt");
        let file_b = dir_b.join("notes.txt");
        fs::write(&file_a, b"CID_7171_UnchangedHero").unwrap();
        fs::write(&file_b, b"CID_7272_UnchangedHero").unwrap();
        let key_a = file_a.to_string_lossy().to_string();
        let key_b = file_b.to_string_lossy().to_string();
        let both = scan_auto_update_manifest("45.00", &[dir_a.clone(), dir_b.clone()], None);
        assert!(both.file_cache.contains_key(&key_a) && both.file_cache.contains_key(&key_b));
        let only_a = scan_auto_update_manifest("45.00", std::slice::from_ref(&dir_a), Some(&both));
        let kept = merge_manifests(Some(&both), only_a.clone());
        assert!(kept
            .source_dirs
            .iter()
            .any(|d| d == &dir_b.to_string_lossy()));
        assert!(
            kept.file_cache.contains_key(&key_b),
            "unscanned dir cache must be kept while file exists"
        );
        assert!(kept.file_cache.contains_key(&key_a));
        fs::remove_file(&file_b).unwrap();
        let pruned = merge_manifests(Some(&kept), only_a);
        assert!(
            !pruned.file_cache.contains_key(&key_b),
            "deleted file in unscanned dir must be pruned"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retoc_helpers_enforce_trusted_paths_key_opt_in_and_budget() {
        assert!(env_flag_enabled(Some("1")));
        assert!(env_flag_enabled(Some(" TRUE ")));
        assert!(env_flag_enabled(Some("yes")));
        assert!(!env_flag_enabled(Some("0")));
        assert!(!env_flag_enabled(None));
        // Keys are not put on retoc argv by default; PATH lookup is off by default.
        assert!(!retoc_key_argv_allowed_from(None));
        assert!(!retoc_key_argv_allowed_from(Some("0")));
        assert!(retoc_key_argv_allowed_from(Some("1")));
        assert!(!retoc_path_lookup_allowed_from(None));
        assert!(retoc_path_lookup_allowed_from(Some("true")));

        // Only absolute existing files are trusted sidecar paths.
        assert!(trusted_retoc_path(Path::new("retoc")).is_none());
        let temp = RetocTempDir::new().expect("private temp dir");
        let held = temp.create_private_file("stdout").expect("private file");
        drop(held);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(temp.path.join("stdout"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let dir_mode = fs::metadata(&temp.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }
        let temp_path = temp.path.clone();
        drop(temp);
        assert!(!temp_path.exists());

        assert!(RetocBudget::new(0).is_exhausted());
        let mut budget = RetocBudget::new(45);
        assert_eq!(budget.next_timeout(), Duration::from_secs(30));
        budget.charge(Duration::from_secs(20));
        assert_eq!(budget.next_timeout(), Duration::from_secs(25));
        budget.charge(Duration::from_secs(99));
        assert!(budget.is_exhausted());
        assert_eq!(
            RetocBudget::new(5000).next_timeout(),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn version_compare_and_counts() {
        assert!(is_newer_build_version("45.0", "44.10"));
        assert!(is_newer_build_version("44.11", "44.10"));
        assert!(!is_newer_build_version("44.10", "44.10"));
        let m = AutoUpdateManifest::default();
        assert_eq!(m.counts.get("total"), Some(&0));
    }
}
