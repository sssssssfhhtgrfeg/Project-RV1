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
        };
        recount_manifest(&mut manifest);
        manifest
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
            if matches!(name.as_str(), ".git" | "node_modules" | "target" | "__pycache__") {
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
        || (lower.starts_with("clientsettings") && (lower.ends_with(".ini") || lower.ends_with(".json")))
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
    for chunk in values.chunks_exact(4) {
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
        if hex.len() >= 64 && hex.len() % 64 == 0 {
            for chunk in hex.chunks_exact(64) {
                let mut key = [0u8; 32];
                let mut ok = true;
                for (i, pair) in chunk.chunks_exact(2).enumerate() {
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
    let tail = read_bounded(path, size.saturating_sub(HALF_SCAN_BYTES), HALF_SCAN_BYTES as usize);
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
        matches!(c, '"' | '\'' | ',' | ';' | ')' | '(' | ']' | '[' | '{' | '}' | '<' | '>' | '=')
    });
    // Trim trailing punctuation that commonly follows paths in text.
    while t.ends_with('.') || t.ends_with('-') {
        t = &t[..t.len() - 1];
    }
    t
}

fn strip_asset_ext(token: &str) -> &str {
    let lower = token.to_ascii_lowercase();
    for ext in [".uasset", ".uexp", ".ubulk", ".umap", ".json", ".ini", ".txt"] {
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
        "AthenaCharacter" => (Category::Cosmetics, "AthenaCharacter", Some("AthenaCharacter"), false),
        "AthenaBackpack" => (Category::Cosmetics, "AthenaBackpack", Some("AthenaBackpack"), false),
        "AthenaPickaxe" => (Category::Cosmetics, "AthenaPickaxe", Some("AthenaPickaxe"), false),
        "AthenaDance" => (Category::Cosmetics, "AthenaDance", Some("AthenaDance"), false),
        "AthenaItemWrap" => (Category::Cosmetics, "AthenaItemWrap", Some("AthenaItemWrap"), false),
        "AthenaGlider" => (Category::Cosmetics, "AthenaGlider", Some("AthenaGlider"), false),
        "AthenaSkyDiveContrail" => (Category::Cosmetics, "AthenaSkyDiveContrail", Some("AthenaSkyDiveContrail"), false),
        "CosmeticShoes" => (Category::Cosmetics, "CosmeticShoes", Some("CosmeticShoes"), false),
        "SparksSong" => (Category::Cosmetics, "SparksSong", Some("SparksSong"), false),
        "CosmeticCompanion" => (Category::Cosmetics, "CosmeticCompanion", Some("CosmeticCompanion"), false),
        "AthenaSeason" => (Category::Passes, "AthenaSeasonItemDefinition", Some("AthenaSeason"), false),
        "AthenaSeasonItemDefinition" => (Category::Passes, "AthenaSeasonItemDefinition", Some("AthenaSeason"), false),
        "FortCatalogOffer" => (Category::Storefront, "FortCatalogOffer", None, false),
        "FortMtxOfferData" => (Category::Storefront, "FortMtxOfferData", None, false),
        "Weapon" | "WID" => (Category::Weapons, "UFortWeaponItemDefinition", Some("WorldItem"), false),
        "UFortWeaponItemDefinition" => (Category::Weapons, "UFortWeaponItemDefinition", Some("WorldItem"), false),
        "UFortWeaponRangedItemDefinition" => (Category::Weapons, "UFortWeaponItemDefinition", Some("WorldItem"), false),
        "UFortWeaponMeleeItemDefinition" => (Category::Weapons, "UFortWeaponItemDefinition", Some("WorldItem"), false),
        "UFortWorldItemDefinition" => (Category::Weapons, "UFortWorldItemDefinition", Some("WorldItem"), false),
        "Vehicle" => (Category::Vehicles, "Vehicle", None, false),
        "Sidekick" | "PetStimuliBank" | "SidekickData" | "UFortPetStimuliBank" => {
            (Category::Sidekicks, "Sidekick", Some("CosmeticCompanion"), false)
        }
        "UFortAthenaAIBotCustomizationData" | "BotCustomization" | "AthenaAIBot" => {
            if right.to_ascii_lowercase().contains("boss") {
                (Category::Bosses, "UFortAthenaAIBotCustomizationData", None, false)
            } else {
                (Category::Bots, "UFortAthenaAIBotCustomizationData", None, false)
            }
        }
        "GameplayAbility" => (Category::Abilities, "GameplayAbility", Some("GameplayAbility"), false),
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
            && !out.iter().any(|c| matches!(c.category, Category::Sidekicks))
        {
            let right_clean = normalize_identifier(right.split(':').next().unwrap_or(right));
            let id = right_clean
                .split_once('_')
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_else(|| right_clean.to_string());
            if let Some(c) = candidate(Category::Sidekicks, &id, "Sidekick", Some("CosmeticCompanion")) {
                out.push(c);
            }
        }
    }

    // Asset paths: inspect each path segment as its own token.
    let segments: Vec<&str> = token
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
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
        ("Contrail_", "AthenaSkyDiveContrail", "AthenaSkyDiveContrail"),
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
        ("AthenaSkyDiveContrail", "AthenaSkyDiveContrail", "AthenaSkyDiveContrail"),
        ("CosmeticShoes", "CosmeticShoes", "CosmeticShoes"),
        ("SparksSong", "SparksSong", "SparksSong"),
        ("CosmeticCompanion", "CosmeticCompanion", "CosmeticCompanion"),
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            // Avoid treating bare container folder names as items.
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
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
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return candidate(Category::Passes, seg, "AthenaSeasonItemDefinition", Some("AthenaSeason"));
            }
        }
    }
    if (seg.starts_with("Tier_") || seg.contains("_Tier_") || seg.ends_with("_Tier")) && seg.chars().any(|c| c.is_ascii_digit()) {
        return candidate(Category::Passes, seg, "AthenaSeasonItemDefinition", Some("AthenaSeason"));
    }

    // ---- Storefront ----
    for keyword in ["FortCatalogOffer", "FortMtxOfferData", "CatalogOffer", "Storefront"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                let kind = if keyword == "FortMtxOfferData" {
                    "FortMtxOfferData"
                } else {
                    "FortCatalogOffer"
                };
                return candidate(Category::Storefront, seg, kind, None);
            }
        }
    }
    if (seg.starts_with("Bundle_") || seg.contains("_Bundle") || seg.ends_with("Bundle") && seg.len() > 8)
        && seg.chars().any(|c| c.is_ascii_digit() || c == '_')
    {
        return candidate(Category::Storefront, seg, "FortCatalogOffer", None);
    }

    // ---- Weapons / world items ----
    if seg.starts_with("WID_") && seg.len() > 5 {
        return candidate(Category::Weapons, seg, "UFortWeaponItemDefinition", Some("WorldItem"));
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
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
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
    for keyword in ["UFortAthenaAIBotCustomizationData", "BotCustomization", "AthenaAIBot"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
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
        return candidate(Category::Bots, seg, "UFortAthenaAIBotCustomizationData", None);
    }
    if (seg.starts_with("Boss_") || seg.starts_with("BOSS_") || seg.starts_with("Boss-"))
        && seg.len() > 6
    {
        return candidate(Category::Bosses, seg, "UFortAthenaAIBotCustomizationData", None);
    }
    if seg.contains("Boss")
        && seg.len() > 8
        && (seg.contains('_') || seg.contains('-') || seg.chars().any(|c| c.is_ascii_digit()))
    {
        return candidate(Category::Bosses, seg, "UFortAthenaAIBotCustomizationData", None);
    }

    // ---- Vehicles ----
    for keyword in [
        "RebootVan", "GolfCart", "Helicopter", "Vehicle", "Valet", "Boat", "Plane", "Tank", "Train", "ATK",
    ] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return candidate(Category::Vehicles, seg, "Vehicle", None);
            }
        }
    }

    // ---- Sidekicks ----
    for keyword in ["UFortPetStimuliBank", "PetStimuliBank", "Sidekick"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return candidate(Category::Sidekicks, seg, "Sidekick", Some("CosmeticCompanion"));
            }
        }
    }
    if seg.starts_with("Companion_") && seg.len() > 10 {
        return candidate(Category::Sidekicks, seg, "Sidekick", Some("CosmeticCompanion"));
    }

    // ---- Gameplay abilities ----
    if seg.starts_with("GA_") && seg.len() > 4 {
        return candidate(Category::Abilities, seg, "GameplayAbility", Some("GameplayAbility"));
    }
    for keyword in ["AbilitySet", "GameplayAbility"] {
        if seg.starts_with(keyword) && has_suffix(seg, keyword.len()) {
            let rest = &seg[keyword.len()..];
            if rest.starts_with('_') || rest.starts_with('-') || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) || rest.starts_with("BP") {
                return candidate(Category::Abilities, seg, "GameplayAbility", Some("GameplayAbility"));
            }
        }
    }
    if seg.starts_with("Wingsuit") && has_suffix(seg, "Wingsuit".len()) {
        return candidate(Category::Abilities, seg, "GameplayAbility", Some("GameplayAbility"));
    }
    if seg == "Athena_SelfRevive" || seg.starts_with("Athena_SelfRevive_") {
        return candidate(Category::Abilities, seg, "UFortWorldItemDefinition", Some("Athena_SelfRevive"));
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
            "cosmetics", "passes", "storefront", "weapons", "bots", "bosses", "vehicles", "sidekicks", "abilities",
        ] {
            seen.insert(cat, BTreeSet::new());
        }
        let mut collector = Self {
            seen,
            total: 0,
            manifest,
        };
        // Seed de-dup sets from an existing manifest so old entries are kept.
        let old = std::mem::take(&mut collector.manifest);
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
        };
        collector
    }

    fn insert_existing(&mut self, category: &'static str, asset: AutoAsset) {
        if asset.id.is_empty() {
            return;
        }
        if self.seen.get_mut(category).is_some_and(|s| s.insert(asset.id.clone())) {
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

/// Open a `.pak` with `unpak` (all UE4/UE5 index versions, AES-256 encrypted
/// index supported). Returns the entry paths and whether an AES key was used.
fn scan_pak_index(path: &Path, keys: &[[u8; 32]]) -> (Vec<String>, bool) {
    for (key, uses_key) in keys
        .iter()
        .map(|k| (Some(k), true))
        .chain(std::iter::once((None, false)))
    {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            unpak::Pak::new_any(path, key.map(|k| k.as_slice()))
        }));
        if let Ok(Ok(pak)) = result {
            let mut entries = pak.entries();
            entries.sort();
            entries.dedup();
            return (entries, uses_key);
        }
    }
    (Vec::new(), false)
}

fn retoc_binary() -> Option<PathBuf> {
    static BIN: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    BIN.get_or_init(|| {
        if let Ok(configured) = std::env::var("PROJECTR_RETOC") {
            let trimmed = configured.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                for name in ["retoc", "retoc.exe"] {
                    let candidate = parent.join(name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        for name in ["retoc", "retoc.exe"] {
            let ok = Command::new(name)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                return Some(PathBuf::from(name));
            }
        }
        None
    })
    .clone()
}

fn run_retoc_list(bin: &Path, utoc: &Path, key: Option<&[u8; 32]>) -> Option<Vec<String>> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let out_path = std::env::temp_dir().join(format!(
        "projectr_retoc_{}_{}.out",
        std::process::id(),
        stamp
    ));
    let err_path = std::env::temp_dir().join(format!(
        "projectr_retoc_{}_{}.err",
        std::process::id(),
        stamp
    ));
    let out_file = fs::File::create(&out_path).ok()?;
    let err_file = fs::File::create(&err_path).ok()?;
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
        Err(_) => {
            let _ = fs::remove_file(&out_path);
            let _ = fs::remove_file(&err_path);
            return None;
        }
    };
    let start = Instant::now();
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(done)) => {
                status = Some(done);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let stdout = fs::read_to_string(&out_path).unwrap_or_default();
    let _ = fs::remove_file(&out_path);
    let _ = fs::remove_file(&err_path);
    if status.is_some_and(|s| s.success()) {
        Some(
            stdout
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
        )
    } else {
        None
    }
}

/// List a `.utoc` directory index with the optional `retoc` sidecar.
/// Returns `(Some(paths), used_key)` on success, `(None, false)` when `retoc`
/// is missing or cannot open the container.
fn scan_utoc_index(path: &Path, keys: &[[u8; 32]]) -> (Option<Vec<String>>, bool) {
    let Some(bin) = retoc_binary() else {
        return (None, false);
    };
    for (key, uses_key) in keys
        .iter()
        .map(|k| (Some(k), true))
        .chain(std::iter::once((None, false)))
    {
        if let Some(mut lines) = run_retoc_list(&bin, path, key) {
            lines.sort();
            lines.dedup();
            return (Some(lines), uses_key);
        }
    }
    (None, false)
}

fn filename_tokens(path: &Path) -> Vec<String> {
    let mut tokens = Vec::new();
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        tokens.push(name.to_string());
        if let Some((stem, _)) = name.rsplit_once('.') {
            tokens.push(stem.to_string());
        }
    }
    if let Some(parent) = path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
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
    let mut collector = ScanCollector::new(previous.clone());

    let mut dirs: Vec<String> = previous.source_dirs.clone();
    for dir in source_dirs {
        let display = dir.to_string_lossy().to_string();
        if !dirs.contains(&display) {
            dirs.push(display);
        }
    }
    collector.manifest.source_dirs = dirs;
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
    let mut aes_keys: Vec<[u8; 32]> = Vec::new();
    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !is_aes_key_file(&name) {
            continue;
        }
        let path_str = path.to_string_lossy().to_string();
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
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
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > 2 * 1024 * 1024 * 1024 {
            // Skip absurdly large containers beyond the scan budget.
            continue;
        }

        let mut indexed = false;
        if lower.ends_with(".pak") {
            let (entries, used_key) = scan_pak_index(path, &aes_keys);
            if !entries.is_empty() {
                indexed = true;
                if used_key {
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
            let (entries, used_key) = scan_utoc_index(path, &aes_keys);
            if let Some(entries) = entries {
                indexed = true;
                if used_key {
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

        if size == 0 {
            continue;
        }
        let sample = read_scan_sample(path, size);
        if sample.is_empty() {
            if is_scan_container(&name) && !indexed {
                collector.manifest.files.scanned += 1;
            }
            continue;
        }
        if is_scan_container(&name) && !indexed {
            collector.manifest.files.scanned += 1;
        }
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
pub fn merge_manifests(previous: Option<&AutoUpdateManifest>, fresh: AutoUpdateManifest) -> AutoUpdateManifest {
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
        let ids = |t: &str| classify_token(t).into_iter().map(|c| (c.id, c.kind)).collect::<Vec<_>>();
        assert!(ids("CID_123_Athena_Commando_F_Test").iter().any(|(id, k)| id == "CID_123_Athena_Commando_F_Test" && k == "AthenaCharacter"));
        assert!(ids("/Game/Athena/Items/Cosmetics/Backpacks/BID_456_Test.BID_456_Test").iter().any(|(id, _)| id == "BID_456_Test"));
        assert!(ids("WID_Assault_Auto_Athena_SR").iter().any(|(_, k)| k == "UFortWeaponItemDefinition"));
        assert!(ids("Boss_StormKing").iter().any(|(_, k)| k == "UFortAthenaAIBotCustomizationData"));
        assert!(ids("Vehicle_RebootVan").iter().any(|(_, k)| k == "Vehicle"));
        assert!(ids("GA_Wingsuit_Glide").iter().any(|(_, k)| k == "GameplayAbility"));
        assert!(ids("AthenaCharacter:CID_999_Test").iter().any(|(id, _)| id == "CID_999_Test"));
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
        bytes.extend_from_slice(b"junk\0/Game/Items/CID_777_NewHero.CID_777_NewHero\0WID_NewRifle\0");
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

        let manifest = scan_auto_update_manifest("45.00", &[dir.clone()], None);
        assert_eq!(manifest.build_version, "45.00");
        assert_eq!(manifest.files.pak, 1);
        assert_eq!(manifest.files.utoc, 1);
        assert_eq!(manifest.files.utoc, 1);
        assert_eq!(manifest.aes_key_count, 2);
        assert!(manifest.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        assert!(manifest.passes.iter().any(|a| a.id.contains("AthenaSeasonItemDefinition_S44")));
        assert!(manifest.gameplay.bosses.iter().any(|a| a.id == "Boss_IceKing"));
        assert!(manifest.passes.iter().any(|a| a.id.contains("AthenaSeasonItemDefinition_S44")));
        assert!(manifest.gameplay.weapons.iter().any(|a| a.id == "WID_NewRifle"));

        // Merge keeps old assets when a second scan finds a different file.
        fs::remove_file(&pak).unwrap();
        let pak2 = dir.join("Paks").join("pakchunk1-WindowsClient.pak");
        fs::write(&pak2, b"CID_888_SecondHero\0").unwrap();
        let mut second = scan_auto_update_manifest("45.00", &[dir.clone()], None);
        assert!(!second.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        second = merge_manifests(Some(&manifest), second);
        assert!(second.cosmetics.iter().any(|a| a.id == "CID_777_NewHero"));
        assert!(second.cosmetics.iter().any(|a| a.id == "CID_888_SecondHero"));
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

        let manifest = scan_auto_update_manifest("45.00", &[dir.clone()], None);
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
        let no_key_dir = std::env::temp_dir().join(format!("projectr_auto_nokey_{}", std::process::id()));
        let _ = fs::remove_dir_all(&no_key_dir);
        fs::create_dir_all(no_key_dir.join("Paks")).unwrap();
        fs::write(
            no_key_dir.join("Paks").join("pakchunk0-WindowsClient.pak"),
            build_test_pak(&["../../../FortniteGame/Content/Items/CID_4243_LockedHero.uasset"], Some(key)),
        )
        .unwrap();
        let locked = scan_auto_update_manifest("45.00", &[no_key_dir.clone()], None);
        assert_eq!(locked.files.decrypted_pak, 0);
        assert!(!locked.cosmetics.iter().any(|a| a.id == "CID_4243_LockedHero"));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&no_key_dir);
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
