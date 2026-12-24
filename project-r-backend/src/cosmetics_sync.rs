#![allow(dead_code)]

//! Evergreen All-Chapter FNCS & Exclusive Cosmetics Sync Engine.
//!
//! The catalog combines a pre-seeded Chapter 1-8 vault (real Fortnite item IDs
//! for FNCS, World Cup, Showdown, Ranked and Champion sets) with automatic
//! discovery from `fortnite-api.com` / `/v2/cosmetics/br` payloads and newly
//! dropped local `.utoc` / `.pak` files. Discovered sets are grouped by
//! `set.backendValue` into complete `fncs_major_bundles` and
//! `cup_exclusive_bundles` entries and queued in SQLite for rotation.

use crate::db::DbPool;
use chrono::Utc;
use project_r_shared::era::chapter_for_major;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

pub const BUNDLE_KIND_FNCS_MAJOR: &str = "fncs_major";
pub const BUNDLE_KIND_CUP_EXCLUSIVE: &str = "cup_exclusive";
pub const DEFAULT_COSMETICS_API_URL: &str = "https://fortnite-api.com/v2/cosmetics/br";

const SEED_JSON: &str = include_str!("cosmetics_seed.json");

/// One cosmetic item with its true Fortnite template ID.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FncsCosmetic {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub template_id: String,
    #[serde(default)]
    pub item_type: String,
    #[serde(default)]
    pub rarity: Option<String>,
    #[serde(default)]
    pub set_name: Option<String>,
    #[serde(default)]
    pub set_backend_value: Option<String>,
    #[serde(default)]
    pub chapter: u32,
    #[serde(default)]
    pub season: String,
    #[serde(default)]
    pub gameplay_tags: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub source: String,
}

/// Complete bundle grouped from a cosmetic set.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FncsBundle {
    pub bundle_id: String,
    pub kind: String,
    pub chapter: u32,
    pub name: String,
    #[serde(default)]
    pub set_backend_value: String,
    #[serde(default)]
    pub template_ids: Vec<String>,
    #[serde(default)]
    pub champion_exclusive_template_ids: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub items: Vec<FncsCosmetic>,
}

impl FncsBundle {
    pub fn is_fncs_major(&self) -> bool {
        self.kind == BUNDLE_KIND_FNCS_MAJOR
    }

    pub fn is_cup_exclusive(&self) -> bool {
        self.kind == BUNDLE_KIND_CUP_EXCLUSIVE
    }

    pub fn matches_query(&self, needle: &str) -> bool {
        let needle = needle.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        self.name.to_ascii_lowercase().contains(&needle)
            || self.bundle_id.to_ascii_lowercase().contains(&needle)
            || self
                .set_backend_value
                .to_ascii_lowercase()
                .contains(&needle)
            || self
                .aliases
                .iter()
                .any(|a| a.to_ascii_lowercase().contains(&needle))
            || self.items.iter().any(|item| {
                item.name.to_ascii_lowercase().contains(&needle)
                    || item.id.to_ascii_lowercase().contains(&needle)
                    || item
                        .aliases
                        .iter()
                        .any(|a| a.to_ascii_lowercase().contains(&needle))
            })
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
struct SeedCatalog {
    #[allow(dead_code)]
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    items: Vec<FncsCosmetic>,
    #[serde(default)]
    fncs_major_bundles: Vec<FncsBundle>,
    #[serde(default)]
    cup_exclusive_bundles: Vec<FncsBundle>,
}

/// Result of one API/local discovery pass.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiscoveryResult {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub matched_items: usize,
    #[serde(default)]
    pub items: Vec<FncsCosmetic>,
    #[serde(default)]
    pub fncs_major_bundles: Vec<FncsBundle>,
    #[serde(default)]
    pub cup_exclusive_bundles: Vec<FncsBundle>,
    #[serde(default)]
    pub local_files: Vec<DiscoveredFile>,
}

impl DiscoveryResult {
    pub fn all_bundles(&self) -> Vec<FncsBundle> {
        let mut out = self.fncs_major_bundles.clone();
        out.extend(self.cup_exclusive_bundles.clone());
        out
    }

    pub fn is_empty(&self) -> bool {
        self.fncs_major_bundles.is_empty()
            && self.cup_exclusive_bundles.is_empty()
            && self.local_files.is_empty()
    }
}

/// A newly dropped local IoStore/PAK file that looked competitive/FNCS.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredFile {
    pub path: String,
    pub file_name: String,
    pub extension: String,
    pub matched_keyword: String,
    #[serde(default)]
    pub chapter: u32,
    pub bundle_id: String,
    pub queued: bool,
}

/// Running sync catalog, useful for tests and manual ingestion.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncCatalog {
    #[serde(default)]
    pub items: Vec<FncsCosmetic>,
    #[serde(default)]
    pub fncs_major_bundles: Vec<FncsBundle>,
    #[serde(default)]
    pub cup_exclusive_bundles: Vec<FncsBundle>,
    #[serde(default)]
    pub local_files: Vec<DiscoveredFile>,
}

impl SyncCatalog {
    pub fn from_seed() -> Self {
        let seed = seed_catalog();
        Self {
            items: seed.items.clone(),
            fncs_major_bundles: hydrate_bundles(&seed.fncs_major_bundles, &seed.items),
            cup_exclusive_bundles: hydrate_bundles(&seed.cup_exclusive_bundles, &seed.items),
            local_files: Vec::new(),
        }
    }

    pub fn merge_discovery(&mut self, discovery: &DiscoveryResult) {
        for item in &discovery.items {
            if !self.items.iter().any(|existing| existing.id == item.id) {
                self.items.push(item.clone());
            }
        }
        for bundle in discovery
            .fncs_major_bundles
            .iter()
            .chain(discovery.cup_exclusive_bundles.iter())
        {
            let hydrated = hydrate_bundle(bundle, &self.items);
            match hydrated.kind.as_str() {
                BUNDLE_KIND_FNCS_MAJOR => upsert_bundle(&mut self.fncs_major_bundles, hydrated),
                _ => upsert_bundle(&mut self.cup_exclusive_bundles, hydrated),
            }
        }
        for file in &discovery.local_files {
            if !self
                .local_files
                .iter()
                .any(|existing| existing.path == file.path)
            {
                self.local_files.push(file.clone());
            }
        }
    }

    pub fn bundle(&self, bundle_id: &str) -> Option<FncsBundle> {
        self.fncs_major_bundles
            .iter()
            .chain(self.cup_exclusive_bundles.iter())
            .find(|b| b.bundle_id == bundle_id)
            .cloned()
    }
}

fn seed_catalog() -> &'static SeedCatalog {
    static SEED: OnceLock<SeedCatalog> = OnceLock::new();
    SEED.get_or_init(|| serde_json::from_str(SEED_JSON).unwrap_or_default())
}

fn hydrate_bundle(bundle: &FncsBundle, items: &[FncsCosmetic]) -> FncsBundle {
    let mut out = bundle.clone();
    out.items = out
        .template_ids
        .iter()
        .filter_map(|template_id| {
            items
                .iter()
                .find(|item| item.template_id == *template_id)
                .cloned()
        })
        .collect();
    out
}

fn hydrate_bundles(bundles: &[FncsBundle], items: &[FncsCosmetic]) -> Vec<FncsBundle> {
    bundles
        .iter()
        .map(|bundle| hydrate_bundle(bundle, items))
        .collect()
}

fn upsert_bundle(list: &mut Vec<FncsBundle>, bundle: FncsBundle) {
    if let Some(existing) = list.iter_mut().find(|b| b.bundle_id == bundle.bundle_id) {
        *existing = bundle;
    } else {
        list.push(bundle);
    }
}

fn discovered_catalog_cell() -> &'static RwLock<DiscoveryResult> {
    static DISCOVERED: OnceLock<RwLock<DiscoveryResult>> = OnceLock::new();
    DISCOVERED.get_or_init(|| RwLock::new(DiscoveryResult::default()))
}

pub fn discovered_catalog() -> DiscoveryResult {
    discovered_catalog_cell()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn apply_discovery_result(discovery: &DiscoveryResult) {
    let cell = discovered_catalog_cell();
    let mut guard = cell
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for item in &discovery.items {
        if !guard.items.iter().any(|existing| existing.id == item.id) {
            guard.items.push(item.clone());
        }
    }
    for bundle in discovery
        .fncs_major_bundles
        .iter()
        .chain(discovery.cup_exclusive_bundles.iter())
    {
        let hydrated = hydrate_bundle(bundle, &guard.items);
        match hydrated.kind.as_str() {
            BUNDLE_KIND_FNCS_MAJOR => upsert_bundle(&mut guard.fncs_major_bundles, hydrated),
            _ => upsert_bundle(&mut guard.cup_exclusive_bundles, hydrated),
        }
    }
    for file in &discovery.local_files {
        if !guard
            .local_files
            .iter()
            .any(|existing| existing.path == file.path)
        {
            guard.local_files.push(file.clone());
        }
    }
    guard.matched_items = guard.items.len();
}

#[cfg(test)]
pub(crate) fn reset_discovered_catalog_for_tests() {
    let cell = discovered_catalog_cell();
    let mut guard = cell
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = DiscoveryResult::default();
}

// ---------------------------------------------------------------------------
// Pre-seeded catalog accessors
// ---------------------------------------------------------------------------

pub fn seeded_items() -> Vec<FncsCosmetic> {
    seed_catalog().items.clone()
}

pub fn seeded_fncs_bundles() -> Vec<FncsBundle> {
    let seed = seed_catalog();
    hydrate_bundles(&seed.fncs_major_bundles, &seed.items)
}

pub fn seeded_cup_bundles() -> Vec<FncsBundle> {
    let seed = seed_catalog();
    hydrate_bundles(&seed.cup_exclusive_bundles, &seed.items)
}

/// All FNCS Major bundles: pre-seeded historical/all-chapter sets plus live
/// discovered future sets. This is the canonical `fncs_major_bundles` list.
pub fn fncs_major_bundles() -> Vec<FncsBundle> {
    let mut out = seeded_fncs_bundles();
    for bundle in discovered_catalog().fncs_major_bundles {
        upsert_bundle(&mut out, bundle);
    }
    out.sort_by(|a, b| {
        a.chapter
            .cmp(&b.chapter)
            .then(a.bundle_id.cmp(&b.bundle_id))
    });
    out
}

/// All Monthly Cup / cup-exclusive bundles (`cup_exclusive_bundles`).
pub fn cup_exclusive_bundles() -> Vec<FncsBundle> {
    let mut out = seeded_cup_bundles();
    for bundle in discovered_catalog().cup_exclusive_bundles {
        upsert_bundle(&mut out, bundle);
    }
    out.sort_by(|a, b| {
        a.chapter
            .cmp(&b.chapter)
            .then(a.bundle_id.cmp(&b.bundle_id))
    });
    out
}

pub fn all_bundles() -> Vec<FncsBundle> {
    let mut out = fncs_major_bundles();
    out.extend(cup_exclusive_bundles());
    out
}

pub fn catalog_snapshot() -> SyncCatalog {
    let mut catalog = SyncCatalog::from_seed();
    catalog.merge_discovery(&discovered_catalog());
    catalog
}

pub fn bundle_by_id(bundle_id: &str) -> Option<FncsBundle> {
    all_bundles().into_iter().find(|b| b.bundle_id == bundle_id)
}

/// Bundles available for a chapter and kind. Future chapters with no seeded
/// or synced bundle yet inherit the newest available bundle's true item IDs
/// while carrying their own chapter/bundle identity, so future builds never
/// hit a hardcoded ceiling.
pub fn bundles_for_chapter(chapter: u32, kind: &str) -> Vec<FncsBundle> {
    let chapter = chapter.max(1);
    let source = if kind == BUNDLE_KIND_CUP_EXCLUSIVE {
        cup_exclusive_bundles()
    } else {
        fncs_major_bundles()
    };
    let exact: Vec<FncsBundle> = source
        .iter()
        .filter(|b| b.chapter == chapter)
        .cloned()
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let fallback = source
        .iter()
        .filter(|b| b.chapter <= chapter)
        .max_by_key(|b| b.chapter)
        .or_else(|| source.iter().max_by_key(|b| b.chapter))
        .cloned();
    match fallback {
        Some(mut bundle) => {
            let inherited_chapter = bundle.chapter;
            bundle.bundle_id = format!(
                "{}_ch{}",
                if kind == BUNDLE_KIND_CUP_EXCLUSIVE {
                    "cup_exclusive"
                } else {
                    "fncs_major"
                },
                chapter
            );
            bundle.chapter = chapter;
            if inherited_chapter > 0 {
                bundle.name = bundle.name.replace(
                    &format!("Chapter {inherited_chapter}"),
                    &format!("Chapter {chapter}"),
                );
            }
            if !bundle.name.contains(&format!("Chapter {chapter}")) {
                bundle.name = format!("Chapter {chapter} - {}", bundle.name);
            }
            bundle.source = format!("future_chapter_inherited:{}", bundle.source);
            vec![bundle]
        }
        None => Vec::new(),
    }
}

pub fn primary_bundle_for_chapter(chapter: u32, kind: &str) -> Option<FncsBundle> {
    bundles_for_chapter(chapter, kind).into_iter().next()
}

pub fn bundles_through_chapter(max_chapter: u32, kind: &str) -> Vec<FncsBundle> {
    let source = if kind == BUNDLE_KIND_CUP_EXCLUSIVE {
        cup_exclusive_bundles()
    } else {
        fncs_major_bundles()
    };
    let mut by_chapter: BTreeMap<u32, FncsBundle> = BTreeMap::new();
    for bundle in source {
        if bundle.chapter <= max_chapter {
            by_chapter.entry(bundle.chapter).or_insert(bundle);
        }
    }
    (1..=max_chapter)
        .filter_map(|chapter| {
            by_chapter
                .get(&chapter)
                .cloned()
                .or_else(|| primary_bundle_for_chapter(chapter, kind))
        })
        .collect()
}

pub fn matching_items(query: &str) -> Vec<FncsCosmetic> {
    let needle = query.trim().to_ascii_lowercase();
    let mut items = seeded_items();
    items.extend(discovered_catalog().items);
    items.sort_by(|a, b| a.template_id.cmp(&b.template_id));
    items.dedup_by(|a, b| a.template_id == b.template_id);
    if needle.is_empty() {
        return items;
    }
    items
        .into_iter()
        .filter(|item| {
            item.id.to_ascii_lowercase().contains(&needle)
                || item.name.to_ascii_lowercase().contains(&needle)
                || item.template_id.to_ascii_lowercase().contains(&needle)
                || item
                    .aliases
                    .iter()
                    .any(|a| a.to_ascii_lowercase().contains(&needle))
                || item
                    .set_backend_value
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&needle)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tag matching and API normalization
// ---------------------------------------------------------------------------

pub fn backend_prefix_for_item_type(item_type: &str) -> &'static str {
    match item_type.trim().to_ascii_lowercase().as_str() {
        "outfit" | "character" => "AthenaCharacter",
        "backpack" | "backbling" | "back bling" => "AthenaBackpack",
        "pickaxe" | "harvestingtool" => "AthenaPickaxe",
        "glider" => "AthenaGlider",
        "wrap" => "AthenaItemWrap",
        "emote" | "sprayemote" => "AthenaDance",
        "emoji" => "AthenaEmoji",
        "spray" => "AthenaSpray",
        "banner" => "AthenaBannerToken",
        "music" | "musicpack" => "AthenaMusicPack",
        "loadingscreen" => "AthenaLoadingScreen",
        "contrail" => "AthenaSkyDiveContrail",
        "shoe" | "shoes" | "kicks" => "AthenaShoe",
        "sidekick" | "companion" => "AthenaSidekick",
        "toy" => "AthenaToy",
        _ => "AthenaCharacter",
    }
}

/// Match one item against the three required auto-discovery rules. Returns
/// the matching rule name, or `None` when the item is not competitive/FNCS.
pub fn match_competitive_item(
    set_backend_value: Option<&str>,
    gameplay_tags: &[String],
    name: &str,
    id: &str,
) -> Option<&'static str> {
    let set = set_backend_value.unwrap_or_default().to_ascii_lowercase();
    if ["fncs", "competitive", "ranked", "tournament"]
        .iter()
        .any(|needle| set.contains(needle))
    {
        return Some("set.backendValue");
    }
    let required_tags = [
        "cosmetics.source.tournament",
        "cosmetics.source.fncs",
        "cosmetics.source.ranked",
        "cosmetics.source.promo",
    ];
    for tag in gameplay_tags {
        let lower = tag.to_ascii_lowercase();
        if required_tags.iter().any(|needle| lower.contains(needle)) {
            return Some("gameplayTags");
        }
    }
    let blob = format!("{} {}", name, id).to_ascii_lowercase();
    for needle in [
        "fncs",
        "champion",
        "axe of champions",
        "blade of champions",
        "ranked",
    ] {
        if blob.contains(needle) {
            return Some("nameOrId");
        }
    }
    None
}

pub fn is_competitive_fncs_item(value: &Value) -> bool {
    let set = value
        .pointer("/set/backendValue")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/set/value").and_then(Value::as_str));
    let tags = extract_gameplay_tags(value);
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
    match_competitive_item(set, &tags, name, id).is_some()
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    match value {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|entry| {
                entry.as_str().map(str::to_string).or_else(|| {
                    entry
                        .get("tagName")
                        .or_else(|| entry.get("value"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
            .collect(),
        Value::String(s) => s
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn extract_gameplay_tags(value: &Value) -> Vec<String> {
    let mut tags = string_array(value.get("gameplayTags"));
    if tags.is_empty() {
        tags = string_array(value.get("metaTags"));
    }
    if tags.is_empty() {
        tags = string_array(value.pointer("/gameplayTags/tags"));
    }
    tags
}

fn chapter_from_intro(value: &Value) -> u32 {
    if let Some(chapter) = value.pointer("/introduction/chapter") {
        if let Some(n) = chapter.as_u64() {
            return n as u32;
        }
        if let Some(s) = chapter.as_str() {
            let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>() {
                return n;
            }
        }
    }
    // Fallback: derive from explicit "Chapter N" text or CH<N> markers.
    let text = format!(
        "{} {}",
        value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        value.get("id").and_then(Value::as_str).unwrap_or_default()
    )
    .to_ascii_lowercase();
    if let Some(pos) = text.find("chapter") {
        let rest = &text[pos + "chapter".len()..];
        let digits: String = rest
            .trim_start_matches([' ', '-', '_'])
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(n) = digits.parse::<u32>() {
            return n;
        }
    }
    if let Some(pos) = text.find("fncs ") {
        let rest = &text[pos + "fncs ".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u32>() {
            return n;
        }
    }
    0
}

/// Normalize one `/v2/cosmetics/br` item into our catalog item shape.
pub fn normalize_api_cosmetic(value: &Value, source: &str) -> Option<FncsCosmetic> {
    let id = value.get("id")?.as_str()?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .trim()
        .to_string();
    let item_type = value
        .pointer("/type/value")
        .and_then(Value::as_str)
        .unwrap_or("outfit")
        .to_string();
    let backend = value
        .pointer("/type/backendValue")
        .and_then(Value::as_str)
        .filter(|b| !b.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| backend_prefix_for_item_type(&item_type).to_string());
    let template_id = if id.contains(':') {
        id.clone()
    } else {
        format!("{backend}:{id}")
    };
    let set_backend_value = value
        .pointer("/set/backendValue")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/set/value").and_then(Value::as_str))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let set_name = value
        .pointer("/set/value")
        .and_then(Value::as_str)
        .map(str::to_string);
    let gameplay_tags = extract_gameplay_tags(value);
    Some(FncsCosmetic {
        id,
        name,
        aliases: Vec::new(),
        template_id,
        item_type,
        rarity: value
            .pointer("/rarity/value")
            .and_then(Value::as_str)
            .map(str::to_string),
        set_name,
        set_backend_value,
        chapter: chapter_from_intro(value),
        season: value
            .pointer("/introduction/season")
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_default(),
        gameplay_tags,
        icon: value
            .pointer("/images/icon")
            .or_else(|| value.pointer("/images/smallIcon"))
            .and_then(Value::as_str)
            .map(str::to_string),
        source: source.to_string(),
    })
}

fn api_data_array(json: &Value) -> Vec<&Value> {
    if let Some(arr) = json.as_array() {
        return arr.iter().collect();
    }
    match json.get("data") {
        Some(Value::Array(arr)) => arr.iter().collect(),
        Some(other @ Value::Object(_)) => vec![other],
        _ => Vec::new(),
    }
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut last_us = false;
    for c in value.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_us = false;
        } else if !last_us && !out.is_empty() {
            out.push('_');
            last_us = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn bundle_from_group(
    group_key: &str,
    set_backend: &str,
    chapter: u32,
    items: Vec<FncsCosmetic>,
    source: &str,
) -> FncsBundle {
    let mut template_ids: Vec<String> = Vec::new();
    let mut exclusive = Vec::new();
    let mut aliases = BTreeSet::new();
    for item in &items {
        if !template_ids.contains(&item.template_id) {
            template_ids.push(item.template_id.clone());
        }
        let blob = format!("{} {}", item.name, item.id).to_ascii_lowercase();
        if blob.contains("axe of champions")
            || blob.contains("blade of champions")
            || is_permanent_exclusive_template(&item.template_id)
        {
            if !exclusive.contains(&item.template_id) {
                exclusive.push(item.template_id.clone());
            }
            aliases.insert(item.name.clone());
        }
    }
    let mut blob = group_key.to_ascii_lowercase();
    for item in &items {
        blob.push(' ');
        blob.push_str(&item.name.to_ascii_lowercase());
        blob.push(' ');
        blob.push_str(&item.id.to_ascii_lowercase());
    }
    let is_cup = blob.contains("cup")
        || blob.contains("monthly")
        || blob.contains("showdown")
        || blob.contains("ranked")
        || blob.contains("competitive")
        || blob.contains("tournament");
    let kind = if is_cup {
        BUNDLE_KIND_CUP_EXCLUSIVE
    } else {
        BUNDLE_KIND_FNCS_MAJOR
    };
    let prefix = if kind == BUNDLE_KIND_FNCS_MAJOR {
        "fncs_sync"
    } else {
        "cup_sync"
    };
    let slug_key = {
        let s = slug(group_key);
        if s.is_empty() {
            "competitive".to_string()
        } else {
            s
        }
    };
    let bundle_id = if chapter > 0 {
        format!("{prefix}_ch{chapter}_{slug_key}")
    } else {
        format!("{prefix}_{slug_key}")
    };
    let title_name = if set_backend.trim().is_empty() {
        format!("Discovered {group_key} Bundle")
    } else {
        format!("{set_backend} Bundle")
    };
    let name = if chapter > 0 {
        format!("Chapter {chapter} {title_name}")
    } else {
        title_name
    };
    FncsBundle {
        bundle_id,
        kind: kind.to_string(),
        chapter,
        name,
        set_backend_value: set_backend.to_string(),
        template_ids,
        champion_exclusive_template_ids: exclusive,
        aliases: aliases.into_iter().collect(),
        source: source.to_string(),
        items,
    }
}

/// Pure API discovery. Detects FNCS/Competitive/Ranked/Tournament items and
/// groups complete sets by `set.backendValue` into `fncs_major_bundles` or
/// `cup_exclusive_bundles`. Handles both `{ "data": [...] }` and raw arrays.
pub fn discover_from_api_json(json: &Value) -> DiscoveryResult {
    let raw_items = api_data_array(json);
    let normalized: Vec<(FncsCosmetic, Option<&'static str>)> = raw_items
        .iter()
        .filter_map(|value| {
            let item = normalize_api_cosmetic(value, "fortnite-api")?;
            let matched = match_competitive_item(
                item.set_backend_value.as_deref(),
                &item.gameplay_tags,
                &item.name,
                &item.id,
            );
            Some((item, matched))
        })
        .collect();

    let matched_set_values: BTreeSet<String> = normalized
        .iter()
        .filter(|(_, matched)| matched.is_some())
        .filter_map(|(item, _)| item.set_backend_value.clone())
        .collect();
    let matched_ids: BTreeSet<String> = normalized
        .iter()
        .filter(|(_, matched)| matched.is_some())
        .map(|(item, _)| item.id.clone())
        .collect();

    let mut groups: BTreeMap<(String, u32), Vec<FncsCosmetic>> = BTreeMap::new();
    let mut matched_items = 0usize;
    for (item, matched) in &normalized {
        let include = matched.is_some()
            || matched_ids.contains(&item.id)
            || item
                .set_backend_value
                .as_ref()
                .is_some_and(|value| matched_set_values.contains(value));
        if !include {
            continue;
        }
        if matched.is_some() {
            matched_items += 1;
        }
        let key = item
            .set_backend_value
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("competitive_{}", slug(&item.name)));
        groups
            .entry((key, item.chapter))
            .or_default()
            .push(item.clone());
    }

    let mut fncs_major_bundles = Vec::new();
    let mut cup_exclusive_bundles = Vec::new();
    let mut items = Vec::new();
    for ((set_backend, chapter), group_items) in groups {
        for item in &group_items {
            if !items
                .iter()
                .any(|existing: &FncsCosmetic| existing.id == item.id)
            {
                items.push(item.clone());
            }
        }
        let bundle = bundle_from_group(
            &set_backend,
            &set_backend,
            chapter,
            group_items,
            "fortnite-api",
        );
        if bundle.kind == BUNDLE_KIND_FNCS_MAJOR {
            fncs_major_bundles.push(bundle);
        } else {
            cup_exclusive_bundles.push(bundle);
        }
    }
    fncs_major_bundles.sort_by(|a, b| a.bundle_id.cmp(&b.bundle_id));
    cup_exclusive_bundles.sort_by(|a, b| a.bundle_id.cmp(&b.bundle_id));
    DiscoveryResult {
        source: "fortnite-api".to_string(),
        matched_items,
        items,
        fncs_major_bundles,
        cup_exclusive_bundles,
        local_files: Vec::new(),
    }
}

/// Convenience alias returning only the two bundle lists.
pub fn discover_bundles_from_api_json(json: &Value) -> (Vec<FncsBundle>, Vec<FncsBundle>) {
    let result = discover_from_api_json(json);
    (result.fncs_major_bundles, result.cup_exclusive_bundles)
}

// ---------------------------------------------------------------------------
// Local .utoc / .pak scan
// ---------------------------------------------------------------------------

fn infer_chapter_from_filename(name: &str) -> u32 {
    let lower = name.to_ascii_lowercase();
    for marker in ["chapter_", "chapter", "ch"] {
        if let Some(pos) = lower.find(marker) {
            let rest = &lower[pos + marker.len()..];
            let digits: String = rest
                .trim_start_matches(['_', '-', ' '])
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = digits.parse::<u32>() {
                if n > 0 {
                    return n;
                }
            }
        }
    }
    // Version marker like v45 / fncs_v45_00 -> dynamic Chapter 8+.
    for marker in ["_v", "v", "season"] {
        if let Some(pos) = lower.find(marker) {
            let rest = &lower[pos + marker.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(major) = digits.parse::<u32>() {
                if major >= 8 {
                    return chapter_for_major(major);
                }
                if major >= 1 {
                    return chapter_for_major(major);
                }
            }
        }
    }
    0
}

fn collect_pak_files(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_pak_files(&path, depth + 1, out);
        } else if file_type.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext == "utoc" || ext == "pak" {
                out.push(path);
            }
        }
    }
}

/// Scan a directory tree for newly dropped `.utoc` / `.pak` files whose names
/// indicate FNCS, Champion, Ranked, Competitive, Tournament, Cup, or the
/// Axe/Blade of Champions. Detected files are enqueued-ready.
pub fn scan_local_pak_files(root: &Path) -> Vec<DiscoveredFile> {
    let mut files = Vec::new();
    collect_pak_files(root, 0, &mut files);
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let lower = file_name.to_ascii_lowercase();
        let keyword = [
            "fncs",
            "champion",
            "ranked",
            "competitive",
            "tournament",
            "cup",
            "axeofchampions",
            "axe_of_champions",
            "bladeofchampions",
            "blade_of_champions",
        ]
        .iter()
        .find(|needle| lower.contains(**needle))
        .copied();
        let Some(keyword) = keyword else {
            continue;
        };
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let chapter = infer_chapter_from_filename(&file_name);
        let stem = slug(&file_name);
        out.push(DiscoveredFile {
            path: path.to_string_lossy().to_string(),
            file_name,
            extension,
            matched_keyword: keyword.to_string(),
            chapter,
            bundle_id: if chapter > 0 {
                format!("cup_sync_ch{chapter}_{stem}")
            } else {
                format!("cup_sync_{stem}")
            },
            queued: true,
        });
    }
    out
}

pub fn scan_local_pak_directory(root: &Path) -> DiscoveryResult {
    let files = scan_local_pak_files(root);
    let mut bundles = Vec::new();
    for file in &files {
        bundles.push(FncsBundle {
            bundle_id: file.bundle_id.clone(),
            kind: BUNDLE_KIND_CUP_EXCLUSIVE.to_string(),
            chapter: file.chapter,
            name: format!("Local scan: {}", file.file_name),
            set_backend_value: "LOCAL_PAK_SCAN".to_string(),
            template_ids: Vec::new(),
            champion_exclusive_template_ids: Vec::new(),
            aliases: vec![file.matched_keyword.clone(), file.file_name.clone()],
            source: "local_pak_scan".to_string(),
            items: Vec::new(),
        });
    }
    DiscoveryResult {
        source: "local-pak-scan".to_string(),
        matched_items: files.len(),
        items: Vec::new(),
        fncs_major_bundles: Vec::new(),
        cup_exclusive_bundles: bundles,
        local_files: files,
    }
}

/// Ingest API JSON and an optional local scan directory, update the live
/// in-memory overlay, and return the discovery result.
pub fn ingest_discovery(json: Option<&Value>, local_dir: Option<&Path>) -> DiscoveryResult {
    let mut result = json.map(discover_from_api_json).unwrap_or_default();
    if let Some(dir) = local_dir {
        let local = scan_local_pak_directory(dir);
        result.local_files.extend(local.local_files);
        result
            .cup_exclusive_bundles
            .extend(local.cup_exclusive_bundles);
        result.matched_items += local.matched_items;
    }
    if result.source.is_empty() {
        result.source = "ingest".to_string();
    }
    apply_discovery_result(&result);
    result
}

/// Fetch the live cosmetics catalog from fortnite-api.com (or the override
/// URL) and run discovery. Network failures return an error so callers can
/// still use the seeded catalog.
pub fn fetch_live_catalog(url: Option<&str>) -> Result<DiscoveryResult, String> {
    let url = url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("PROJECTR_COSMETICS_API_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_COSMETICS_API_URL.to_string());
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build();
    let mut request = agent.get(&url);
    if let Ok(key) = std::env::var("PROJECTR_FORTNITE_API_KEY") {
        let key = key.trim();
        if !key.is_empty() {
            request = request.set("Authorization", key);
        }
    }
    let response = request
        .call()
        .map_err(|e| format!("Cosmetics API request failed: {e}"))?;
    let body = response
        .into_string()
        .map_err(|e| format!("Cosmetics API response read failed: {e}"))?;
    let json: Value =
        serde_json::from_str(&body).map_err(|e| format!("Cosmetics API JSON parse failed: {e}"))?;
    let mut result = discover_from_api_json(&json);
    result.source = url;
    Ok(result)
}

/// Auto-sync entry: fetch live API (best effort) + scan local directory (if
/// configured) and update the live overlay.
pub fn sync_live_with_fallback(local_dir: Option<&Path>) -> (DiscoveryResult, Option<String>) {
    let mut combined = DiscoveryResult {
        source: "auto-sync".to_string(),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    match fetch_live_catalog(None) {
        Ok(discovery) => merge_discovery_into(&mut combined, &discovery),
        Err(err) => warnings.push(err),
    }
    if let Some(dir) = local_dir {
        let local = scan_local_pak_directory(dir);
        merge_discovery_into(&mut combined, &local);
    }
    apply_discovery_result(&combined);
    (combined, warnings.into_iter().next())
}

fn merge_discovery_into(target: &mut DiscoveryResult, source: &DiscoveryResult) {
    for item in &source.items {
        if !target.items.iter().any(|existing| existing.id == item.id) {
            target.items.push(item.clone());
        }
    }
    for bundle in &source.fncs_major_bundles {
        upsert_bundle(&mut target.fncs_major_bundles, bundle.clone());
    }
    for bundle in &source.cup_exclusive_bundles {
        upsert_bundle(&mut target.cup_exclusive_bundles, bundle.clone());
    }
    for file in &source.local_files {
        if !target
            .local_files
            .iter()
            .any(|existing| existing.path == file.path)
        {
            target.local_files.push(file.clone());
        }
    }
    target.matched_items = target.items.len() + target.local_files.len();
}

// ---------------------------------------------------------------------------
// Pricing, dynamic bundle discounting, and permanent champion exclusivity
// ---------------------------------------------------------------------------

/// Template IDs that are permanently locked to 1st-place FNCS Grand Finals
/// champions. They must never enter the Item Shop.
pub const PERMANENT_CHAMPION_EXCLUSIVE_TEMPLATES: &[&str] = &[
    "AthenaPickaxe:Pickaxe_ID_376_FNCS", // The Axe of Champions
    "AthenaPickaxe:Pickaxe_ID_804_FNCSS20Male", // The Axe of Champions 2.0
    "AthenaPickaxe:Pickaxe_FNCSChampion", // The Axe of Champions 3.0
    "AthenaPickaxe:Pickaxe_FNCS_S32",    // Blade of Champions
];

pub fn is_permanent_exclusive_template(template_id: &str) -> bool {
    let trimmed = template_id.trim();
    if PERMANENT_CHAMPION_EXCLUSIVE_TEMPLATES
        .iter()
        .any(|t| t.eq_ignore_ascii_case(trimmed))
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("axeofchampions")
        || lower.contains("axe_of_champions")
        || lower.contains("bladeofchampions")
        || lower.contains("blade_of_champions")
        || lower.contains("pickaxe_id_376_fncs")
        || lower.contains("pickaxe_id_804_fncss20male")
        || lower.contains("pickaxe_fncs_s32")
        || lower.contains("pickaxe_fncschampion")
}

pub fn is_permanent_exclusive_item(item: &FncsCosmetic) -> bool {
    is_permanent_exclusive_template(&item.template_id)
        || item.name.to_ascii_lowercase().contains("axe of champions")
        || item
            .name
            .to_ascii_lowercase()
            .contains("blade of champions")
}

/// Base V-Bucks value for an item based on its Athena template category.
pub fn template_price(template_id: &str) -> i64 {
    let category = template_id
        .split_once(':')
        .map(|(category, _)| category)
        .unwrap_or(template_id);
    match category {
        "AthenaCharacter" => 1500,
        "AthenaPickaxe" => 800,
        "AthenaGlider" => 800,
        "AthenaBackpack" => 600,
        "AthenaItemWrap" => 500,
        "AthenaDance" => 500,
        "AthenaSkyDiveContrail" => 300,
        "AthenaMusicPack"
        | "AthenaLoadingScreen"
        | "AthenaBannerToken"
        | "AthenaSpray"
        | "AthenaEmoji"
        | "AthenaToy" => 200,
        "AthenaShoe" => 1000,
        _ => 500,
    }
}

/// Dynamic bundle discount based on how many sellable items are in the
/// bundle. Larger sets receive a deeper discount.
pub fn dynamic_bundle_discount_percent(template_ids: &[String]) -> u32 {
    let count = template_ids
        .iter()
        .filter(|t| !is_permanent_exclusive_template(t))
        .count();
    match count {
        0..=1 => 0,
        2..=3 => 10,
        4..=6 => 15,
        7..=15 => 20,
        _ => 25,
    }
}

pub fn sum_template_prices(template_ids: &[String]) -> i64 {
    let mut seen = BTreeSet::new();
    template_ids
        .iter()
        .filter(|t| !is_permanent_exclusive_template(t))
        .filter(|t| seen.insert((*t).clone()))
        .map(|t| template_price(t))
        .sum()
}

/// Compute the discounted V-Bucks price. Permanent champion weapons are
/// excluded from the sold bundle and never contribute to the price.
pub fn dynamic_bundle_price(template_ids: &[String]) -> i64 {
    let sum = sum_template_prices(template_ids);
    if sum <= 0 {
        return 0;
    }
    let discount = dynamic_bundle_discount_percent(template_ids);
    ((sum * (100 - discount as i64)) / 100).max(100)
}

/// Filter permanent champion exclusives out of an arbitrary template list and
/// deduplicate it. Used by Cup shop releases and partial-ownership pricing.
pub fn sellable_template_ids_list(template_ids: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    template_ids
        .iter()
        .filter(|t| !is_permanent_exclusive_template(t))
        .filter(|t| seen.insert((*t).to_ascii_lowercase()))
        .cloned()
        .collect()
}

pub fn sellable_template_ids(bundle: &FncsBundle) -> Vec<String> {
    bundle
        .template_ids
        .iter()
        .filter(|t| !is_permanent_exclusive_template(t))
        .cloned()
        .collect()
}

pub fn shop_bundle_price(bundle: &FncsBundle) -> i64 {
    dynamic_bundle_price(&sellable_template_ids(bundle))
}

// ---------------------------------------------------------------------------
// SQLite catalog cache + sync queue
// ---------------------------------------------------------------------------

fn insert_bundle_tx(
    tx: &rusqlite::Transaction<'_>,
    bundle: &FncsBundle,
    now: &str,
) -> Result<(), String> {
    let template_ids_json = serde_json::to_string(&bundle.template_ids)
        .map_err(|e| format!("bundle templates serialize failed: {e}"))?;
    let exclusive_json = serde_json::to_string(&bundle.champion_exclusive_template_ids)
        .map_err(|e| format!("bundle exclusives serialize failed: {e}"))?;
    let aliases_json = serde_json::to_string(&bundle.aliases)
        .map_err(|e| format!("bundle aliases serialize failed: {e}"))?;
    tx.execute(
        "INSERT INTO fncs_bundles (bundle_id, kind, chapter, name, set_backend_value, \
         template_ids_json, champion_exclusive_json, aliases_json, source, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
         ON CONFLICT(bundle_id) DO UPDATE SET kind = excluded.kind, chapter = excluded.chapter, \
         name = excluded.name, set_backend_value = excluded.set_backend_value, \
         template_ids_json = excluded.template_ids_json, \
         champion_exclusive_json = excluded.champion_exclusive_json, \
         aliases_json = excluded.aliases_json, source = excluded.source, \
         updated_at = excluded.updated_at",
        params![
            bundle.bundle_id,
            bundle.kind,
            bundle.chapter as i64,
            bundle.name,
            bundle.set_backend_value,
            template_ids_json,
            exclusive_json,
            aliases_json,
            bundle.source,
            now
        ],
    )
    .map_err(|e| format!("fncs bundle write failed: {e}"))?;
    Ok(())
}

/// Seed every pre-loaded FNCS/Monthly Cup bundle into SQLite (idempotent).
pub fn ensure_seeded_in_db(db: &DbPool) -> Result<usize, String> {
    let bundles = all_bundles();
    let now = Utc::now().to_rfc3339();
    db.with_tx(|tx| {
        for bundle in &bundles {
            insert_bundle_tx(tx, bundle, &now)?;
        }
        Ok(bundles.len())
    })
}

/// Persist discovered bundles to the catalog cache and enqueue newly found
/// sets/local files for rotation.
pub fn persist_discovery(
    db: &DbPool,
    discovery: &DiscoveryResult,
    detected_from: &str,
) -> Result<usize, String> {
    let now = Utc::now().to_rfc3339();
    let bundles = discovery.all_bundles();
    db.with_tx(|tx| {
        let mut queued = 0usize;
        for bundle in &bundles {
            insert_bundle_tx(tx, bundle, &now)?;
            let payload = serde_json::to_string(bundle)
                .map_err(|e| format!("sync queue payload failed: {e}"))?;
            tx.execute(
                "INSERT INTO fncs_sync_queue (bundle_id, kind, chapter, name, set_backend_value, \
                 payload_json, detected_from, queued_at, processed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(bundle_id) DO UPDATE SET kind = excluded.kind, \
                 chapter = excluded.chapter, name = excluded.name, \
                 set_backend_value = excluded.set_backend_value, payload_json = excluded.payload_json, \
                 detected_from = excluded.detected_from, queued_at = excluded.queued_at, \
                 processed_at = NULL",
                params![
                    bundle.bundle_id,
                    bundle.kind,
                    bundle.chapter as i64,
                    bundle.name,
                    bundle.set_backend_value,
                    payload,
                    detected_from,
                    now,
                    Option::<String>::None,
                ],
            )
            .map_err(|e| format!("sync queue write failed: {e}"))?;
            queued += 1;
        }
        for file in &discovery.local_files {
            let payload = serde_json::to_string(file)
                .map_err(|e| format!("local scan payload failed: {e}"))?;
            tx.execute(
                "INSERT INTO fncs_sync_queue (bundle_id, kind, chapter, name, set_backend_value, \
                 payload_json, detected_from, queued_at, processed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(bundle_id) DO UPDATE SET kind = excluded.kind, \
                 chapter = excluded.chapter, name = excluded.name, \
                 set_backend_value = excluded.set_backend_value, payload_json = excluded.payload_json, \
                 detected_from = excluded.detected_from, queued_at = excluded.queued_at, \
                 processed_at = NULL",
                params![
                    file.bundle_id,
                    BUNDLE_KIND_CUP_EXCLUSIVE,
                    file.chapter as i64,
                    format!("Local scan: {}", file.file_name),
                    "LOCAL_PAK_SCAN",
                    payload,
                    detected_from,
                    now,
                    Option::<String>::None,
                ],
            )
            .map_err(|e| format!("local scan queue write failed: {e}"))?;
            queued += 1;
        }
        Ok(queued)
    })
}

/// Number of queued (not yet processed) discovered sets/files in SQLite.
pub fn pending_sync_queue_count(db: &DbPool) -> Result<usize, String> {
    db.with_read(|conn| {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM fncs_sync_queue WHERE processed_at IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("sync queue count failed: {e}"))?;
        Ok(count.max(0) as usize)
    })
}

pub fn sync_state_json() -> Value {
    let majors = fncs_major_bundles();
    let cups = cup_exclusive_bundles();
    let chapters: BTreeSet<u32> = majors
        .iter()
        .chain(cups.iter())
        .map(|b| b.chapter)
        .filter(|c| *c > 0)
        .collect();
    json!({
        "seededItems": seeded_items().len(),
        "discoveredItems": discovered_catalog().items.len(),
        "fncsMajorBundles": majors.len(),
        "cupExclusiveBundles": cups.len(),
        "chapters": chapters,
        "localFiles": discovered_catalog().local_files.len(),
        "permanentExclusiveTemplates": PERMANENT_CHAMPION_EXCLUSIVE_TEMPLATES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preseeded_catalog_has_all_chapters_and_real_ids() {
        let items = seeded_items();
        assert!(items.iter().any(|i| {
            i.template_id == "AthenaCharacter:CID_478_Athena_Commando_F_WorldCup" && i.chapter == 1
        }));
        assert!(matching_items("World Cup Warrior")
            .iter()
            .any(|i| i.id == "CID_478_Athena_Commando_F_WorldCup"));
        assert!(matching_items("FNCS Invader")
            .iter()
            .any(|i| i.name == "FNCS Invader"));
        for name in [
            "Victor Elite",
            "Major Glory",
            "Championship Aura",
            "Striker Senpai",
            "Cosmic Infinity",
            "Champion Siren",
            "Champion Crystal",
            "Champion Kuno",
            "Champion Kyra",
            "Dummy Supreme",
            "Burn Bright",
            "Competitor's Skyblades",
        ] {
            assert!(
                matching_items(name).iter().any(|i| i
                    .name
                    .to_ascii_lowercase()
                    .contains(&name.to_ascii_lowercase())
                    || i.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))),
                "missing seeded item {name}"
            );
        }
        let majors = fncs_major_bundles();
        let cups = cup_exclusive_bundles();
        for chapter in 1..=8 {
            assert!(
                majors.iter().any(|b| b.chapter == chapter),
                "missing FNCS major bundle for chapter {chapter}"
            );
            assert!(
                cups.iter().any(|b| b.chapter == chapter),
                "missing cup bundle for chapter {chapter}"
            );
        }
        assert!(majors.iter().any(|b| b.name.contains("World Cup")));
        assert!(majors.iter().any(|b| b.name.contains("FNCS Invader")));
        assert!(majors.iter().any(|b| b.name.contains("Chapter 7")));
    }

    #[test]
    fn future_builds_inherit_chapter_bundles_without_ceiling() {
        let bundle = primary_bundle_for_chapter(12, BUNDLE_KIND_FNCS_MAJOR).unwrap();
        assert_eq!(bundle.chapter, 12);
        assert!(bundle.bundle_id.contains("ch12"));
        assert!(!bundle.template_ids.is_empty());
    }

    #[test]
    fn api_discovery_matches_all_rules_and_groups_complete_sets() {
        let fixture = json!({
            "status": 200,
            "data": [
                {
                    "id": "Character_TestFncsFuture",
                    "name": "Future FNCS Champion",
                    "type": {"value": "outfit"},
                    "set": {"value": "Future FNCS Set", "backendValue": "FNCS_Future"},
                    "introduction": {"chapter": "8"},
                    "gameplayTags": ["Cosmetics.Source.FNCS"]
                },
                {
                    "id": "Backpack_TestFncsFuture",
                    "name": "Future Champion Back Bling",
                    "type": {"value": "backpack"},
                    "set": {"value": "Future FNCS Set", "backendValue": "FNCS_Future"},
                    "introduction": {"chapter": "8"},
                    "gameplayTags": []
                },
                {
                    "id": "Pickaxe_TestBlade",
                    "name": "Blade of Champions",
                    "type": {"value": "pickaxe"},
                    "set": {"value": "Future FNCS Set", "backendValue": "FNCS_Future"},
                    "introduction": {"chapter": "8"}
                },
                {
                    "id": "Character_RankedTournamentTest",
                    "name": "Ranked Tournament Outfit",
                    "type": {"value": "outfit"},
                    "set": {"value": "Competitive Cup", "backendValue": "Cup_Competitive"},
                    "introduction": {"chapter": "9"},
                    "gameplayTags": ["Cosmetics.Source.Tournament"]
                },
                {
                    "id": "Wrap_PromoOnly",
                    "name": "Promo Wrap",
                    "type": {"value": "wrap"},
                    "set": {"value": "Promo", "backendValue": "Promo_Set"},
                    "gameplayTags": ["Cosmetics.Source.Promo"]
                },
                {
                    "id": "CID_Unrelated",
                    "name": "Unrelated Outfit",
                    "type": {"value": "outfit"},
                    "set": {"value": "Other", "backendValue": "Other"},
                    "gameplayTags": []
                }
            ]
        });
        let result = discover_from_api_json(&fixture);
        assert!(result.matched_items >= 4);
        let future_major = result
            .fncs_major_bundles
            .iter()
            .find(|b| b.set_backend_value == "FNCS_Future")
            .expect("FNCS future bundle");
        assert_eq!(future_major.chapter, 8);
        assert_eq!(future_major.template_ids.len(), 3);
        assert_eq!(future_major.champion_exclusive_template_ids.len(), 1);
        assert!(future_major
            .template_ids
            .contains(&"AthenaBackpack:Backpack_TestFncsFuture".to_string()));
        assert!(!future_major
            .template_ids
            .iter()
            .any(|t| t.contains("Unrelated")));
        let cup = result
            .cup_exclusive_bundles
            .iter()
            .find(|b| b.set_backend_value == "Cup_Competitive")
            .expect("cup bundle");
        assert_eq!(cup.chapter, 9);
        assert!(cup
            .template_ids
            .contains(&"AthenaCharacter:Character_RankedTournamentTest".to_string()));
        // Promo-tag-only item is matched and grouped too.
        assert!(result.items.iter().any(|i| i.id == "Wrap_PromoOnly"));
        // Unrelated item is excluded.
        assert!(!result.items.iter().any(|i| i.id == "CID_Unrelated"));
    }

    #[test]
    fn local_utoc_pak_scan_enqueues_matching_files() {
        let root =
            std::env::temp_dir().join(format!("projectr_fncs_scan_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("FNCS_Chapter9_Champion_Assets.utoc"), b"x").unwrap();
        fs::write(root.join("nested").join("Ranked_Blitz_P.pak"), b"x").unwrap();
        fs::write(root.join("Unrelated_Music.pak"), b"x").unwrap();
        let files = scan_local_pak_files(&root);
        assert_eq!(files.len(), 2);
        assert!(files
            .iter()
            .any(|f| f.file_name.contains("Chapter9") && f.chapter == 9));
        assert!(files.iter().all(|f| f.queued));
        let discovery = scan_local_pak_directory(&root);
        assert_eq!(discovery.local_files.len(), 2);
        assert_eq!(discovery.cup_exclusive_bundles.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn permanent_exclusives_never_price_or_sell_and_discount_is_dynamic() {
        assert!(is_permanent_exclusive_template(
            "AthenaPickaxe:Pickaxe_FNCSChampion"
        ));
        assert!(is_permanent_exclusive_template(
            "AthenaPickaxe:Pickaxe_FNCS_S32"
        ));
        assert!(!is_permanent_exclusive_template(
            "AthenaCharacter:CID_A_365_Athena_Commando_F_FNCS_Blue"
        ));
        let one = vec!["AthenaCharacter:CID_One".to_string()];
        let three = vec![
            "AthenaCharacter:CID_One".to_string(),
            "AthenaBackpack:BID_One".to_string(),
            "AthenaPickaxe:Pickaxe_One".to_string(),
        ];
        let five = vec![
            "AthenaCharacter:CID_One".to_string(),
            "AthenaBackpack:BID_One".to_string(),
            "AthenaPickaxe:Pickaxe_One".to_string(),
            "AthenaGlider:Glider_One".to_string(),
            "AthenaItemWrap:Wrap_One".to_string(),
        ];
        assert_eq!(dynamic_bundle_discount_percent(&one), 0);
        assert_eq!(dynamic_bundle_discount_percent(&three), 10);
        assert_eq!(dynamic_bundle_discount_percent(&five), 15);
        let price_one = dynamic_bundle_price(&one);
        let price_three = dynamic_bundle_price(&three);
        let price_five = dynamic_bundle_price(&five);
        assert!(price_three < sum_template_prices(&three));
        assert!(price_five < sum_template_prices(&five));
        assert!(price_five > price_one);
        let bundle = FncsBundle {
            bundle_id: "x".to_string(),
            kind: BUNDLE_KIND_FNCS_MAJOR.to_string(),
            chapter: 6,
            name: "X".to_string(),
            set_backend_value: "FNCS".to_string(),
            template_ids: vec![
                "AthenaCharacter:CID_One".to_string(),
                "AthenaPickaxe:Pickaxe_FNCSChampion".to_string(),
            ],
            champion_exclusive_template_ids: vec!["AthenaPickaxe:Pickaxe_FNCSChampion".to_string()],
            aliases: Vec::new(),
            source: "test".to_string(),
            items: Vec::new(),
        };
        let sellable = sellable_template_ids(&bundle);
        assert_eq!(sellable, vec!["AthenaCharacter:CID_One".to_string()]);
        assert!(!sellable.iter().any(|t| t.contains("FNCSChampion")));
        assert_eq!(shop_bundle_price(&bundle), 1500);
    }

    #[test]
    fn apply_discovery_adds_future_chapter_bundle_to_live_catalog() {
        reset_discovered_catalog_for_tests();
        let fixture = json!({
            "data": [{
                "id": "CID_Chapter12_FNCSChampion",
                "name": "Chapter 12 FNCS Champion",
                "type": {"value": "outfit"},
                "set": {"value": "FNCS", "backendValue": "FNCS_Ch12"},
                "introduction": {"chapter": "12"}
            }]
        });
        let result = discover_from_api_json(&fixture);
        apply_discovery_result(&result);
        let found = primary_bundle_for_chapter(12, BUNDLE_KIND_FNCS_MAJOR).unwrap();
        assert_eq!(found.bundle_id, "fncs_sync_ch12_fncs_ch12");
        assert!(fncs_major_bundles().iter().any(|b| b.chapter == 12));
        reset_discovered_catalog_for_tests();
    }
}
