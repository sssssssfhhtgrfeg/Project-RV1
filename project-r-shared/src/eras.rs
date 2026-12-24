//! Era-aware cosmetic and protocol gating (OT1 through v44.10+).
//!
//! Rules are data-driven from `config/eras.toml` with a built-in fallback so a
//! new season only needs a config edit. Older clients never receive template
//! IDs they cannot load, while every equipped item stays saved in the vault.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{OnceLock, RwLock};

pub const DEFAULT_ERAS_PATH: &str = "config/eras.toml";

fn default_schema() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BuildVersion {
    pub major: u32,
    pub minor: u32,
}

impl BuildVersion {
    pub fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }

    /// Parse `12.41`, `v12.41`, `++Fortnite+Release-12.41`, or a User-Agent.
    /// OT labels (`OT1`, `OT6`) map to 0.1 .. 0.11.
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        // Pre-cert and Cert builds (for example `Cert-CL-3532353` or
        // `++Fortnite+Release-Cert-CL-3532353`) are the earliest legacy era.
        if lower.starts_with("cert") || lower.contains("release-cert") {
            return Some(Self::new(0, 1));
        }
        let flagged = if let Some(rest) = lower.strip_prefix("ot") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            let n: u32 = digits.parse().ok()?;
            return Some(Self::new(0, n.clamp(1, 99)));
        } else if let Some(pos) = lower.find("release-") {
            lower[pos + "release-".len()..].to_string()
        } else {
            lower.clone()
        };
        let candidate = flagged.trim_start_matches('v');
        let mut parts = candidate.split(|c: char| !c.is_ascii_digit() && c != '.');
        let head = parts
            .find(|s| !s.is_empty() && s.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
        let mut nums = head.split('.');
        let major: u32 = nums.next()?.parse().ok()?;
        let minor_raw = nums.next().unwrap_or("0");
        let minor_digits: String = minor_raw
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let minor: u32 = minor_digits.parse().unwrap_or(0);
        Some(Self { major, minor })
    }

    pub fn as_string(&self) -> String {
        if self.major == 0 {
            format!("OT{}", self.minor)
        } else {
            format!("{}.{:02}", self.major, self.minor)
        }
    }
}

impl std::fmt::Display for BuildVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_string())
    }
}

fn version_key(v: &BuildVersion) -> u32 {
    v.major.saturating_mul(1000).saturating_add(v.minor)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EraRule {
    pub name: String,
    pub min: String,
    #[serde(default)]
    pub max: Option<String>,
    pub categories: Vec<String>,
    #[serde(default)]
    pub supports_set_cosmetic_locker_slot: bool,
    #[serde(default)]
    pub supports_iostore: bool,
    #[serde(default)]
    pub requires_ssl_pin_bypass: bool,
    #[serde(default)]
    pub uses_fname_pool: bool,
    #[serde(default)]
    pub uses_fproperty: bool,
    #[serde(default)]
    pub uses_lwc_vectors: bool,
    #[serde(default)]
    pub default_playlist: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EraConfig {
    #[serde(default = "default_schema")]
    pub schema: u32,
    pub eras: Vec<EraRule>,
}

/// Capability view for one parsed client version.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EraCapabilities {
    pub version: String,
    pub era: String,
    pub categories: Vec<String>,
    pub supports_set_cosmetic_locker_slot: bool,
    pub supports_iostore: bool,
    pub requires_ssl_pin_bypass: bool,
    pub uses_fname_pool: bool,
    pub uses_fproperty: bool,
    pub uses_lwc_vectors: bool,
    pub protocol: String,
    pub default_playlist: String,
}

const BASE_CATEGORIES: &[&str] = &[
    "AthenaCharacter",
    "AthenaBackpack",
    "AthenaPickaxe",
    "AthenaGlider",
    "AthenaSkyDiveContrail",
    "AthenaDance",
    "AthenaItemWrap",
    "AthenaMusicPack",
    "AthenaLoadingScreen",
    "AthenaBannerToken",
];

fn base_categories() -> Vec<String> {
    BASE_CATEGORIES.iter().map(|s| (*s).to_string()).collect()
}

fn mid_categories() -> Vec<String> {
    let mut v = base_categories();
    for c in ["AthenaEmoji", "AthenaSpray", "AthenaToy"] {
        v.push(c.to_string());
    }
    v
}

fn modern_categories() -> Vec<String> {
    let mut v = mid_categories();
    for c in [
        "Sparks*",
        "VehicleCosmetics*",
        "CosmeticCompanion",
        "AthenaSidekick",
        "LEGOKit",
    ] {
        v.push(c.to_string());
    }
    v
}

fn modern_kicks_categories() -> Vec<String> {
    let mut v = modern_categories();
    v.push("AthenaShoe".to_string());
    v.push("CosmeticShoes".to_string());
    v
}

#[allow(clippy::too_many_arguments)] // Mirrors one full EraRule row for readable built-in tables.
fn rule(
    name: &str,
    min: &str,
    max: Option<&str>,
    categories: Vec<String>,
    locker_slot: bool,
    iostore: bool,
    ssl_pin: bool,
    fname_pool: bool,
    fproperty: bool,
    lwc: bool,
) -> EraRule {
    EraRule {
        name: name.to_string(),
        min: min.to_string(),
        max: max.map(str::to_string),
        categories,
        supports_set_cosmetic_locker_slot: locker_slot,
        supports_iostore: iostore,
        requires_ssl_pin_bypass: ssl_pin,
        uses_fname_pool: fname_pool,
        uses_fproperty: fproperty,
        uses_lwc_vectors: lwc,
        default_playlist: None,
    }
}

/// Built-in matrix used when `config/eras.toml` is absent or invalid.
pub fn builtin_eras_config() -> EraConfig {
    EraConfig {
        schema: 1,
        eras: vec![
            rule(
                "legacy",
                "0.0",
                Some("14.0"),
                base_categories(),
                false,
                false,
                false,
                false,
                false,
                false,
            ),
            rule(
                "mid",
                "14.0",
                Some("28.0"),
                mid_categories(),
                true,
                true,
                true,
                true,
                false,
                false,
            ),
            rule(
                "modern",
                "28.0",
                Some("32.10"),
                modern_categories(),
                true,
                true,
                true,
                true,
                true,
                true,
            ),
            rule(
                "modern_kicks",
                "32.10",
                None,
                modern_kicks_categories(),
                true,
                true,
                true,
                true,
                true,
                true,
            ),
        ],
    }
}

/// Write the built-in era matrix to `path` when it does not exist.
pub fn ensure_default_eras_file(path: &Path) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
    }
    let parsed = builtin_eras_config();
    let mut text = toml::to_string_pretty(&parsed)
        .map_err(|e| format!("Failed to serialize default eras.toml: {e}"))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    // Validate the generated file before writing it to disk.
    parse_eras_toml(&text)?;
    std::fs::write(path, text).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(true)
}

pub fn parse_eras_toml(text: &str) -> Result<EraConfig, String> {
    let cfg: EraConfig = toml::from_str(text).map_err(|e| format!("Invalid eras config: {e}"))?;
    if cfg.eras.is_empty() {
        return Err("eras config has no [[eras]] entries".to_string());
    }
    for r in &cfg.eras {
        if BuildVersion::parse(&r.min).is_none() {
            return Err(format!(
                "Era '{}' has an invalid min version '{}'",
                r.name, r.min
            ));
        }
        if let Some(max) = &r.max {
            if BuildVersion::parse(max).is_none() {
                return Err(format!(
                    "Era '{}' has an invalid max version '{}'",
                    r.name, max
                ));
            }
        }
    }
    Ok(cfg)
}

static CONFIG: OnceLock<RwLock<EraConfig>> = OnceLock::new();

fn config_cell() -> &'static RwLock<EraConfig> {
    CONFIG.get_or_init(|| {
        let path =
            std::env::var("PROJECTR_ERAS_CONFIG").unwrap_or_else(|_| DEFAULT_ERAS_PATH.to_string());
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| parse_eras_toml(&text).ok())
            .unwrap_or_else(builtin_eras_config);
        RwLock::new(loaded)
    })
}

/// Reload `config/eras.toml` (or `PROJECTR_ERAS_CONFIG`). Returns the loaded rule count.
pub fn reload_eras_config(path: Option<&Path>) -> Result<usize, String> {
    let chosen = path
        .map(|p| p.to_path_buf())
        .or_else(|| std::env::var("PROJECTR_ERAS_CONFIG").ok().map(Into::into))
        .unwrap_or_else(|| Path::new(DEFAULT_ERAS_PATH).to_path_buf());
    let text = std::fs::read_to_string(&chosen)
        .map_err(|e| format!("Cannot read {}: {e}", chosen.display()))?;
    let parsed = parse_eras_toml(&text)?;
    let count = parsed.eras.len();
    let cell = config_cell();
    let mut guard = cell
        .write()
        .map_err(|_| "eras config lock poisoned".to_string())?;
    *guard = parsed;
    Ok(count)
}

pub fn current_eras_config() -> EraConfig {
    config_cell()
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| builtin_eras_config())
}

fn rule_matches(rule: &EraRule, version: &BuildVersion) -> bool {
    let key = version_key(version);
    let min_ok = BuildVersion::parse(&rule.min)
        .map(|m| key >= version_key(&m))
        .unwrap_or(false);
    let max_ok = rule
        .max
        .as_deref()
        .and_then(BuildVersion::parse)
        .map(|m| key < version_key(&m))
        .unwrap_or(true);
    min_ok && max_ok
}

fn protocol_for(rule: &EraRule) -> &'static str {
    if rule.supports_iostore && rule.uses_fproperty {
        "eos_modern"
    } else if rule.supports_set_cosmetic_locker_slot {
        "party_v2"
    } else {
        "party_v1"
    }
}

impl EraCapabilities {
    pub fn for_version(raw_version: &str) -> Self {
        let cfg = current_eras_config();
        let version = BuildVersion::parse(raw_version).unwrap_or_else(|| BuildVersion::new(44, 10));
        Self::for_version_with(&cfg, &version)
    }

    pub fn for_version_with(cfg: &EraConfig, version: &BuildVersion) -> Self {
        let chosen = cfg
            .eras
            .iter()
            .filter(|r| rule_matches(r, version))
            .max_by_key(|r| {
                BuildVersion::parse(&r.min)
                    .map(|m| version_key(&m))
                    .unwrap_or(0)
            })
            .or_else(|| cfg.eras.last())
            .cloned()
            .unwrap_or_else(|| builtin_eras_config().eras.remove(0));
        let default_playlist = chosen
            .default_playlist
            .clone()
            .unwrap_or_else(|| "Playlist_DefaultSolo".to_string());
        Self {
            version: version.as_string(),
            era: chosen.name.clone(),
            categories: chosen.categories.clone(),
            supports_set_cosmetic_locker_slot: chosen.supports_set_cosmetic_locker_slot,
            supports_iostore: chosen.supports_iostore,
            requires_ssl_pin_bypass: chosen.requires_ssl_pin_bypass,
            uses_fname_pool: chosen.uses_fname_pool,
            uses_fproperty: chosen.uses_fproperty,
            uses_lwc_vectors: chosen.uses_lwc_vectors,
            protocol: protocol_for(&chosen).to_string(),
            default_playlist,
        }
    }

    pub fn from_user_agent(ua: &str) -> Option<Self> {
        BuildVersion::parse(ua).map(|v| Self::for_version(&v.as_string()))
    }

    fn category_allowed(&self, category: &str) -> bool {
        let lower = category.to_ascii_lowercase();
        self.categories.iter().any(|allowed| {
            let a = allowed.to_ascii_lowercase();
            if let Some(prefix) = a.strip_suffix('*') {
                lower.starts_with(prefix)
            } else {
                lower == a
            }
        })
    }

    /// True when `template_id` is not a known cosmetic category or its category
    /// is allowed for this client build. Container templates such as
    /// `CosmeticLocker:*` stay visible on every era.
    pub fn supports_template_id(&self, template_id: &str) -> bool {
        let prefix = template_id.split(':').next().unwrap_or("").trim();
        if prefix.is_empty() {
            return true;
        }
        if !is_known_cosmetic_category(prefix) {
            return true;
        }
        self.category_allowed(prefix)
    }

    /// Slot names from `SetCosmeticLockerSlot` / portal / Discord.
    pub fn supports_slot(&self, slot: &str) -> bool {
        let category = slot_to_category(slot);
        match category {
            Some(cat) => self.supports_template_id(&format!("{cat}:Probe")),
            None => false,
        }
    }
}

/// Every cosmetic category any era knows about (including wildcard families).
pub fn is_known_cosmetic_category(prefix: &str) -> bool {
    let lower = prefix.to_ascii_lowercase();
    const KNOWN: &[&str] = &[
        "athenacharacter",
        "athenabackpack",
        "athenapickaxe",
        "athenaglider",
        "athenaskydivecontrail",
        "athenadance",
        "athenaitemwrap",
        "athenamusicpack",
        "athenaloadingscreen",
        "athenabanner",
        "athenabannertoken",
        "athenaemoji",
        "athenaspray",
        "athenatoy",
        "athenashoe",
        "cosmeticshoes",
        "cosmeticcompanion",
        "athenasidekick",
        "legokit",
    ];
    if KNOWN.contains(&lower.as_str()) {
        return true;
    }
    lower.starts_with("sparks") || lower.starts_with("vehiclecosmetics")
}

/// Map locker slot names to the template family they hold.
pub fn slot_to_category(slot: &str) -> Option<&'static str> {
    match slot.trim().to_ascii_lowercase().as_str() {
        "character" | "outfit" => Some("AthenaCharacter"),
        "backpack" | "backbling" | "back_bling" => Some("AthenaBackpack"),
        "pickaxe" | "harvestingtool" | "harvesting_tool" => Some("AthenaPickaxe"),
        "glider" => Some("AthenaGlider"),
        "skydivecontrail" | "contrail" => Some("AthenaSkyDiveContrail"),
        "dance" | "emote" => Some("AthenaDance"),
        "itemwrap" | "wrap" => Some("AthenaItemWrap"),
        "musicpack" | "music" => Some("AthenaMusicPack"),
        "loadingscreen" | "loading_screen" => Some("AthenaLoadingScreen"),
        "banner" => Some("AthenaBannerToken"),
        "kicks" | "shoes" | "athenashoe" => Some("AthenaShoe"),
        "jamtrack" | "jam_track" | "sparkssong" => Some("SparksSong"),
        "instrument" | "sparksguitar" | "sparksbass" | "sparksdrums" | "sparkskeyboard"
        | "sparksmicrophone" | "sparksinstrument" => Some("SparksInstrument"),
        "aura" | "sparksaura" => Some("SparksAura"),
        "vehicle" | "car" | "vehiclecosmetics" => Some("VehicleCosmetics_Body"),
        "sidekick" | "companion" => Some("CosmeticCompanion"),
        "legokit" => Some("LEGOKit"),
        _ => None,
    }
}

/// Remove unsupported cosmetic items and locker slot entries from a profile
/// clone before it is returned to a client. The stored vault is not changed,
/// so a Kick equipped on v44.10 stays saved for later v44.10 sessions.
pub fn filter_profile_for_version(profile: &mut crate::McpProfile, caps: &EraCapabilities) {
    profile.items.retain(|key, item| {
        caps.supports_template_id(key) && caps.supports_template_id(&item.template_id)
    });
    for item in profile.items.values_mut() {
        if let Some(slots) = item
            .attributes
            .get_mut("locker_slots_data")
            .and_then(|d| d.get_mut("slots"))
            .and_then(|s| s.as_object_mut())
        {
            for (slot_name, slot) in slots.iter_mut() {
                if !caps.supports_slot(slot_name) {
                    if let Some(obj) = slot.as_object_mut() {
                        if let Some(arr) = obj.get_mut("items").and_then(|i| i.as_array_mut()) {
                            for value in arr.iter_mut() {
                                if let Some(s) = value.as_str() {
                                    if !s.is_empty() && !caps.supports_template_id(s) {
                                        *value = serde_json::json!("");
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }
                if let Some(arr) = slot.get_mut("items").and_then(|i| i.as_array_mut()) {
                    for value in arr.iter_mut() {
                        if let Some(s) = value.as_str() {
                            if !s.is_empty() && !caps.supports_template_id(s) {
                                *value = serde_json::json!("");
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(attrs) = profile
        .stats
        .get_mut("attributes")
        .and_then(|v| v.as_object_mut())
    {
        for value in attrs.values_mut() {
            if let Some(s) = value.as_str() {
                if s.contains(':') && !caps.supports_template_id(s) {
                    *value = serde_json::json!("");
                }
            } else if let Some(arr) = value.as_array_mut() {
                for entry in arr.iter_mut() {
                    if let Some(s) = entry.as_str() {
                        if s.contains(':') && !caps.supports_template_id(s) {
                            *entry = serde_json::json!("");
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_versions_and_ot_labels() {
        assert_eq!(
            BuildVersion::parse("++Fortnite+Release-12.41-CL-123"),
            Some(BuildVersion::new(12, 41))
        );
        assert_eq!(
            BuildVersion::parse("++Fortnite+Release-44.10"),
            Some(BuildVersion::new(44, 10))
        );
        assert_eq!(
            BuildVersion::parse("v31.40"),
            Some(BuildVersion::new(31, 40))
        );
        assert_eq!(BuildVersion::parse("OT6"), Some(BuildVersion::new(0, 6)));
        assert_eq!(
            BuildVersion::parse("Cert-CL-3532353"),
            Some(BuildVersion::new(0, 1))
        );
        assert_eq!(
            BuildVersion::parse("++Fortnite+Release-Cert-CL-3532353"),
            Some(BuildVersion::new(0, 1))
        );
        assert_eq!(
            EraCapabilities::for_version("Cert-CL-3532353").era,
            "legacy"
        );
        assert_eq!(BuildVersion::parse("not a version"), None);
    }

    #[test]
    fn v12_41_matrix_allows_only_legacy_categories() {
        let caps =
            EraCapabilities::for_version_with(&builtin_eras_config(), &BuildVersion::new(12, 41));
        assert_eq!(caps.era, "legacy");
        assert_eq!(caps.protocol, "party_v1");
        assert!(!caps.supports_iostore);
        for id in [
            "AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider",
            "AthenaBackpack:BID_004_BlackKnight",
            "AthenaPickaxe:Pickaxe_ID_178_StarWand",
            "AthenaGlider:Glider_ID_001_Shark",
            "AthenaDance:EID_Griddy",
            "AthenaItemWrap:Wrap_042_Gold",
        ] {
            assert!(
                caps.supports_template_id(id),
                "{id} must be allowed on 12.41"
            );
        }
        for id in [
            "AthenaShoe:Shoes_AirJordan1_Chicago",
            "CosmeticShoes:Shoes_AirJordan1_Chicago",
            "SparksSong:JamTrack_ProjectR_Anthem",
            "SparksGuitar:Guitar_Default",
            "SparksAura:Aura_Default",
            "VehicleCosmetics_Body:CarBody_Octane_Classic",
            "CosmeticCompanion:Sidekick_Default",
        ] {
            assert!(
                !caps.supports_template_id(id),
                "{id} must be blocked on 12.41"
            );
        }
        assert!(caps.supports_template_id("CosmeticLocker:cosmeticlocker_athena"));
        assert!(!caps.supports_slot("Kicks"));
        assert!(!caps.supports_slot("JamTrack"));
        assert!(caps.supports_slot("Character"));
    }

    #[test]
    fn v44_10_matrix_allows_modern_categories_including_kicks() {
        let caps =
            EraCapabilities::for_version_with(&builtin_eras_config(), &BuildVersion::new(44, 10));
        assert_eq!(caps.era, "modern_kicks");
        assert_eq!(caps.protocol, "eos_modern");
        assert!(caps.supports_iostore && caps.uses_lwc_vectors && caps.uses_fproperty);
        for id in [
            "AthenaShoe:Shoes_AirJordan1_Chicago",
            "CosmeticShoes:Shoes_AirJordan1_Chicago",
            "SparksSong:JamTrack_ProjectR_Anthem",
            "SparksAura:Aura_Default",
            "VehicleCosmetics_Body:CarBody_Octane_Classic",
            "CosmeticCompanion:Sidekick_Default",
        ] {
            assert!(
                caps.supports_template_id(id),
                "{id} must be allowed on 44.10"
            );
        }
        assert!(caps.supports_slot("Kicks"));
        assert!(caps.supports_slot("JamTrack"));
    }

    #[test]
    fn transition_boundaries_match_rules() {
        let cfg = builtin_eras_config();
        assert_eq!(
            EraCapabilities::for_version_with(&cfg, &BuildVersion::new(13, 40)).era,
            "legacy"
        );
        let mid = EraCapabilities::for_version_with(&cfg, &BuildVersion::new(14, 0));
        assert_eq!(mid.era, "mid");
        assert!(mid.supports_iostore && mid.supports_set_cosmetic_locker_slot);
        assert!(!mid.supports_template_id("SparksSong:Track"));
        let modern = EraCapabilities::for_version_with(&cfg, &BuildVersion::new(28, 0));
        assert_eq!(modern.era, "modern");
        assert!(modern.supports_template_id("SparksSong:Track"));
        assert!(modern.supports_template_id("VehicleCosmetics_Body:Car"));
        assert!(!modern.supports_template_id("AthenaShoe:Shoe"));
        let kicks = EraCapabilities::for_version_with(&cfg, &BuildVersion::new(32, 10));
        assert!(kicks.supports_template_id("AthenaShoe:Shoe"));
        let future = EraCapabilities::for_version_with(&cfg, &BuildVersion::new(46, 0));
        assert_eq!(future.era, "modern_kicks");
    }

    #[test]
    fn eras_toml_parser_accepts_repo_config_and_rejects_bad_ranges() {
        let text = r#"
schema = 1
[[eras]]
name = "future"
min = "45.0"
categories = ["AthenaCharacter", "Sparks*"]
supports_iostore = true
uses_fproperty = true
uses_lwc_vectors = true
"#;
        let cfg = parse_eras_toml(text).expect("valid eras toml");
        assert_eq!(cfg.eras.len(), 1);
        let caps = EraCapabilities::for_version_with(&cfg, &BuildVersion::new(46, 0));
        assert!(caps.supports_template_id("SparksSong:Track"));
        assert!(!caps.supports_template_id("AthenaShoe:Shoe"));
        assert!(parse_eras_toml("[[eras]]\nname='x'\nmin='bad'\ncategories=[]").is_err());
    }

    #[test]
    fn profile_filter_hides_modern_items_on_legacy_and_keeps_vault() {
        let now = chrono::Utc::now();
        let mut profile = crate::McpProfile {
            created: now,
            updated: now,
            rvn: 1,
            wipe_number: 0,
            account_id: "acct_era".to_string(),
            profile_id: "athena".to_string(),
            version: "1.0".to_string(),
            items: Default::default(),
            stats: serde_json::json!({"attributes": {"favorite_character": "AthenaCharacter:CID_Test"}}),
            command_revision: 1,
        };
        let item = |tid: &str| crate::McpItem {
            template_id: tid.to_string(),
            quantity: 1,
            attributes: serde_json::json!({}),
        };
        profile.items.insert(
            "AthenaCharacter:CID_Test".into(),
            item("AthenaCharacter:CID_Test"),
        );
        profile
            .items
            .insert("AthenaShoe:Shoe_Test".into(), item("AthenaShoe:Shoe_Test"));
        profile.items.insert(
            "CosmeticLocker:cosmeticlocker_athena".into(),
            item("CosmeticLocker:cosmeticlocker_athena"),
        );
        profile
            .items
            .get_mut("CosmeticLocker:cosmeticlocker_athena")
            .unwrap()
            .attributes = serde_json::json!({
            "locker_slots_data": { "slots": {
                "Character": { "items": ["AthenaCharacter:CID_Test"] },
                "Kicks": { "items": ["AthenaShoe:Shoe_Test"] }
            }}
        });
        let legacy =
            EraCapabilities::for_version_with(&builtin_eras_config(), &BuildVersion::new(12, 41));
        let mut legacy_profile = profile.clone();
        filter_profile_for_version(&mut legacy_profile, &legacy);
        assert!(legacy_profile
            .items
            .contains_key("AthenaCharacter:CID_Test"));
        assert!(!legacy_profile.items.contains_key("AthenaShoe:Shoe_Test"));
        assert!(legacy_profile
            .items
            .contains_key("CosmeticLocker:cosmeticlocker_athena"));
        let slots = &legacy_profile.items["CosmeticLocker:cosmeticlocker_athena"].attributes
            ["locker_slots_data"]["slots"];
        assert_eq!(slots["Kicks"]["items"][0], "");
        assert_eq!(slots["Character"]["items"][0], "AthenaCharacter:CID_Test");
        assert_eq!(
            legacy_profile.stats["attributes"]["favorite_character"],
            "AthenaCharacter:CID_Test"
        );

        let modern =
            EraCapabilities::for_version_with(&builtin_eras_config(), &BuildVersion::new(44, 10));
        let mut modern_profile = profile;
        filter_profile_for_version(&mut modern_profile, &modern);
        assert!(modern_profile.items.contains_key("AthenaShoe:Shoe_Test"));
        let slots = &modern_profile.items["CosmeticLocker:cosmeticlocker_athena"].attributes
            ["locker_slots_data"]["slots"];
        assert_eq!(slots["Kicks"]["items"][0], "AthenaShoe:Shoe_Test");
        assert_eq!(
            modern_profile.stats["attributes"]["favorite_character"],
            "AthenaCharacter:CID_Test"
        );
    }
}
