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
        table.add_rule("EID_WolverineClaws", &["CID_408_Athena_Commando_M_Wolverine"]);
        table.add_rule("Pickaxe_ID_WolverineClaws", &["CID_408_Athena_Commando_M_Wolverine"]);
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

    #[allow(dead_code)]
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

    pub fn strip_prefix(template_id: &str) -> String {
        template_id
            .split_once(':')
            .map(|(_, id)| id)
            .unwrap_or(template_id)
            .to_string()
    }
}
