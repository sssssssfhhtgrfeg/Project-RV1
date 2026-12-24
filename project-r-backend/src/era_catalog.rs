//! Dual-gate era/client catalog filter.
//!
//! Gate A (era ceiling): items must be released and have
//! `introduced_version <= active_era.final_version`.
//! Gate B (client ceiling): items must have `introduced_version <= client.version`
//! and must not use asset types the client cannot load (`AthenaShoe`,
//! `SparksSong`, `VehicleCosmetics_*` on pre-v28 builds).

use crate::catalog::ingest::{CatalogItem, ReleaseAuditFilter};
use crate::timeline::eras::{EraEntry, EraVersionTable, Version};
use serde::{Deserialize, Serialize};

pub const LEGACY_ASSET_CUTOFF: Version = Version::new(28, 0);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EraCatalogFilter {
    pub active_era: EraEntry,
    pub client_version: Version,
    pub client_build: Option<String>,
}

impl EraCatalogFilter {
    pub fn new(active_era: EraEntry, client_version: Version) -> Self {
        Self {
            active_era,
            client_version,
            client_build: None,
        }
    }

    pub fn for_server_and_client(active_era: &EraEntry, client_version: Version) -> Self {
        Self::new(active_era.clone(), client_version)
    }

    pub fn from_labels(active_era: &str, client_build: &str) -> Result<Self, String> {
        let table = EraVersionTable::canonical();
        let active = table.resolve(active_era)?;
        let client = Version::parse(client_build)
            .ok_or_else(|| format!("Unsupported client build '{client_build}'"))?;
        Ok(Self {
            active_era: active,
            client_version: client,
            client_build: Some(client_build.to_string()),
        })
    }

    /// Effective ceiling for a slot: the lower of Gate A and Gate B.
    pub fn effective_ceiling(&self) -> Version {
        self.active_era.final_version.min(self.client_version)
    }

    /// Gate A only: era ceiling + released-only audit.
    pub fn passes_gate_a(&self, item: &CatalogItem) -> bool {
        if !ReleaseAuditFilter::new().accepts(item) {
            return false;
        }
        item.version()
            .map(|v| v <= self.active_era.final_version)
            .unwrap_or(false)
    }

    /// True when the template's asset type is supported by the client build.
    pub fn asset_type_supported(asset_type: &str, client_version: Version) -> bool {
        let kind = asset_type.trim();
        let kind = kind.split_once(':').map(|(k, _)| k).unwrap_or(kind);
        if client_version < LEGACY_ASSET_CUTOFF {
            let upper = kind.to_ascii_uppercase();
            if upper.starts_with("ATHENASHOE")
                || upper.starts_with("COSMETICSHOES")
                || upper.starts_with("SPARKS")
                || upper.starts_with("VEHICLECOSMETICS")
            {
                return false;
            }
        }
        true
    }

    /// Gate B only: client build ceiling + supported asset type.
    pub fn passes_gate_b(&self, item: &CatalogItem) -> bool {
        let Some(version) = item.version() else {
            return false;
        };
        if version > self.client_version {
            return false;
        }
        Self::asset_type_supported(item.template_type(), self.client_version)
            && Self::asset_type_supported(&item.template_id, self.client_version)
    }

    /// Both gates plus the released-only audit.
    pub fn accepts(&self, item: &CatalogItem) -> bool {
        self.passes_gate_a(item) && self.passes_gate_b(item)
    }

    pub fn filter_items<'a>(&self, items: &'a [CatalogItem]) -> Vec<&'a CatalogItem> {
        items.iter().filter(|item| self.accepts(item)).collect()
    }

    pub fn filter_items_owned(&self, items: Vec<CatalogItem>) -> Vec<CatalogItem> {
        items
            .into_iter()
            .filter(|item| self.accepts(item))
            .collect()
    }

    /// Deterministically substitute an incompatible slot with a valid released
    /// item `<= both ceilings` that is not in `already_used`.
    pub fn substitute_slot<'a>(
        &self,
        slot_kind: &str,
        candidates: &'a [CatalogItem],
        already_used: &[String],
        seed: u64,
    ) -> Option<&'a CatalogItem> {
        let wanted = slot_kind.to_ascii_lowercase();
        let mut pool: Vec<&CatalogItem> = candidates
            .iter()
            .filter(|item| self.accepts(item))
            .filter(|item| {
                let id = item.id.as_str();
                let template = item.template_id.as_str();
                !already_used
                    .iter()
                    .any(|used| used == id || used == template)
            })
            .filter(|item| slot_matches(item, &wanted))
            .collect();
        if pool.is_empty() && !wanted.is_empty() {
            pool = candidates
                .iter()
                .filter(|item| self.accepts(item))
                .filter(|item| {
                    !already_used
                        .iter()
                        .any(|used| used == &item.id || used == &item.template_id)
                })
                .collect();
        }
        if pool.is_empty() {
            return None;
        }
        pool.sort_by_key(|item| substitution_key(seed, &item.template_id));
        pool.into_iter().next()
    }
}

fn slot_matches(item: &CatalogItem, wanted: &str) -> bool {
    if wanted.is_empty() {
        return true;
    }
    let kind = item.template_type().to_ascii_lowercase();
    match wanted {
        "outfit" | "character" | "athenacharacter" => kind == "athenacharacter",
        "emote" | "dance" | "athenadance" => kind == "athenadance",
        "pickaxe" | "harvesting_tool" | "athenapickaxe" => kind == "athenapickaxe",
        "glider" | "athenaglider" => kind == "athenaglider",
        "wrap" | "athenaitemwrap" => kind == "athenaitemwrap",
        "glider_or_wrap" | "glider/wrap" => kind == "athenaglider" || kind == "athenaitemwrap",
        "backpack" | "backbling" | "athenabackpack" => kind == "athenabackpack",
        "moneypack" | "money_pack" | "mtxpack" => kind == "mtxpack",
        other => kind == other,
    }
}

fn substitution_key(seed: u64, template_id: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ seed;
    for byte in template_id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Supported asset type matrix used by tests and diagnostics.
pub fn unsupported_for_client(template_id: &str, client_version: Version) -> bool {
    !EraCatalogFilter::asset_type_supported(template_id, client_version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ingest::builtin_released_catalog_items;
    use crate::timeline::eras::EraVersionTable;

    fn era(id: &str) -> EraEntry {
        EraVersionTable::canonical().lookup(id).unwrap()
    }

    #[test]
    fn gate_a_blocks_later_eras_even_for_new_client() {
        let catalog = builtin_released_catalog_items();
        let filter = EraCatalogFilter::new(era("Ch2S2"), Version::new(44, 10));
        for item in filter.filter_items(&catalog) {
            assert!(
                item.version().unwrap() <= Version::new(12, 61),
                "{}",
                item.template_id
            );
        }
    }

    #[test]
    fn gate_b_blocks_future_items_and_modern_assets_on_old_client() {
        let catalog = builtin_released_catalog_items();
        let filter = EraCatalogFilter::new(era("InfiniteS1"), Version::new(27, 11));
        assert!(!filter.accepts(
            catalog
                .iter()
                .find(|i| i.template_id.contains("Shoes_Released"))
                .unwrap()
        ));
        assert!(!EraCatalogFilter::asset_type_supported(
            "VehicleCosmetics_Body:Car",
            Version::new(27, 11)
        ));
        assert!(!EraCatalogFilter::asset_type_supported(
            "SparksSong:Jam",
            Version::new(27, 11)
        ));
        assert!(EraCatalogFilter::asset_type_supported(
            "AthenaShoe:Shoe",
            Version::new(28, 0)
        ));
        assert!(filter
            .filter_items(&catalog)
            .iter()
            .all(|item| item.version().unwrap() <= Version::new(27, 11)));
    }

    #[test]
    fn substitution_picks_compatible_released_item() {
        let catalog = builtin_released_catalog_items();
        let filter = EraCatalogFilter::new(era("InfiniteS1"), Version::new(11, 50));
        let replacement = filter
            .substitute_slot("outfit", &catalog, &[], 42)
            .expect("substitute");
        assert!(filter.accepts(replacement));
        assert_eq!(replacement.template_type(), "AthenaCharacter");
    }
}
