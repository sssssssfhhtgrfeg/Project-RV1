//! Shared FortForge API models and AES-key normalization.
//!
//! The FortForge public API is read-only and needs no key:
//! `https://fortforge.co.uk/api/v1/builds`. Partner endpoints (`/builds/:id/all`,
//! `/builds/:id/aes`, `/builds/:id/download`, `/changes`) use `Authorization:
//! Bearer ffk_live_...` from `FORTFORGE_API_KEY`. Keys are always supplied by
//! the user at runtime and are never embedded in the repository.

use crate::TargetDevicePlatform;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const DEFAULT_FORTFORGE_API_BASE: &str = "https://fortforge.co.uk";
pub const FORTFORGE_API_KEY_ENV: &str = "FORTFORGE_API_KEY";
pub const FORTFORGE_API_BASE_ENV: &str = "FORTFORGE_API_BASE";

/// All platforms exposed by the FortForge catalog, mapped to Project R's
/// supported target devices.
pub fn fortforge_platforms() -> &'static [(&'static str, &'static str)] {
    &[
        ("pc", "Windows PC / UEFN"),
        ("xbox", "Xbox One / Series"),
        ("ps4", "PS4"),
        ("ps5", "PS5"),
        ("switch", "Nintendo Switch"),
        ("ios", "iOS"),
        ("android", "Android"),
        ("macos", "macOS"),
    ]
}

pub fn target_device_for_platform(platform: &str) -> Option<TargetDevicePlatform> {
    match platform.trim().to_ascii_lowercase().as_str() {
        "pc" | "windows" | "uefn" => Some(TargetDevicePlatform::WindowsDesktop),
        "xbox" | "xbox_one" | "xbox_series" => Some(TargetDevicePlatform::XboxDevMode),
        "ps4" => Some(TargetDevicePlatform::Ps4Jailbroken),
        "ps5" => Some(TargetDevicePlatform::Ps5Jailbroken),
        "switch" | "nintendo_switch" => Some(TargetDevicePlatform::SwitchJailbroken),
        "ios" | "iphone" | "ipad" => Some(TargetDevicePlatform::IosChapter1S3),
        "android" | "apk" => Some(TargetDevicePlatform::Android),
        "macos" | "mac" | "mac_intel" | "apple_intel" | "intel" => {
            Some(TargetDevicePlatform::MacAppleSilicon)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FortForgeAvailability {
    #[serde(default)]
    pub has_aes: bool,
    #[serde(default)]
    pub has_mappings: bool,
    #[serde(default)]
    pub has_uefn: bool,
    #[serde(default)]
    pub link_offline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FortForgeBuild {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub platform: String,
    #[serde(rename = "type", default)]
    pub build_type: String,
    #[serde(default)]
    pub download_count: u64,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub file_size_bytes: u64,
    #[serde(default)]
    pub uefn_size_bytes: u64,
    #[serde(default)]
    pub availability: FortForgeAvailability,
    #[serde(default)]
    pub download_url: Option<String>,
    // Rich/partner fields when present on `/all` or detail pages.
    #[serde(default)]
    pub engine_version: Option<String>,
    #[serde(default)]
    pub cl_number: Option<String>,
    #[serde(default)]
    pub changelist: Option<String>,
    #[serde(default)]
    pub chapter: Option<String>,
    #[serde(default)]
    pub season: Option<String>,
    #[serde(default)]
    pub mappings_file_url: Option<String>,
}

impl FortForgeBuild {
    /// Clean version string without a leading `v` or title suffix
    /// (`"v21.20 - Android Build"` -> `"21.20"`).
    pub fn clean_version(&self) -> String {
        let source = if self.version.trim().is_empty() {
            &self.title
        } else {
            &self.version
        };
        let mut out = String::new();
        let mut started = false;
        for ch in source.trim().chars() {
            if !started && (ch == 'v' || ch == 'V') {
                continue;
            }
            if ch.is_ascii_digit() || ch == '.' {
                started = true;
                out.push(ch);
            } else if started {
                break;
            }
        }
        out.trim_matches('.').to_string()
    }

    pub fn best_version(&self) -> String {
        let clean = self.clean_version();
        if clean.is_empty() {
            self.title.trim().to_string()
        } else {
            clean
        }
    }

    pub fn target_device(&self) -> Option<TargetDevicePlatform> {
        target_device_for_platform(&self.platform)
    }

    pub fn label(&self) -> String {
        let tags = if self.tags.is_empty() {
            String::new()
        } else {
            format!(" • {}", self.tags.join(", "))
        };
        format!(
            "{} • {}{} • AES:{} Mappings:{}",
            self.best_version(),
            if self.platform.is_empty() {
                "unknown"
            } else {
                &self.platform
            },
            tags,
            if self.availability.has_aes {
                "yes"
            } else {
                "no"
            },
            if self.availability.has_mappings {
                "yes"
            } else {
                "no"
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FortForgePagination {
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub per_page: u32,
    #[serde(default)]
    pub total_items: u32,
    #[serde(default)]
    pub total_pages: u32,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub has_more: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FortForgeListResponse {
    #[serde(default)]
    pub data: Vec<FortForgeBuild>,
    #[serde(default)]
    pub pagination: FortForgePagination,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FortForgeDynamicKey {
    pub key: String,
    #[serde(default)]
    pub pakchunk: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FortForgeAesBundle {
    #[serde(default)]
    pub main_key: Option<String>,
    #[serde(default)]
    pub dynamic_keys: Vec<FortForgeDynamicKey>,
    #[serde(default)]
    pub source: String,
}

fn is_hex_64(raw: &str) -> bool {
    let s = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn normalize_hex_key(raw: &str) -> String {
    let s = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    format!("0x{}", s.to_ascii_lowercase())
}

/// Normalize the many possible FortForge AES response shapes into
/// `mainKey` + `dynamicKeys`, tolerating raw key lists and nested `data`.
pub fn normalize_aes_keys(value: &Value) -> FortForgeAesBundle {
    let mut main_key: Option<String> = None;
    let mut dynamic: Vec<FortForgeDynamicKey> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    fn push_dynamic(
        dynamic: &mut Vec<FortForgeDynamicKey>,
        seen: &mut Vec<String>,
        key: &str,
        pakchunk: Option<&str>,
    ) {
        if !is_hex_64(key) {
            return;
        }
        let normalized = normalize_hex_key(key);
        if seen.iter().any(|k| k == &normalized) {
            return;
        }
        seen.push(normalized.clone());
        dynamic.push(FortForgeDynamicKey {
            key: normalized,
            pakchunk: pakchunk
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        });
    }

    fn visit(
        value: &Value,
        main_key: &mut Option<String>,
        dynamic: &mut Vec<FortForgeDynamicKey>,
        seen: &mut Vec<String>,
    ) {
        match value {
            Value::Object(map) => {
                for key_name in ["aes_key_main", "main_key", "mainKey", "aesKeyMain", "main"] {
                    if let Some(raw) = map.get(key_name).and_then(|v| v.as_str()) {
                        if is_hex_64(raw) && main_key.is_none() {
                            *main_key = Some(normalize_hex_key(raw));
                        }
                    }
                }
                for list_name in [
                    "aes_keys_dynamic",
                    "dynamic_keys",
                    "dynamicKeys",
                    "aesKeyDynamic",
                    "dynamic",
                    "keys",
                    "data",
                    "results",
                ] {
                    if let Some(list) = map.get(list_name).and_then(|v| v.as_array()) {
                        for item in list {
                            match item {
                                Value::String(s) => push_dynamic(dynamic, seen, s, None),
                                Value::Object(obj) => {
                                    let key = ["key", "aes_key", "aesKey", "value", "hex"]
                                        .iter()
                                        .find_map(|k| obj.get(*k).and_then(|v| v.as_str()));
                                    let pak = ["pakchunk", "pak_chunk", "chunk", "file", "name"]
                                        .iter()
                                        .find_map(|k| obj.get(*k).and_then(|v| v.as_str()));
                                    if let Some(key) = key {
                                        push_dynamic(dynamic, seen, key, pak);
                                    } else {
                                        for (k, v) in obj {
                                            if let Some(s) = v.as_str() {
                                                push_dynamic(dynamic, seen, s, Some(k));
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    } else if list_name != "data" && list_name != "results" {
                        if let Some(obj) = map.get(list_name).and_then(|v| v.as_object()) {
                            for (chunk, v) in obj {
                                if let Some(s) = v.as_str() {
                                    push_dynamic(dynamic, seen, s, Some(chunk));
                                } else if let Some(s) = v.get("key").and_then(|v| v.as_str()) {
                                    push_dynamic(
                                        dynamic,
                                        seen,
                                        s,
                                        v.get("pakchunk").and_then(|v| v.as_str()).or(Some(chunk)),
                                    );
                                }
                            }
                        }
                    }
                }
                if let Some(raw) = map.get("key").and_then(|v| v.as_str()) {
                    if is_hex_64(raw) {
                        let pak = ["pakchunk", "pak_chunk", "file", "name"]
                            .iter()
                            .find_map(|k| map.get(*k).and_then(|v| v.as_str()));
                        push_dynamic(dynamic, seen, raw, pak);
                    }
                }
                for child in map.values() {
                    if matches!(child, Value::Object(_) | Value::Array(_)) {
                        visit(child, main_key, dynamic, seen);
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    visit(item, main_key, dynamic, seen);
                }
            }
            Value::String(s) if is_hex_64(s) => push_dynamic(dynamic, seen, s, None),
            _ => {}
        }
    }

    visit(value, &mut main_key, &mut dynamic, &mut seen);
    if main_key.is_none() && !dynamic.is_empty() {
        main_key = Some(dynamic[0].key.clone());
    }
    FortForgeAesBundle {
        main_key,
        dynamic_keys: dynamic,
        source: "fortforge".to_string(),
    }
}

/// Build an `aes_keys.json` document compatible with Project R's auto-update
/// scanner (`mainKey` + dynamic key entries containing 64-hex strings).
pub fn aes_keys_document(
    build_id: &str,
    version: &str,
    changelist: Option<&str>,
    keys: &FortForgeAesBundle,
) -> Value {
    let mut dynamic: Vec<Value> = Vec::new();
    for entry in &keys.dynamic_keys {
        let mut obj = Map::new();
        obj.insert("key".to_string(), json!(entry.key));
        if let Some(pak) = &entry.pakchunk {
            obj.insert("pakchunk".to_string(), json!(pak));
        }
        dynamic.push(Value::Object(obj));
    }
    json!({
        "source": "fortforge",
        "buildId": build_id,
        "version": version,
        "cl": changelist,
        "importedAt": chrono::Utc::now().to_rfc3339(),
        "mainKey": keys.main_key,
        "dynamicKeys": dynamic,
    })
}

pub fn aes_key_count(keys: &FortForgeAesBundle) -> usize {
    keys.dynamic_keys.len() + usize::from(keys.main_key.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_version_strips_prefix_and_suffix() {
        let mut build = FortForgeBuild {
            version: "v21.20 - Android Build".to_string(),
            ..Default::default()
        };
        assert_eq!(build.clean_version(), "21.20");
        build.version = "44.10".to_string();
        assert_eq!(build.clean_version(), "44.10");
        build.version = String::new();
        build.title = "v12.41 - Switch".to_string();
        assert_eq!(build.clean_version(), "12.41");
    }

    #[test]
    fn platform_mapping_covers_all_targets() {
        for (platform, _) in fortforge_platforms() {
            assert!(
                target_device_for_platform(platform).is_some(),
                "missing target device for {platform}"
            );
        }
        assert_eq!(
            target_device_for_platform("ps5"),
            Some(TargetDevicePlatform::Ps5Jailbroken)
        );
        assert_eq!(
            target_device_for_platform("ios"),
            Some(TargetDevicePlatform::IosChapter1S3)
        );
    }

    #[test]
    fn normalizes_aes_and_builds_key_document() {
        let main = format!("0x{}", "ab".repeat(32));
        let dyn_key = format!("0x{}", "cd".repeat(32));
        let doc = json!({
            "data": {
                "aes_key_main": main,
                "aes_keys_dynamic": [
                    { "key": dyn_key, "pakchunk": "pakchunk1009-WindowsClient.utoc" }
                ]
            }
        });
        let bundle = normalize_aes_keys(&doc);
        assert_eq!(bundle.main_key.as_deref(), Some(main.as_str()));
        assert_eq!(bundle.dynamic_keys.len(), 1);
        assert_eq!(aes_key_count(&bundle), 2);
        let keys_doc = aes_keys_document("build-id", "44.10", Some("61568780"), &bundle);
        assert_eq!(keys_doc["source"], "fortforge");
        assert!(keys_doc["dynamicKeys"].as_array().unwrap().len() == 1);
    }
}
