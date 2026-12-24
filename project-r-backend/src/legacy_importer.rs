use project_r_shared::{AccountVault, McpItem};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyImportReport {
    pub imported_items: usize,
    pub skipped_duplicates: usize,
    pub imported_shop_entries: usize,
    pub total_athena_items: usize,
}

fn normalize_template_id(raw: &str) -> String {
    raw.trim().to_string()
}

fn extract_items_from_athena_json(root: &Value) -> Vec<(String, Value, i64)> {
    let mut out = Vec::new();
    let items_obj = root
        .get("items")
        .and_then(|v| v.as_object())
        .or_else(|| {
            root.get("profileChanges")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("profile"))
                .and_then(|p| p.get("items"))
                .and_then(|i| i.as_object())
        });

    if let Some(items) = items_obj {
        for (_key, item) in items {
            let Some(tid) = item.get("templateId").and_then(|v| v.as_str()) else {
                continue;
            };
            let normalized = normalize_template_id(tid);
            if normalized.is_empty() {
                continue;
            }
            let attrs = item.get("attributes").cloned().unwrap_or_else(|| json!({}));
            let qty = item.get("quantity").and_then(|v| v.as_i64()).unwrap_or(1).max(1);
            out.push((normalized, attrs, qty));
        }
    }
    out
}

fn extract_template_ids_from_shop_json(root: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let arrays: Vec<&Vec<Value>> = [
        root.get("featured").and_then(|v| v.as_array()),
        root.get("daily").and_then(|v| v.as_array()),
        root.get("curated_bundles").and_then(|v| v.as_array()),
        root.get("storefronts").and_then(|v| v.as_array()),
    ]
    .into_iter()
    .flatten()
    .collect();

    for arr in arrays {
        for entry in arr {
            if let Some(tids) = entry.get("template_ids").and_then(|v| v.as_array()) {
                for tid in tids {
                    if let Some(s) = tid.as_str() {
                        out.push(normalize_template_id(s));
                    }
                }
            }
            if let Some(grants) = entry.get("itemGrants").and_then(|v| v.as_array()) {
                for g in grants {
                    if let Some(s) = g.get("templateId").and_then(|v| v.as_str()) {
                        out.push(normalize_template_id(s));
                    }
                }
            }
            if let Some(entries) = entry.get("catalogEntries").and_then(|v| v.as_array()) {
                for ce in entries {
                    if let Some(grants) = ce.get("itemGrants").and_then(|v| v.as_array()) {
                        for g in grants {
                            if let Some(s) = g.get("templateId").and_then(|v| v.as_str()) {
                                out.push(normalize_template_id(s));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn import_legacy_values(
    vault: &mut AccountVault,
    athena_json: Option<&Value>,
    shop_json: Option<&Value>,
) -> Result<LegacyImportReport, String> {
    let athena = vault
        .profiles
        .get_mut("athena")
        .ok_or_else(|| "athena profile missing from account vault".to_string())?;

    let mut seen: HashSet<String> = athena
        .items
        .keys()
        .map(|k| k.to_ascii_lowercase())
        .collect();

    let mut imported_items = 0usize;
    let mut skipped_duplicates = 0usize;
    let mut imported_shop_entries = 0usize;

    if let Some(root) = athena_json {
        for (tid, attrs, qty) in extract_items_from_athena_json(root) {
            let lower = tid.to_ascii_lowercase();
            if seen.contains(&lower) {
                skipped_duplicates += 1;
                continue;
            }
            seen.insert(lower);
            athena.items.insert(
                tid.clone(),
                McpItem {
                    template_id: tid,
                    attributes: attrs,
                    quantity: qty,
                },
            );
            imported_items += 1;
        }
    }

    if let Some(root) = shop_json {
        for tid in extract_template_ids_from_shop_json(root) {
            if tid.is_empty() {
                continue;
            }
            let lower = tid.to_ascii_lowercase();
            if seen.contains(&lower) {
                skipped_duplicates += 1;
                continue;
            }
            seen.insert(lower);
            athena.items.insert(
                tid.clone(),
                McpItem {
                    template_id: tid,
                    attributes: json!({
                        "item_seen": false,
                        "imported_from": "legacy_shop_json"
                    }),
                    quantity: 1,
                },
            );
            imported_shop_entries += 1;
        }
    }

    if imported_items > 0 || imported_shop_entries > 0 {
        athena.rvn += 1;
        athena.command_revision += 1;
        athena.updated = chrono::Utc::now();
    }

    Ok(LegacyImportReport {
        imported_items,
        skipped_duplicates,
        imported_shop_entries,
        total_athena_items: athena.items.len(),
    })
}

pub fn import_legacy_files(
    vault: &mut AccountVault,
    athena_path: Option<&Path>,
    shop_path: Option<&Path>,
) -> Result<LegacyImportReport, String> {
    let athena_val = match athena_path {
        Some(p) if p.exists() => {
            let raw = fs::read_to_string(p)
                .map_err(|e| format!("Failed reading {}: {e}", p.display()))?;
            let val: Value = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid JSON in {}: {e}", p.display()))?;
            Some(val)
        }
        _ => None,
    };

    let shop_val = match shop_path {
        Some(p) if p.exists() => {
            let raw = fs::read_to_string(p)
                .map_err(|e| format!("Failed reading {}: {e}", p.display()))?;
            let val: Value = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid JSON in {}: {e}", p.display()))?;
            Some(val)
        }
        _ => None,
    };

    import_legacy_values(vault, athena_val.as_ref(), shop_val.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::build_default_vault;
    use project_r_shared::ProgressionMode;

    #[test]
    fn imports_athena_and_shop_without_duplicate_ids() {
        let mut vault = build_default_vault(
            "legacy_test_account",
            "ImporterTest",
            ProgressionMode::Progression,
            1000,
            3,
        );

        let athena_mock = json!({
            "items": {
                "a1": { "templateId": "AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider", "attributes": {}, "quantity": 1 },
                "a2": { "templateId": "athenacharacter:cid_028_athena_commando_f_renegaderaider", "attributes": {}, "quantity": 1 }
            }
        });
        let shop_mock = json!({
            "featured": [
                { "template_ids": ["AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider", "AthenaPickaxe:Pickaxe_ID_013_Teslacoil"] }
            ]
        });

        let report = import_legacy_values(&mut vault, Some(&athena_mock), Some(&shop_mock))
            .expect("legacy import should succeed");

        assert_eq!(report.imported_items, 1);
        assert_eq!(report.imported_shop_entries, 1);
        assert_eq!(report.skipped_duplicates, 2);
    }
}
