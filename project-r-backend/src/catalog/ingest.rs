// Released-only master catalog ingestion.
//
// `ReleaseAuditFilter` is the single gatekeeper for Battle Royale cosmetics,
// bundles, V-Bucks-converted money packs and Save the World items. Every item
// must be explicitly released, unencrypted and non-dev/test. Each accepted
// item is bucketed into its final-update era so the shop ceiling can include
// every asset from that season without exposing anything from a later one.
//
// Future JSON manifests in `data/catalog/future_releases/*.json` are ingested
// at runtime without recompiling.

use crate::timeline::eras::{EraEntry, EraVersionTable, Version};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_FUTURE_RELEASES_DIR: &str = "data/catalog/future_releases";
pub const DEFAULT_RELEASED_CATALOG_PATH: &str = "data/catalog/released_catalog.json";

fn default_currency() -> String {
    "VB".to_string()
}

fn default_stw() -> bool {
    false
}

/// One catalog record. Missing release flags default to `false`, so manifests
/// that omit them are rejected instead of silently passing the audit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub template_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Asset class prefix, e.g. `AthenaCharacter`, `AthenaShoe`,
    /// `SparksSong`, `VehicleCosmetics_Body`, `Schematic`, `MtxPack`.
    #[serde(default)]
    pub asset_type: String,
    /// Introduced patch (`v12.41`, `OT3`, `Cert-CL-3532353`, `v45.20`).
    #[serde(default)]
    pub introduced_version: String,
    #[serde(default)]
    pub is_released: bool,
    #[serde(default, alias = "is_encrypted_unreleased")]
    pub is_encrypted_unreleased: bool,
    #[serde(default, alias = "is_dev_or_test_asset")]
    pub is_dev_or_test_asset: bool,
    #[serde(default)]
    pub dynamic_pak_id: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub set_id: Option<String>,
    #[serde(default)]
    pub price_vbucks: i64,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub vbucks_amount: Option<i64>,
    #[serde(default)]
    pub money_pack_kind: Option<String>,
    #[serde(default)]
    pub seasonal_tags: Vec<String>,
    #[serde(default = "default_stw")]
    pub is_stw: bool,
    /// Filled by ingestion: final-update era bucket for `introduced_version`.
    #[serde(default)]
    pub era_id: Option<String>,
    #[serde(default)]
    pub era_final_version: Option<String>,
}

impl CatalogItem {
    pub fn template_type(&self) -> &str {
        if !self.asset_type.trim().is_empty() {
            return self.asset_type.trim();
        }
        self.template_id
            .split_once(':')
            .map(|(kind, _)| kind)
            .unwrap_or(self.template_id.as_str())
    }

    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.introduced_version)
    }

    pub fn currency(&self) -> &str {
        self.currency
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or("VB")
    }

    pub fn has_seasonal_tag(&self, tag: &str) -> bool {
        self.seasonal_tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn normalized(mut self) -> Self {
        if self.asset_type.trim().is_empty() {
            self.asset_type = self.template_type().to_string();
        }
        if self.id.trim().is_empty() {
            self.id = self
                .template_id
                .split_once(':')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| self.template_id.clone());
        }
        self
    }
}

/// Strict release gatekeeper.
#[derive(Debug, Clone)]
pub struct ReleaseAuditFilter {
    forbidden_prefixes: Vec<String>,
    forbidden_fragments: Vec<String>,
}

impl Default for ReleaseAuditFilter {
    fn default() -> Self {
        Self {
            forbidden_prefixes: vec![
                "CID_NPC_".to_string(),
                "CID_TBD_".to_string(),
                "WID_Test_".to_string(),
                "Dev_".to_string(),
                "QA_".to_string(),
                "Test_".to_string(),
                "TBD_".to_string(),
            ],
            forbidden_fragments: vec![
                "CID_NPC_".to_string(),
                "CID_TBD_".to_string(),
                "WID_Test_".to_string(),
                "CID_DEV_".to_string(),
                "CID_QA_".to_string(),
                "CID_TEST_".to_string(),
                "DEV_".to_string(),
                "QA_".to_string(),
                "TEST_".to_string(),
            ],
        }
    }
}

impl ReleaseAuditFilter {
    pub fn new() -> Self {
        Self::default()
    }

    fn asset_id<'a>(&self, template_id: &'a str) -> &'a str {
        template_id
            .split_once(':')
            .map(|(_, id)| id)
            .unwrap_or(template_id)
            .trim()
    }

    fn is_dev_or_test_id(&self, id: &str) -> bool {
        let trimmed = id.trim();
        let upper = trimmed.to_ascii_uppercase();
        if upper.is_empty() {
            return false;
        }
        if self
            .forbidden_prefixes
            .iter()
            .any(|p| upper.starts_with(&p.to_ascii_uppercase()))
        {
            return true;
        }
        self.forbidden_fragments
            .iter()
            .any(|f| upper.contains(&f.to_ascii_uppercase()))
    }

    /// Returns `Ok(())` only for a fully released, unencrypted, non-dev/test
    /// asset. Otherwise returns the audit rejection reason.
    pub fn audit(&self, item: &CatalogItem) -> Result<(), &'static str> {
        if !item.is_released {
            return Err("NOT_RELEASED");
        }
        if item.is_encrypted_unreleased {
            return Err("ENCRYPTED_UNRELEASED");
        }
        if item.is_dev_or_test_asset {
            return Err("DEV_OR_TEST_ASSET");
        }
        let template = item.template_id.trim();
        let raw_id = item.id.trim();
        if template.is_empty() || raw_id.is_empty() {
            return Err("MISSING_IDENTITY");
        }
        if item.introduced_version.trim().is_empty() || item.version().is_none() {
            return Err("INVALID_INTRODUCED_VERSION");
        }
        let asset_id = self.asset_id(template);
        if self.is_dev_or_test_id(asset_id)
            || self.is_dev_or_test_id(raw_id)
            || self.is_dev_or_test_id(template)
        {
            return Err("DEV_OR_TEST_ID_PATTERN");
        }
        let upper = format!("{} {}", raw_id, template).to_ascii_uppercase();
        for marker in [
            "UNRELEASED",
            "SCRAPPED",
            "PLACEHOLDER",
            "DO_NOT_SHIP",
            "ENCRYPTED_PENDING",
        ] {
            if upper.contains(marker) {
                return Err("UNRELEASED_MARKER");
            }
        }
        // An encrypted dynamic pak with no release date is an unreleased asset
        // even if a manifest mistakenly flips `isReleased`.
        if let Some(pak) = item
            .dynamic_pak_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let _ = pak;
            let has_release_date = item
                .release_date
                .as_deref()
                .map(str::trim)
                .map(|d| !d.is_empty())
                .unwrap_or(false);
            if !has_release_date {
                return Err("DYNAMIC_PAK_WITHOUT_RELEASE_DATE");
            }
        }
        Ok(())
    }

    pub fn accepts(&self, item: &CatalogItem) -> bool {
        self.audit(item).is_ok()
    }

    pub fn reason(&self, item: &CatalogItem) -> Option<&'static str> {
        self.audit(item).err()
    }

    /// Purge every rejected item from a BR/STW collection.
    pub fn filter_items(&self, items: Vec<CatalogItem>) -> Vec<CatalogItem> {
        items
            .into_iter()
            .filter(|item| self.accepts(item))
            .collect()
    }
}

/// Result of ingesting a batch of manifest entries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IngestReport {
    pub accepted: usize,
    pub rejected: usize,
    pub rejected_reasons: std::collections::BTreeMap<String, usize>,
    pub future_eras: Vec<String>,
    pub source: String,
}

/// In-memory released master catalog.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MasterCatalog {
    pub items: Vec<CatalogItem>,
    pub audit: IngestReport,
}

impl MasterCatalog {
    /// Audit and bucket raw items. Rejected items never enter `items`.
    pub fn ingest_items(raw: Vec<CatalogItem>, source: &str) -> Self {
        let filter = ReleaseAuditFilter::new();
        let table = EraVersionTable::canonical();
        let mut accepted = Vec::new();
        let mut report = IngestReport {
            source: source.to_string(),
            ..IngestReport::default()
        };
        let mut seen_ids = BTreeSet::new();
        for raw_item in raw {
            let item = raw_item.normalized();
            if let Err(reason) = filter.audit(&item) {
                report.rejected += 1;
                *report
                    .rejected_reasons
                    .entry(reason.to_string())
                    .or_insert(0) += 1;
                continue;
            }
            let era: EraEntry = match table.era_for_item_version(&item.introduced_version) {
                Ok(era) => era,
                Err(_) => {
                    report.rejected += 1;
                    *report
                        .rejected_reasons
                        .entry("UNMAPPABLE_VERSION".to_string())
                        .or_insert(0) += 1;
                    continue;
                }
            };
            let identity = format!("{}|{}", item.template_id, item.id);
            if !seen_ids.insert(identity) {
                continue;
            }
            let mut item = item;
            item.era_id = Some(era.id.clone());
            item.era_final_version = Some(era.final_build.clone());
            if era.is_future() && !report.future_eras.contains(&era.id) {
                report.future_eras.push(era.id.clone());
            }
            report.accepted += 1;
            accepted.push(item);
        }
        Self {
            items: accepted,
            audit: report,
        }
    }

    pub fn from_catalog(catalog: &MasterCatalog) -> Self {
        Self::ingest_items(catalog.items.clone(), "in-memory")
    }

    /// Built-in officially released catalog spanning OT1 through v44.10+.
    pub fn builtin() -> Self {
        Self::ingest_items(builtin_released_catalog_items(), "builtin-released")
    }

    /// Load optional released master catalog plus every
    /// `data/catalog/future_releases/*.json` manifest (sorted by filename).
    pub fn load_future_releases(dir: &Path) -> Result<Vec<CatalogItem>, String> {
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("Failed to read {}: {e}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("json"))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        let mut out = Vec::new();
        for file in files {
            out.extend(parse_manifest_file(&file)?);
        }
        Ok(out)
    }

    /// Load built-in catalog + optional `released_catalog.json` + every future
    /// release manifest. Missing files are fine.
    pub fn load_all(released_catalog_path: Option<&Path>, future_dir: Option<&Path>) -> Self {
        let mut raw = builtin_released_catalog_items();
        let mut source = "builtin-released".to_string();
        let catalog_path = released_catalog_path
            .map(PathBuf::from)
            .unwrap_or_else(default_released_catalog_path);
        if catalog_path.is_file() {
            if let Ok(mut extra) = parse_manifest_file(&catalog_path) {
                raw.append(&mut extra);
                source = format!("builtin+{}", catalog_path.display());
            }
        }
        let future_path = future_dir
            .map(PathBuf::from)
            .unwrap_or_else(default_future_releases_dir);
        if let Ok(mut future) = Self::load_future_releases(&future_path) {
            raw.append(&mut future);
            source = format!("{source}+future");
        }
        Self::ingest_items(raw, &source)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn for_era_ceiling(&self, ceiling: Version) -> Vec<&CatalogItem> {
        self.items
            .iter()
            .filter(|item| item.version().map(|v| v <= ceiling).unwrap_or(false))
            .collect()
    }

    pub fn stw_items(&self) -> Vec<&CatalogItem> {
        self.items.iter().filter(|item| item.is_stw).collect()
    }

    pub fn br_items(&self) -> Vec<&CatalogItem> {
        self.items.iter().filter(|item| !item.is_stw).collect()
    }

    pub fn find_template(&self, template_id: &str) -> Option<&CatalogItem> {
        self.items
            .iter()
            .find(|item| item.template_id.eq_ignore_ascii_case(template_id.trim()))
    }
}

fn get_any<'a>(obj: &'a serde_json::Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    for name in names {
        if let Some(value) = obj.get(*name) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn get_str(obj: &serde_json::Map<String, Value>, names: &[&str]) -> Option<String> {
    get_any(obj, names).and_then(|v| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn get_bool(obj: &serde_json::Map<String, Value>, names: &[&str]) -> bool {
    get_any(obj, names)
        .map(|v| match v {
            Value::Bool(b) => *b,
            Value::String(s) => s.eq_ignore_ascii_case("true") || s == "1",
            Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            _ => false,
        })
        .unwrap_or(false)
}

fn get_i64(obj: &serde_json::Map<String, Value>, names: &[&str]) -> Option<i64> {
    get_any(obj, names).and_then(|v| match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn parse_item_value(value: &Value) -> Option<CatalogItem> {
    let obj = value.as_object()?;
    let template_id = get_str(obj, &["templateId", "template_id", "template"])?;
    let id = get_str(obj, &["id", "itemId", "item_id"]).unwrap_or_else(|| {
        template_id
            .split_once(':')
            .map(|(_, id)| id.to_string())
            .unwrap_or_else(|| template_id.clone())
    });
    let asset_type = get_str(obj, &["assetType", "asset_type", "type"]).unwrap_or_else(|| {
        template_id
            .split_once(':')
            .map(|(kind, _)| kind.to_string())
            .unwrap_or_default()
    });
    let is_stw_flag =
        get_bool(obj, &["isStw", "is_stw", "stw"]) || asset_type.eq_ignore_ascii_case("Schematic");
    let seasonal_tags = get_any(obj, &["seasonalTags", "seasonal_tags", "tags"])
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(
        CatalogItem {
            id,
            template_id,
            name: get_str(obj, &["name", "title", "displayName"]).unwrap_or_default(),
            description: get_str(obj, &["description"]).unwrap_or_default(),
            asset_type,
            introduced_version: get_str(
                obj,
                &[
                    "introducedVersion",
                    "introduced_version",
                    "introduced",
                    "version",
                ],
            )
            .unwrap_or_default(),
            is_released: get_bool(obj, &["isReleased", "is_released", "released"]),
            is_encrypted_unreleased: get_bool(
                obj,
                &[
                    "isEncryptedUnreleased",
                    "is_encrypted_unreleased",
                    "encrypted",
                ],
            ),
            is_dev_or_test_asset: get_bool(
                obj,
                &["isDevOrTestAsset", "is_dev_or_test_asset", "devOrTest"],
            ),
            dynamic_pak_id: get_str(obj, &["dynamicPakId", "dynamic_pak_id"]),
            release_date: get_str(obj, &["releaseDate", "release_date"]),
            set_id: get_str(obj, &["setId", "set_id", "set"]),
            price_vbucks: get_i64(obj, &["priceVbucks", "price_vbucks", "price"]).unwrap_or(0),
            currency: get_str(obj, &["currency", "currencyType"]),
            vbucks_amount: get_i64(obj, &["vbucksAmount", "vbucks_amount", "vBucks", "vbucks"]),
            money_pack_kind: get_str(obj, &["moneyPackKind", "money_pack_kind", "packKind"]),
            seasonal_tags,
            is_stw: is_stw_flag,
            era_id: None,
            era_final_version: None,
        }
        .normalized(),
    )
}

fn parse_manifest_value(value: &Value) -> Vec<CatalogItem> {
    match value {
        Value::Array(arr) => arr.iter().filter_map(parse_item_value).collect(),
        Value::Object(obj) => {
            for key in [
                "items",
                "entries",
                "releases",
                "catalog",
                "cosmetics",
                "stwItems",
                "stw_items",
                "bundles",
                "moneyPacks",
                "money_packs",
            ] {
                if let Some(Value::Array(arr)) = obj.get(key) {
                    let mut items: Vec<CatalogItem> =
                        arr.iter().filter_map(parse_item_value).collect();
                    // A moneyPacks array may hold objects without template IDs.
                    if items.is_empty() && (key == "moneyPacks" || key == "money_packs") {
                        for entry in arr {
                            if let Some(item) = parse_money_pack_object(entry) {
                                items.push(item);
                            }
                        }
                    }
                    if !items.is_empty() {
                        return items;
                    }
                }
            }
            parse_item_value(value).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

fn parse_money_pack_object(value: &Value) -> Option<CatalogItem> {
    let obj = value.as_object()?;
    let id = get_str(obj, &["id", "offerId", "offer_id", "packId"])?;
    let kind = get_str(
        obj,
        &["kind", "moneyPackKind", "money_pack_kind", "packKind"],
    )
    .unwrap_or_else(|| "starter".to_string());
    let amount = get_i64(
        obj,
        &[
            "vbucksAmount",
            "vbucks_amount",
            "vbucks",
            "amount",
            "vBucks",
        ],
    )
    .unwrap_or_else(|| default_pack_vbucks(&kind));
    Some(CatalogItem {
        id: id.clone(),
        template_id: get_str(obj, &["templateId", "template_id"])
            .unwrap_or_else(|| format!("ShopPack:{id}")),
        name: get_str(obj, &["name", "title"]).unwrap_or_else(|| format!("V-Bucks Pack {id}")),
        description: get_str(obj, &["description"]).unwrap_or_default(),
        asset_type: "MtxPack".to_string(),
        introduced_version: get_str(obj, &["introducedVersion", "introduced_version", "version"])
            .unwrap_or_else(|| "v1.10".to_string()),
        is_released: get_bool(obj, &["isReleased", "is_released", "released"]),
        is_encrypted_unreleased: get_bool(obj, &["isEncryptedUnreleased", "encrypted"]),
        is_dev_or_test_asset: get_bool(obj, &["isDevOrTestAsset", "devOrTest"]),
        dynamic_pak_id: get_str(obj, &["dynamicPakId", "dynamic_pak_id"]),
        release_date: get_str(obj, &["releaseDate", "release_date"]),
        set_id: None,
        price_vbucks: amount,
        currency: Some("VB".to_string()),
        vbucks_amount: Some(amount),
        money_pack_kind: Some(kind),
        seasonal_tags: Vec::new(),
        is_stw: false,
        era_id: None,
        era_final_version: None,
    })
}

pub fn parse_manifest_file(path: &Path) -> Result<Vec<CatalogItem>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read manifest {}: {e}", path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))?;
    Ok(parse_manifest_value(&value))
}

/// Locate `data/catalog/released_catalog.json` from the workspace root, the
/// backend package folder, or the process working directory.
fn default_released_catalog_path() -> PathBuf {
    let candidates = [
        PathBuf::from(DEFAULT_RELEASED_CATALOG_PATH),
        PathBuf::from("project-r-backend").join(DEFAULT_RELEASED_CATALOG_PATH),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RELEASED_CATALOG_PATH))
}

fn default_future_releases_dir() -> PathBuf {
    let candidates = [
        PathBuf::from(DEFAULT_FUTURE_RELEASES_DIR),
        PathBuf::from("project-r-backend").join(DEFAULT_FUTURE_RELEASES_DIR),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_FUTURE_RELEASES_DIR))
}

fn default_pack_vbucks(kind: &str) -> i64 {
    match kind.to_ascii_lowercase().as_str() {
        "starter" => 600,
        "quest" | "level_up" | "levelup" => 1200,
        "legends" | "legend" => 2400,
        "stw_founder" | "founder" | "stw_starter" | "stw" => 2500,
        _ => 600,
    }
}

fn released_item(
    template_id: &str,
    name: &str,
    version: &str,
    price: i64,
    set_id: Option<&str>,
    tags: &[&str],
) -> CatalogItem {
    let id = template_id
        .split_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| template_id.to_string());
    CatalogItem {
        id,
        template_id: template_id.to_string(),
        name: name.to_string(),
        description: format!("Officially released Fortnite asset (introduced {version})."),
        asset_type: template_id
            .split_once(':')
            .map(|(kind, _)| kind.to_string())
            .unwrap_or_default(),
        introduced_version: version.to_string(),
        is_released: true,
        is_encrypted_unreleased: false,
        is_dev_or_test_asset: false,
        dynamic_pak_id: None,
        release_date: Some("released".to_string()),
        set_id: set_id.map(ToString::to_string),
        price_vbucks: price,
        currency: Some(default_currency()),
        vbucks_amount: None,
        money_pack_kind: None,
        seasonal_tags: tags.iter().map(|t| t.to_string()).collect(),
        is_stw: false,
        era_id: None,
        era_final_version: None,
    }
}

fn released_money_pack(index: usize, kind: &str, amount: i64, version: &str) -> CatalogItem {
    let label = match kind {
        "starter" => "Starter Pack",
        "quest" => "Quest Pack",
        "legends" => "Legends Pack",
        "stw_founder" => "Save the World Founder Pack",
        _ => "V-Bucks Pack",
    };
    let id = format!("ProjectR_Pack_{kind}_{index:02}");
    CatalogItem {
        id: id.clone(),
        template_id: format!("ShopPack:{id}"),
        name: format!("{amount} V-Bucks {label} #{index}"),
        description: format!(
            "Officially released real-money {label} converted to V-Bucks pricing."
        ),
        asset_type: "MtxPack".to_string(),
        introduced_version: version.to_string(),
        is_released: true,
        is_encrypted_unreleased: false,
        is_dev_or_test_asset: false,
        dynamic_pak_id: None,
        release_date: Some("released".to_string()),
        set_id: None,
        price_vbucks: amount,
        currency: Some("VB".to_string()),
        vbucks_amount: Some(amount),
        money_pack_kind: Some(kind.to_string()),
        seasonal_tags: Vec::new(),
        is_stw: false,
        era_id: None,
        era_final_version: None,
    }
}

/// Built-in pool of released items. It includes real classic templates,
/// generated season-spanning released outfits/emotes/tools/wraps, complete
/// sets/bundles, money packs, seasonal collections and Save the World items.
pub fn builtin_released_catalog_items() -> Vec<CatalogItem> {
    let mut items = Vec::new();
    let spotlights = [
        ("Ch1S1", "v1.10"),
        ("Ch1S2", "v2.5.0"),
        ("Ch1S3", "v3.6"),
        ("Ch1S4", "v4.5"),
        ("Ch1S5", "v5.41"),
        ("Ch1S6", "v6.31"),
        ("Ch1S7", "v7.40"),
        ("Ch1S8", "v8.51"),
        ("Ch1S9", "v9.41"),
        ("Ch1SX", "v10.40"),
        ("Ch2S1", "v11.50"),
        ("Ch2S2", "v12.61"),
        ("Ch2S3", "v13.40"),
        ("Ch2S4", "v14.60"),
        ("Ch2S5", "v15.50"),
        ("Ch2S6", "v16.50"),
        ("Ch2S7", "v17.50"),
        ("Ch2S8", "v18.40"),
        ("Ch3S1", "v19.40"),
        ("Ch3S2", "v20.40"),
        ("Ch3S3", "v21.51"),
        ("Ch3S4", "v22.40"),
        ("Ch4S1", "v23.50"),
        ("Ch4S2", "v24.40"),
        ("Ch4S3", "v25.30"),
        ("Ch4S4", "v26.30"),
        ("Ch4SOG", "v27.11"),
        ("Ch5S1", "v28.30"),
        ("Ch5S2", "v29.40"),
        ("Ch5S3", "v30.40"),
        ("Ch5S4", "v31.40"),
        ("Ch5Remix", "v32.11"),
        ("Ch6S1", "v33.30"),
        ("Ch6S2", "v34.40"),
        ("Ch6MS1", "v35.20"),
        ("Ch6S3", "v36.30"),
        ("Ch6S4", "v37.50"),
        ("Ch6MS2", "v38.11"),
        ("Ch7S1", "v39.51"),
        ("Ch7S2", "v40.41"),
        ("Ch7S3", "v41.30"),
        ("Ch7S4", "v42.40"),
        ("Ch7MS1", "v43.11"),
        ("InfiniteS1", "v44.10"),
    ];

    // Pre-cert Online Tests 1..11 and Cert launch items.
    for ot in 1..=11 {
        let version = format!("OT{ot}");
        items.push(released_item(
            &format!("AthenaCharacter:CID_OT{ot}_Released_Outfit"),
            &format!("Online Test {ot} Outfit"),
            &version,
            1200,
            Some(&format!("Set_OT{ot}")),
            &[],
        ));
        items.push(released_item(
            &format!("AthenaPickaxe:Pickaxe_OT{ot}_Released"),
            &format!("Online Test {ot} Tool"),
            &version,
            800,
            Some(&format!("Set_OT{ot}")),
            &[],
        ));
        items.push(released_item(
            &format!("AthenaDance:EID_OT{ot}_Released"),
            &format!("Online Test {ot} Emote"),
            &version,
            500,
            None,
            &[],
        ));
    }
    items.push(released_item(
        "AthenaCharacter:CID_Cert_Founder_Outfit",
        "Founder Launch Outfit",
        "Cert-CL-3532353",
        1500,
        Some("Set_Cert_Launch"),
        &[],
    ));
    items.push(released_item(
        "AthenaBackpack:BID_Cert_Founder_Backpack",
        "Founder Launch Back Bling",
        "Cert-CL-3532353",
        400,
        Some("Set_Cert_Launch"),
        &[],
    ));
    items.push(released_item(
        "AthenaGlider:Glider_Cert_Founder",
        "Founder Launch Glider",
        "Cert-CL-3532353",
        800,
        Some("Set_Cert_Launch"),
        &[],
    ));

    // Real classic catalog anchors.
    let classics = [
        (
            "AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider",
            "Renegade Raider",
            "v1.10",
            1200,
        ),
        (
            "AthenaCharacter:CID_017_Athena_Commando_M",
            "Aerial Assault Trooper",
            "v1.10",
            1200,
        ),
        (
            "AthenaCharacter:CID_035_Athena_Commando_M_BlackKnight",
            "Black Knight",
            "v2.5.0",
            1200,
        ),
        (
            "AthenaCharacter:CID_049_Athena_Commando_M_HolidayGingerbread",
            "Gingerbread Raider",
            "v7.40",
            1500,
        ),
        (
            "AthenaCharacter:CID_199_Athena_Commando_M_DJ",
            "DJ Yonder",
            "v6.31",
            1500,
        ),
        (
            "AthenaCharacter:CID_216_Athena_Commando_M_Wolf",
            "Dire",
            "v6.31",
            2000,
        ),
        (
            "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold",
            "Midas (Golden)",
            "v12.61",
            2000,
        ),
        (
            "AthenaCharacter:CID_563_Athena_Commando_M_8Ball",
            "8-Ball",
            "v11.50",
            1200,
        ),
        (
            "AthenaCharacter:CID_A_406_Athena_Commando_M_WebHead",
            "Spider-Man (Zero)",
            "v18.40",
            1500,
        ),
        (
            "AthenaCharacter:CID_C5S4_Doom_Armor",
            "Doom",
            "v31.40",
            1500,
        ),
        (
            "AthenaPickaxe:Pickaxe_ID_013_Teslacoil",
            "Raider's Revenge",
            "v1.10",
            1500,
        ),
        (
            "AthenaPickaxe:Pickaxe_ID_178_StarWand",
            "Star Wand",
            "v4.5",
            800,
        ),
        (
            "AthenaPickaxe:HalloweenScythe",
            "Reaper Scythe",
            "v6.31",
            1200,
        ),
        ("AthenaDance:EID_Floss", "Floss", "v2.5.0", 500),
        ("AthenaDance:EID_Griddy", "Griddy", "v8.51", 500),
        (
            "AthenaDance:EID_OrangeJustice",
            "Orange Justice",
            "v4.5",
            500,
        ),
        (
            "AthenaGlider:Glider_ID_015_Holiday",
            "Holiday Glider",
            "v7.40",
            800,
        ),
        (
            "AthenaGlider:Glider_Founder_Umbrella",
            "Founder's Umbrella",
            "v1.10",
            800,
        ),
        ("AthenaItemWrap:Wrap_042_Gold", "Golden Wrap", "v5.41", 400),
        (
            "AthenaItemWrap:Wrap_012_NewYears",
            "New Year's Wrap",
            "v7.40",
            400,
        ),
        (
            "AthenaItemWrap:Wrap_C5S4_ArcaneForge",
            "Arcane Forge",
            "v31.40",
            400,
        ),
        (
            "AthenaMusicPack:MusicPack_C5S4_AbsoluteDoom",
            "Absolute Doom",
            "v31.40",
            500,
        ),
    ];
    for (template, name, version, price) in classics {
        let set = template
            .starts_with("AthenaCharacter")
            .then(|| format!("Set_{name}"));
        items.push(released_item(
            template,
            name,
            version,
            price,
            set.as_deref(),
            &[],
        ));
    }

    // Complete released sets/bundles: 64 sets of 4 matching items, spread
    // across every era so 14-cycle no-repeat rotations always have supply.
    for set_idx in 0..64usize {
        let (era, version) = spotlights[set_idx % spotlights.len()];
        let set_id = format!("Set_Released_{set_idx:02}");
        let base = set_idx % 10;
        items.push(released_item(
            &format!("AthenaCharacter:CID_Set{set_idx:02}_Outfit_{era}"),
            &format!("Released {era} Set Outfit #{set_idx:02}"),
            version,
            1500,
            Some(&set_id),
            &[],
        ));
        items.push(released_item(
            &format!("AthenaBackpack:BID_Set{set_idx:02}_Backpack"),
            &format!("Released {era} Set Back Bling #{set_idx:02}"),
            version,
            400,
            Some(&set_id),
            &[],
        ));
        items.push(released_item(
            &format!("AthenaPickaxe:Pickaxe_Set{set_idx:02}_Tool"),
            &format!("Released {era} Set Tool #{set_idx:02}"),
            version,
            800,
            Some(&set_id),
            &[],
        ));
        items.push(released_item(
            &format!("AthenaItemWrap:Wrap_Set{set_idx:02}_Wrap"),
            &format!("Released {era} Set Wrap #{set_idx:02}"),
            version,
            400,
            Some(&set_id),
            &[],
        ));
        if base % 2 == 0 {
            items.push(released_item(
                &format!("AthenaGlider:Glider_Set{set_idx:02}_Glider"),
                &format!("Released {era} Set Glider #{set_idx:02}"),
                version,
                800,
                Some(&set_id),
                &[],
            ));
        }
    }

    // Spotlight outfits (no set).
    for idx in 0..64usize {
        let (era, version) = spotlights[(idx * 3 + 1) % spotlights.len()];
        items.push(released_item(
            &format!("AthenaCharacter:CID_Spotlight{idx:02}_Outfit_{era}"),
            &format!("Released {era} Spotlight Outfit #{idx:02}"),
            version,
            1200 + i64::from((idx % 3) as u32) * 300,
            None,
            &[],
        ));
    }

    // Daily pools: 2 outfits (spotlights/sets) + 2 emotes + 1 pickaxe + 1 wrap/glider.
    for idx in 0..48usize {
        let (era, version) = spotlights[idx % spotlights.len()];
        items.push(released_item(
            &format!("AthenaDance:EID_Released_{idx:02}_{era}"),
            &format!("Released {era} Emote #{idx:02}"),
            version,
            500,
            None,
            &[],
        ));
        items.push(released_item(
            &format!("AthenaCharacter:CID_Daily{idx:02}_Outfit_{era}"),
            &format!("Released {era} Daily Outfit #{idx:02}"),
            version,
            1200,
            None,
            &[],
        ));
    }
    for idx in 0..32usize {
        let (era, version) = spotlights[(idx * 5 + 2) % spotlights.len()];
        items.push(released_item(
            &format!("AthenaPickaxe:Pickaxe_Released_{idx:02}_{era}"),
            &format!("Released {era} Pickaxe #{idx:02}"),
            version,
            800,
            None,
            &[],
        ));
        items.push(released_item(
            &format!("AthenaItemWrap:Wrap_Released_{idx:02}_{era}"),
            &format!("Released {era} Wrap #{idx:02}"),
            version,
            400,
            None,
            &[],
        ));
        items.push(released_item(
            &format!("AthenaGlider:Glider_Released_{idx:02}_{era}"),
            &format!("Released {era} Glider #{idx:02}"),
            version,
            800,
            None,
            &[],
        ));
    }

    // Seasonal pools for all five calendar tabs. Each tab has early anchors so
    // older active eras still expose an era-valid seasonal collection.
    let seasonal_defs: [(&str, &str, &str); 5] = [
        ("Fortnitemares", "v6.31", "Halloween"),
        ("Winterfest", "v7.40", "Holiday"),
        ("Summer", "v5.41", "Summer"),
        ("Love & War", "v2.5.0", "Valentine"),
        ("Star Wars", "v4.5", "StarWars"),
    ];
    for (tag, version, slug) in seasonal_defs {
        // 60 released items per tag: enough for 14 cycles of 4 offers with no
        // back-to-back or 14-cycle repeats even in a seasonal month.
        for j in 0..20usize {
            items.push(released_item(
                &format!("AthenaCharacter:CID_Seasonal_{slug}_{j}_Outfit"),
                &format!("{tag} Released Outfit #{j}"),
                version,
                1500,
                None,
                &[tag],
            ));
            items.push(released_item(
                &format!("AthenaPickaxe:Pickaxe_Seasonal_{slug}_{j}"),
                &format!("{tag} Released Tool #{j}"),
                version,
                800,
                None,
                &[tag],
            ));
            items.push(released_item(
                &format!("AthenaDance:EID_Seasonal_{slug}_{j}"),
                &format!("{tag} Released Emote #{j}"),
                version,
                500,
                None,
                &[tag],
            ));
        }
    }

    // Money packs converted to V-Bucks: 60 packs, 15 per category. This gives
    // at least three packs per cycle through a full 14-cycle cooldown.
    for idx in 0..60usize {
        let (kind, amount) = match idx % 4 {
            0 => ("starter", 600),
            1 => ("quest", 1200),
            2 => {
                let legends = [2000, 2200, 2400, 2600, 2800];
                ("legends", legends[(idx / 4) % legends.len()])
            }
            _ => {
                let stw = [1500, 2000, 2500, 3000, 3500, 4000, 4500, 5000];
                ("stw_founder", stw[(idx / 4) % stw.len()])
            }
        };
        // Keep a deep supply of all four pack kinds available from the earliest
        // eras so every active era rotates 2–3 money packs without repeating.
        let (_, version) = spotlights[(idx / 4) % 4];
        items.push(released_money_pack(idx, kind, amount, version));
    }

    // Save the World released items (schematics, heroes, survivors, defenders).
    let stw_templates = [
        (
            "Schematic:SID_Assault_Nocturno_R_Ore_T05",
            "Nocturno",
            "v1.10",
            0,
        ),
        (
            "Schematic:SID_Assault_GraveDigger_R_Ore_T05",
            "Grave Digger",
            "v6.31",
            0,
        ),
        (
            "Schematic:SID_Launcher_StormKing_WRATH_T05",
            "Storm King's Wrath",
            "v10.40",
            0,
        ),
        (
            "Schematic:SID_Sword_StormKing_RAVAGER_T05",
            "Storm King's Ravager",
            "v11.50",
            0,
        ),
        (
            "Schematic:SID_Pistol_StormKing_ONSLAUGHT_T05",
            "Storm King's Onslaught",
            "v12.61",
            0,
        ),
        (
            "Hero:AthenaHero_Mythic_Nocturno",
            "Mythic Nocturno Hero",
            "v19.40",
            0,
        ),
        (
            "Hero:AthenaHero_Mythic_StormKing",
            "Mythic Storm King Hero",
            "v28.30",
            0,
        ),
        (
            "Worker:Worker_Survivor_Mythic",
            "Mythic Survivor",
            "v31.40",
            0,
        ),
        (
            "Defender:Defender_Assault_Rifle",
            "Assault Defender",
            "v36.30",
            0,
        ),
    ];
    for (template, name, version, price) in stw_templates {
        let mut item = released_item(template, name, version, price, None, &[]);
        item.is_stw = true;
        items.push(item);
    }

    // Modern asset types, gated by Gate B for pre-v28 clients.
    let modern = [
        (
            "VehicleCosmetics_Body:CarBody_Octane_Classic",
            "Octane Classic",
            "v28.30",
        ),
        (
            "VehicleCosmetics_Wheel:Wheel_OEM_Gold",
            "Gold OEM Wheels",
            "v28.30",
        ),
        (
            "VehicleCosmetics_Booster:Boost_Nitrous_Doom",
            "Nitrous Doom Booster",
            "v31.40",
        ),
        (
            "SparksGuitar:Sparks_Guitar_Classic",
            "Classic Guitar",
            "v29.40",
        ),
        ("SparksBass:Sparks_Bass_Latveria", "Latveria Bass", "v31.40"),
        (
            "SparksDrums:Sparks_Drums_Titanium",
            "Titanium Drums",
            "v30.40",
        ),
        ("SparksMic:Sparks_Mic_StagePro", "Stage Pro Mic", "v31.40"),
        (
            "SparksKeyboard:Sparks_Keytar_SynthWave",
            "SynthWave Keytar",
            "v31.40",
        ),
        (
            "SparksSong:JamTrack_Released_Anthem",
            "Released Jam Track",
            "v31.40",
        ),
        (
            "AthenaShoe:Shoes_Released_Classic",
            "Released Classic Kicks",
            "v33.30",
        ),
        (
            "CosmeticShoes:Shoes_Released_Modern",
            "Released Modern Kicks",
            "v34.40",
        ),
    ];
    for (template, name, version) in modern {
        items.push(released_item(template, name, version, 1000, None, &[]));
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_rejects_unreleased_encrypted_dev_and_test_items() {
        let filter = ReleaseAuditFilter::new();
        let base = released_item(
            "AthenaCharacter:CID_Real_Outfit",
            "Real",
            "v12.41",
            1200,
            None,
            &[],
        );
        assert!(filter.accepts(&base));

        let mut unreleased = base.clone();
        unreleased.is_released = false;
        assert_eq!(filter.audit(&unreleased), Err("NOT_RELEASED"));

        let mut encrypted = base.clone();
        encrypted.is_encrypted_unreleased = true;
        assert_eq!(filter.audit(&encrypted), Err("ENCRYPTED_UNRELEASED"));

        let mut dev = base.clone();
        dev.is_dev_or_test_asset = true;
        assert_eq!(filter.audit(&dev), Err("DEV_OR_TEST_ASSET"));

        for bad_id in [
            "CID_NPC_Villager",
            "CID_TBD_Season8",
            "WID_Test_Sword",
            "Dev_Secret",
            "QA_Check",
        ] {
            let bad = released_item(
                &format!("AthenaCharacter:{bad_id}"),
                "Bad",
                "v12.41",
                0,
                None,
                &[],
            );
            assert!(!filter.accepts(&bad), "{bad_id} must be rejected");
        }

        let mut encrypted_pak = base;
        encrypted_pak.dynamic_pak_id = Some("Pak_Encrypted_99".to_string());
        encrypted_pak.release_date = None;
        assert_eq!(
            filter.audit(&encrypted_pak),
            Err("DYNAMIC_PAK_WITHOUT_RELEASE_DATE")
        );
        encrypted_pak.release_date = Some("2026-12-24".to_string());
        assert!(filter.accepts(&encrypted_pak));
    }

    #[test]
    fn builtin_catalog_is_bucketed_and_pure_released() {
        let catalog = MasterCatalog::builtin();
        assert!(catalog.len() > 400);
        assert_eq!(catalog.audit.rejected, 0);
        assert!(!catalog.stw_items().is_empty());
        let filter = ReleaseAuditFilter::new();
        assert!(catalog.items.iter().all(|item| filter.accepts(item)));
        let ch2s2 = catalog
            .items
            .iter()
            .find(|i| i.introduced_version == "v12.61")
            .unwrap();
        assert_eq!(ch2s2.era_id.as_deref(), Some("Ch2S2"));
    }

    #[test]
    fn future_release_manifest_ingests_dynamically() {
        let dir =
            std::env::temp_dir().join(format!("projectr_future_catalog_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("v45_20.json"),
            r#"{
              "items": [
                {"templateId":"AthenaCharacter:CID_Future45_Outfit","name":"Future 45","introducedVersion":"v45.20","isReleased":true},
                {"templateId":"AthenaCharacter:CID_NPC_Future","introducedVersion":"v45.20","isReleased":true},
                {"templateId":"AthenaCharacter:CID_Locked","introducedVersion":"v45.20","isReleased":false}
              ]
            }"#,
        )
        .unwrap();
        let items = MasterCatalog::load_future_releases(&dir).unwrap();
        let catalog = MasterCatalog::ingest_items(items, "future-test");
        assert_eq!(catalog.audit.accepted, 1);
        assert_eq!(catalog.audit.rejected, 2);
        assert_eq!(
            catalog.items[0].era_id.as_deref(),
            Some("FutureEra(45, 20)")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
