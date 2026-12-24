//! Cosmetic compatibility lock table shared by the Rust MCP backend and the
//! C++ game server (`GET /api/cosmetics/locks`). Offline sandbox disables
//! enforcement; Online Multiplayer enables it by default.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CosmeticLockTable {
    pub exclusive_locks: HashMap<String, HashSet<String>>,
}

#[derive(Debug, Deserialize)]
struct RawCatalogEntry {
    id: String,
    #[serde(default)]
    required_outfits: Vec<String>,
    #[serde(default)]
    built_in_to: Vec<String>,
    #[serde(default)]
    exclusive_to: Vec<String>,
}

impl CosmeticLockTable {
    pub fn load_from_catalog(catalog_path: &Path) -> Self {
        let mut table = Self::default();
        table.add_rule(
            "EID_TacticalCyclone",
            &["CID_842_Athena_Commando_M_HightowerSquash"],
        );
        table.add_rule(
            "Pickaxe_ID_461_HightowerSquash",
            &[
                "CID_842_Athena_Commando_M_HightowerSquash",
                "CID_843_Athena_Commando_M_HightowerTapas",
            ],
        );
        table.add_rule(
            "Glider_ID_231_HightowerSquash",
            &[
                "CID_842_Athena_Commando_M_HightowerSquash",
                "CID_843_Athena_Commando_M_HightowerTapas",
            ],
        );
        table.add_rule(
            "BID_604_HightowerSquashCape",
            &["CID_842_Athena_Commando_M_HightowerSquash"],
        );
        // Common character-locked exclusives.
        table.add_rule(
            "EID_WolverineClaws",
            &["CID_408_Athena_Commando_M_Wolverine"],
        );
        table.add_rule(
            "Pickaxe_ID_WolverineClaws",
            &["CID_408_Athena_Commando_M_Wolverine"],
        );
        table.add_rule("Glider_ID_ThorMjolnir", &["CID_407_Athena_Commando_M_Thor"]);
        table.add_rule("Pickaxe_ID_Mjolnir", &["CID_407_Athena_Commando_M_Thor"]);
        table.add_rule("BID_SupermanCape", &["CID_Superman"]);
        table.add_rule("BID_MandalorianJetpack", &["CID_Mandalorian"]);
        table.add_rule("BID_KyloRenCape", &["CID_KyloRen"]);

        if let Ok(raw) = fs::read_to_string(catalog_path) {
            if let Ok(entries) = serde_json::from_str::<Vec<RawCatalogEntry>>(&raw) {
                for entry in entries {
                    let mut owners = HashSet::new();
                    owners.extend(entry.required_outfits);
                    owners.extend(entry.built_in_to);
                    owners.extend(entry.exclusive_to);
                    if !owners.is_empty() {
                        let normalized_id = Self::strip_prefix(&entry.id);
                        table
                            .exclusive_locks
                            .entry(normalized_id)
                            .or_default()
                            .extend(owners.into_iter().map(|o| Self::strip_prefix(&o)));
                    }
                }
            }
        }
        table
    }

    pub fn add_rule(&mut self, cosmetic_id: &str, allowed_outfits: &[&str]) {
        let entry = self
            .exclusive_locks
            .entry(Self::strip_prefix(cosmetic_id))
            .or_default();
        for outfit in allowed_outfits {
            entry.insert(Self::strip_prefix(outfit));
        }
    }

    /// Returns true when `cosmetic_template_id` is unrestricted or the
    /// equipped outfit is one of its allowed owners. Locked items owned by an
    /// account can still be worn with the correct outfit.
    pub fn is_allowed_for_outfit(
        &self,
        cosmetic_template_id: &str,
        equipped_outfit_id: &str,
        enforce_locks: bool,
    ) -> bool {
        if !enforce_locks {
            return true;
        }
        let item_key = Self::strip_prefix(cosmetic_template_id);
        let Some(allowed) = self.exclusive_locks.get(&item_key) else {
            return true;
        };
        allowed.contains(&Self::strip_prefix(equipped_outfit_id))
    }

    /// Enforce a lock for a loadout slot. Character changes are always allowed;
    /// every other slot must be compatible with the equipped outfit.
    pub fn enforce_equip(
        &self,
        slot: &str,
        cosmetic_template_id: &str,
        equipped_outfit_id: &str,
        enforce_locks: bool,
    ) -> Result<(), String> {
        if !enforce_locks
            || slot.eq_ignore_ascii_case("Character")
            || cosmetic_template_id.trim().is_empty()
            || self.is_allowed_for_outfit(cosmetic_template_id, equipped_outfit_id, true)
        {
            return Ok(());
        }
        let owners = self
            .exclusive_locks
            .get(&Self::strip_prefix(cosmetic_template_id))
            .map(|set| {
                let mut list: Vec<String> = set.iter().cloned().collect();
                list.sort();
                list.join(", ")
            })
            .unwrap_or_default();
        Err(format!(
            "Cosmetic '{}' is locked to outfit(s): {}. Equip a matching outfit first (current: '{}').",
            cosmetic_template_id,
            owners,
            if equipped_outfit_id.trim().is_empty() {
                "none"
            } else {
                equipped_outfit_id
            }
        ))
    }

    pub fn strip_prefix(template_id: &str) -> String {
        template_id
            .split_once(':')
            .map(|(_, id)| id)
            .unwrap_or(template_id)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_locks_allow_only_owner_outfits() {
        let table = CosmeticLockTable::load_from_catalog(Path::new("does-not-exist.json"));
        assert!(table.is_allowed_for_outfit(
            "AthenaDance:EID_TacticalCyclone",
            "CID_842_Athena_Commando_M_HightowerSquash",
            true
        ));
        assert!(!table.is_allowed_for_outfit(
            "AthenaDance:EID_TacticalCyclone",
            "CID_001_Athena_Commando_F",
            true
        ));
        assert!(table.is_allowed_for_outfit(
            "AthenaDance:EID_Floss",
            "CID_001_Athena_Commando_F",
            true
        ));
    }

    #[test]
    fn offline_sandbox_bypasses_every_lock() {
        let table = CosmeticLockTable::load_from_catalog(Path::new("missing.json"));
        assert!(table
            .enforce_equip(
                "Backpack",
                "AthenaBackpack:BID_SupermanCape",
                "CID_001_Athena_Commando_F",
                false
            )
            .is_ok());
        assert!(table.is_allowed_for_outfit(
            "Pickaxe:Pickaxe_ID_Mjolnir",
            "CID_001_Athena_Commando_F",
            false
        ));
    }

    #[test]
    fn online_enforcement_blocks_mismatched_equip_and_allows_character_swap() {
        let table = CosmeticLockTable::load_from_catalog(Path::new("missing.json"));
        let err = table
            .enforce_equip(
                "Glider",
                "AthenaGlider:Glider_ID_ThorMjolnir",
                "CID_001_Athena_Commando_F",
                true,
            )
            .expect_err("locked glider must be rejected online");
        assert!(err.contains("CID_407_Athena_Commando_M_Thor"), "{err}");
        assert!(table
            .enforce_equip(
                "Character",
                "AthenaCharacter:CID_408_Athena_Commando_M_Wolverine",
                "CID_001_Athena_Commando_F",
                true
            )
            .is_ok());
        assert!(table
            .enforce_equip(
                "Pickaxe",
                "AthenaPickaxe:Pickaxe_ID_WolverineClaws",
                "CID_408_Athena_Commando_M_Wolverine",
                true
            )
            .is_ok());
    }

    #[test]
    fn catalog_rules_merge_with_builtin_and_normalize_prefixes() {
        let dir = std::env::temp_dir().join(format!("rv1-locks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let catalog = dir.join("catalog.json");
        std::fs::write(
            &catalog,
            r#"[
                {"id":"AthenaDance:EID_Custom","required_outfits":["CID_CustomA"]},
                {"id":"Backpack:BID_Custom","exclusive_to":["CID_CustomB"],"built_in_to":["CID_CustomC"]},
                {"id":"Glider:Glider_Free","required_outfits":[]}
            ]"#,
        ).unwrap();
        let table = CosmeticLockTable::load_from_catalog(&catalog);
        assert!(table.is_allowed_for_outfit("AthenaDance:EID_Custom", "CID_CustomA", true));
        assert!(!table.is_allowed_for_outfit("AthenaDance:EID_Custom", "CID_CustomB", true));
        assert!(table.is_allowed_for_outfit("AthenaBackpack:BID_Custom", "CID_CustomC", true));
        assert!(table.is_allowed_for_outfit("AthenaGlider:Glider_Free", "CID_Any", true));
        assert!(table.exclusive_locks.contains_key("EID_TacticalCyclone"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
