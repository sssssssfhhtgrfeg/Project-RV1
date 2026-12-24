//! Persistent seasonal special packs: First-Time Join, Christmas 2026 and
//! New Year's 2027.
//!
//! The backend stores account state in redb (not SQLite), so one-time claims
//! live in `AccountVault::claimed_special_packs` alongside the athena and
//! common_core profiles. A claim mutates the vault under `VaultStore`'s
//! mutation lock and commits as one redb transaction, which gives the same
//! guarantee as the requested `claimed_special_packs (account_id, pack_id)`
//! primary key without creating a second database.
//!
//! Unlock-All mode already owns the reward cosmetics; inserts use
//! `entry().or_insert_with(...)`, so the V-Bucks bonus and GiftBox still apply
//! and no duplicate-cosmetic error can occur.

use chrono::{DateTime, Datelike, Utc};
use project_r_shared::{AccountVault, McpItem};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const FIRST_TIME_JOIN_PACK_ID: &str = "first_time_join";
pub const CHRISTMAS_PACK_ID: &str = "christmas_pack_2026";
pub const NEW_YEARS_PACK_ID: &str = "new_years_pack_2027";
pub const SPECIAL_OFFERS_SECTION: &str = "SpecialOffers";
pub const CHAPTER1_SPECIAL_SECTION: &str = "BRSpecialFeatured";
pub const GIFT_BOX_TEMPLATE: &str = "GiftBox:GB_MakeGood";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PackReward {
    pub template_id: String,
    pub quantity: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpecialPack {
    pub offer_id: String,
    pub pack_id: String,
    pub title: String,
    pub description: String,
    pub vbucks_price: i64,
    pub one_time_only: bool,
    pub vbucks_bonus: i64,
    pub rewards: Vec<PackReward>,
}

fn reward(template_id: &str) -> PackReward {
    PackReward {
        template_id: template_id.to_string(),
        quantity: 1,
    }
}

/// Every special pack, regardless of the current UTC date.
pub fn all_special_packs() -> Vec<SpecialPack> {
    vec![
        SpecialPack {
            offer_id: "projectr_pack_first_join_v1".to_string(),
            pack_id: FIRST_TIME_JOIN_PACK_ID.to_string(),
            title: "First-Time Join Pack".to_string(),
            description: "Free welcome bundle for new Project R accounts: Black Knight, Renegade Raider and Raider's Revenge plus 1,000 V-Bucks.".to_string(),
            vbucks_price: 0,
            one_time_only: true,
            vbucks_bonus: 1000,
            rewards: vec![
                reward("AthenaCharacter:CID_017_Athena_Commando_M"),
                reward("AthenaBackpack:BID_004_BlackKnight"),
                reward("AthenaPickaxe:Pickaxe_ID_013_Teslacoil"),
            ],
        },
        SpecialPack {
            offer_id: "projectr_pack_christmas_2026".to_string(),
            pack_id: CHRISTMAS_PACK_ID.to_string(),
            title: "Christmas / Winterfest Pack 2026".to_string(),
            description: "Gingerbread duo, Holiday Candy Cane pickaxe and Holiday glider, with 600 V-Bucks back. Active December 1-30 UTC.".to_string(),
            vbucks_price: 1200,
            one_time_only: true,
            vbucks_bonus: 600,
            rewards: vec![
                reward("AthenaCharacter:CID_049_Athena_Commando_M_HolidayGingerbread"),
                reward("AthenaCharacter:CID_050_Athena_Commando_F_HolidayGingerbread"),
                reward("AthenaPickaxe:Pickaxe_ID_015_HolidayCandyCane"),
                reward("AthenaGlider:Glider_ID_015_Holiday"),
            ],
        },
        SpecialPack {
            offer_id: "projectr_pack_new_years_2027".to_string(),
            pack_id: NEW_YEARS_PACK_ID.to_string(),
            title: "New Year's Pack 2027".to_string(),
            description: "K-pop fashion outfit, Fireworks emote and New Year's wrap, with 1,500 V-Bucks back. Active December 28 - January 7 UTC.".to_string(),
            vbucks_price: 1500,
            one_time_only: true,
            vbucks_bonus: 1500,
            rewards: vec![
                reward("AthenaCharacter:CID_313_Athena_Commando_M_KpopFashion"),
                reward("AthenaDance:EID_Fireworks"),
                reward("AthenaItemWrap:Wrap_012_NewYears"),
            ],
        },
    ]
}

fn christmas_active(now: DateTime<Utc>) -> bool {
    now.month() == 12 && (1..=30).contains(&now.day())
}

fn new_years_active(now: DateTime<Utc>) -> bool {
    (now.month() == 12 && now.day() >= 28) || (now.month() == 1 && now.day() <= 7)
}

/// Active packs for a specific UTC instant. The First-Time Join Pack is always
/// listed; seasonal packs follow their UTC date windows. `force_all` returns
/// all three for admin tooling.
pub fn get_active_special_packs_at(force_all: bool, now: DateTime<Utc>) -> Vec<SpecialPack> {
    all_special_packs()
        .into_iter()
        .filter(|pack| {
            force_all
                || pack.pack_id == FIRST_TIME_JOIN_PACK_ID
                || (pack.pack_id == CHRISTMAS_PACK_ID && christmas_active(now))
                || (pack.pack_id == NEW_YEARS_PACK_ID && new_years_active(now))
        })
        .collect()
}

/// Active packs using the current UTC date.
pub fn get_active_special_packs(force_all: bool) -> Vec<SpecialPack> {
    get_active_special_packs_at(force_all, Utc::now())
}

/// Find a currently purchasable pack by offer ID at a specific instant.
pub fn find_active_pack_at(offer_id: &str, now: DateTime<Utc>) -> Option<SpecialPack> {
    let wanted = offer_id.trim();
    get_active_special_packs_at(false, now)
        .into_iter()
        .find(|pack| pack.offer_id.eq_ignore_ascii_case(wanted))
}

/// Find a currently purchasable pack by offer ID (seasonal windows enforced).
pub fn find_active_pack(offer_id: &str) -> Option<SpecialPack> {
    find_active_pack_at(offer_id, Utc::now())
}

/// Find any pack by offer ID, including out-of-season seasonal packs (admin).
#[allow(dead_code)]
pub fn find_pack_by_offer_id(offer_id: &str) -> Option<SpecialPack> {
    let wanted = offer_id.trim();
    all_special_packs()
        .into_iter()
        .find(|pack| pack.offer_id.eq_ignore_ascii_case(wanted))
}

pub fn find_pack_by_id(pack_id: &str) -> Option<SpecialPack> {
    all_special_packs()
        .into_iter()
        .find(|pack| pack.pack_id.eq_ignore_ascii_case(pack_id.trim()))
}

pub fn is_pack_claimed(vault: &AccountVault, pack_id: &str) -> bool {
    vault.claimed_special_packs.contains_key(pack_id)
}

fn item_grant(template_id: &str, quantity: i64, attributes: Value) -> Value {
    json!({
        "templateId": template_id,
        "quantity": quantity,
        "attributes": attributes,
    })
}

/// Serialize active packs into Fortnite `/storefront/v2/catalog` entries using
/// the default (latest) era.
#[allow(dead_code)]
pub fn build_storefront_catalog_entries(force_all: bool) -> Vec<Value> {
    let era = project_r_shared::eras::EraCapabilities::for_version("44.10");
    build_storefront_catalog_entries_for_era(force_all, &era)
}

/// Era-filtered pack entries. Cosmetic grants unsupported by the client build
/// (for example Kicks/Cars on v12.41) are excluded before counting, and
/// `itemCount`/`item_count` equals `itemGrants.len()` exactly.
pub fn build_storefront_catalog_entries_for_era(
    force_all: bool,
    era: &project_r_shared::eras::EraCapabilities,
) -> Vec<Value> {
    get_active_special_packs(force_all)
        .into_iter()
        .filter_map(|pack| {
            let mut seen = std::collections::BTreeSet::new();
            let mut item_grants: Vec<Value> = pack
                .rewards
                .iter()
                .filter(|reward| {
                    !reward.template_id.trim().is_empty()
                        && era.supports_template_id(&reward.template_id)
                        && seen.insert(reward.template_id.clone())
                })
                .map(|reward| {
                    item_grant(
                        &reward.template_id,
                        reward.quantity.max(1),
                        json!({ "item_seen": false, "variants": [] }),
                    )
                })
                .collect();
            if pack.vbucks_bonus > 0 {
                item_grants.push(item_grant(
                    "Currency:MtxPurchased",
                    pack.vbucks_bonus,
                    json!({ "platform": "Shared" }),
                ));
            }
            let items: Vec<Value> = item_grants
                .iter()
                .map(|grant| {
                    let template = grant["templateId"].as_str().unwrap_or_default();
                    let item_id = template
                        .split_once(':')
                        .map(|(_, id)| id)
                        .unwrap_or(template);
                    json!({
                        "itemType": template,
                        "itemId": item_id,
                        "quantity": grant["quantity"].as_i64().unwrap_or(1),
                    })
                })
                .collect();
            let item_count = item_grants.len();
            if item_count == 0 {
                return None;
            }
            Some(json!({
                "offerId": pack.offer_id,
                "devName": pack.offer_id,
                "offerType": "Static",
                "title": pack.title,
                "description": pack.description,
                "fulfillmentIds": [],
                "currencyType": "MtxCurrency",
                "price": pack.vbucks_price,
                "prices": [{
                    "currencyType": "MtxCurrency",
                    "price": pack.vbucks_price,
                    "saleExpiration": "2099-12-31T23:59:59.999Z"
                }],
                "dailyLimit": 1,
                "weeklyLimit": 1,
                "monthlyLimit": 1,
                "quantityLimit": 1,
                "oneTimeOnly": pack.one_time_only,
                "TileSize": "DoubleWide",
                "tileSize": "DoubleWide",
                "SectionId": SPECIAL_OFFERS_SECTION,
                "sectionId": SPECIAL_OFFERS_SECTION,
                "categories": [SPECIAL_OFFERS_SECTION],
                "bannerText": pack.title,
                "vbucksPrice": pack.vbucks_price,
                "vbucksBonus": pack.vbucks_bonus,
                "itemGrants": item_grants,
                "items": items,
                "itemCount": item_count,
                "item_count": item_count,
                "attributes": {
                    "sectionId": SPECIAL_OFFERS_SECTION,
                    "tabId": SPECIAL_OFFERS_SECTION,
                    "title": pack.title,
                    "description": pack.description,
                    "oneTimeOnly": pack.one_time_only,
                    "vbucksPrice": pack.vbucks_price,
                    "vbucksBonus": pack.vbucks_bonus,
                    "packId": pack.pack_id,
                },
                "meta": {},
                "metaInfo": [],
                "displayPriority": 0,
                "sortPriority": 0,
                "groupPriority": 0,
                "gifted": false,
                "refundable": false,
            }))
        })
        .collect()
}

fn gift_loot_list(pack: &SpecialPack) -> Vec<Value> {
    let mut loot: Vec<Value> = pack
        .rewards
        .iter()
        .map(|reward| {
            let item_id = reward
                .template_id
                .split_once(':')
                .map(|(_, id)| id)
                .unwrap_or(&reward.template_id);
            json!({
                "itemType": reward.template_id,
                "itemId": item_id,
                "quantity": reward.quantity.max(1),
                "attributes": { "item_seen": false, "variants": [] },
            })
        })
        .collect();
    if pack.vbucks_bonus > 0 {
        loot.push(json!({
            "itemType": "Currency:MtxPurchased",
            "itemId": "Currency:MtxPurchased",
            "quantity": pack.vbucks_bonus,
            "attributes": { "platform": "Shared" },
        }));
    }
    loot
}

/// Attach the in-game reward-opening gift box. Existing cosmetics are kept in
/// place. When an earlier unopened box is still present, its loot list and
/// message are merged into the same `GiftBox:GB_MakeGood` item instead of
/// being overwritten, and Currency entries are summed.
fn attach_gift_box(vault: &mut AccountVault, pack: &SpecialPack, now: DateTime<Utc>) -> bool {
    let Some(athena) = vault.profiles.get_mut("athena") else {
        return false;
    };
    let mut loot_list = Vec::<Value>::new();
    let mut old_message = String::new();
    if let Some(existing) = athena.items.get(GIFT_BOX_TEMPLATE) {
        let opened = existing
            .attributes
            .get("item_seen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !opened {
            if let Some(old) = existing
                .attributes
                .get("lootList")
                .and_then(Value::as_array)
            {
                loot_list.extend(old.iter().cloned());
            }
            old_message = existing
                .attributes
                .get("params")
                .and_then(|params| params.get("userMessage"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
        }
    }
    for entry in gift_loot_list(pack) {
        let kind = entry
            .get("itemType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let qty = entry.get("quantity").and_then(Value::as_i64).unwrap_or(1);
        if kind == "Currency:MtxPurchased" {
            if let Some(currency) = loot_list.iter_mut().find(|old| {
                old.get("itemType").and_then(Value::as_str) == Some("Currency:MtxPurchased")
            }) {
                let old_qty = currency
                    .get("quantity")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                currency["quantity"] = json!(old_qty.saturating_add(qty));
                continue;
            }
        } else if loot_list
            .iter()
            .any(|old| old.get("itemType").and_then(Value::as_str) == Some(kind.as_str()))
        {
            continue;
        }
        loot_list.push(entry);
    }
    let new_message = format!("{} opened! Your rewards are ready.", pack.title);
    let message = if old_message.is_empty() {
        new_message
    } else if old_message.contains(&pack.title) {
        old_message
    } else {
        format!("{old_message} {new_message}")
    };
    athena.items.insert(
        GIFT_BOX_TEMPLATE.to_string(),
        McpItem {
            template_id: GIFT_BOX_TEMPLATE.to_string(),
            attributes: json!({
                "item_seen": false,
                "variants": [],
                "packId": pack.pack_id,
                "vbucksBonus": pack.vbucks_bonus,
                "params": { "userMessage": message },
                "lootList": loot_list,
            }),
            quantity: 1,
        },
    );
    athena.updated = now;
    true
}

/// Claim one pack inside the vault. Returns `false` when the pack is already
/// claimed or the account cannot pay `vbucks_price`; the vault is unchanged in
/// both cases. The caller persists the vault (normally via `mutate_account`).
pub fn claim_special_pack(vault: &mut AccountVault, account_id: &str, pack: &SpecialPack) -> bool {
    if !account_id.trim().is_empty() && !account_id.eq_ignore_ascii_case(&vault.account_id) {
        return false;
    }
    if pack.one_time_only && vault.claimed_special_packs.contains_key(&pack.pack_id) {
        return false;
    }
    if pack.vbucks_price > 0 && vault.vbucks < pack.vbucks_price {
        return false;
    }
    let now = Utc::now();
    let price = pack.vbucks_price.max(0);
    let bonus = pack.vbucks_bonus.max(0);
    let new_balance = (vault.vbucks - price).saturating_add(bonus);
    if new_balance < 0 {
        return false;
    }
    vault.vbucks = new_balance;

    if let Some(common_core) = vault.profiles.get_mut("common_core") {
        match common_core.items.get_mut("Currency:MtxPurchased") {
            Some(mtx) => {
                mtx.quantity = new_balance;
                mtx.attributes = json!({ "platform": "Shared" });
            }
            None => {
                common_core.items.insert(
                    "Currency:MtxPurchased".to_string(),
                    McpItem {
                        template_id: "Currency:MtxPurchased".to_string(),
                        attributes: json!({ "platform": "Shared" }),
                        quantity: new_balance,
                    },
                );
            }
        }
        common_core.rvn += 1;
        common_core.command_revision += 1;
        common_core.updated = now;
    }

    if let Some(athena) = vault.profiles.get_mut("athena") {
        for reward in &pack.rewards {
            athena
                .items
                .entry(reward.template_id.clone())
                .or_insert_with(|| McpItem {
                    template_id: reward.template_id.clone(),
                    attributes: json!({ "item_seen": false, "variants": [] }),
                    quantity: reward.quantity.max(1),
                });
        }
        athena.rvn += 1;
        athena.command_revision += 1;
        athena.updated = now;
        attach_gift_box(vault, pack, now);
    }

    vault
        .claimed_special_packs
        .insert(pack.pack_id.clone(), now);
    true
}

/// Grant the First-Time Join Pack to a vault once. Returns `true` only when
/// this call performed the grant.
pub fn ensure_first_time_join_pack(vault: &mut AccountVault) -> bool {
    let Some(pack) = find_pack_by_id(FIRST_TIME_JOIN_PACK_ID) else {
        return false;
    };
    if vault.claimed_special_packs.contains_key(&pack.pack_id) {
        return false;
    }
    let account_id = vault.account_id.clone();
    claim_special_pack(vault, &account_id, &pack)
}

/// Build the `multiUpdate` entry for one profile, matching the MCP shape.
pub fn profile_multi_update(profile: &project_r_shared::McpProfile, now: DateTime<Utc>) -> Value {
    json!({
        "profileRevision": profile.rvn,
        "profileId": profile.profile_id,
        "profileChangesBaseRevision": profile.rvn.saturating_sub(1),
        "profileChanges": [{ "changeType": "fullProfileUpdate", "profile": profile }],
        "profileCommandRevision": profile.command_revision,
        "serverTime": now,
        "responseVersion": 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::build_default_vault;
    use crate::db::VaultStore;
    use project_r_shared::{ProgressionMode, ProjectRConfig};
    use std::path::PathBuf;

    fn temp_config(tag: &str) -> (PathBuf, ProjectRConfig) {
        let dir =
            std::env::temp_dir().join(format!("projectr-packs-{tag}-{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = ProjectRConfig::default();
        cfg.storage.database_dir = dir.display().to_string();
        cfg.storage.database_file = dir.join("vault.redb").display().to_string();
        (dir, cfg)
    }

    #[test]
    fn pack_counts_match_valid_item_grants_on_legacy_era() {
        let old_era = project_r_shared::eras::EraCapabilities::for_version("12.41");
        let entries = build_storefront_catalog_entries_for_era(true, &old_era);
        assert!(!entries.is_empty());
        for entry in &entries {
            let grants = entry["itemGrants"].as_array().expect("itemGrants");
            assert_eq!(entry["itemCount"].as_u64(), Some(grants.len() as u64));
            assert_eq!(entry["item_count"].as_u64(), Some(grants.len() as u64));
            let mut seen = std::collections::BTreeSet::new();
            for grant in grants {
                let tid = grant["templateId"].as_str().expect("templateId");
                assert!(!tid.trim().is_empty(), "empty grant in storefront");
                assert!(seen.insert(tid.to_string()), "duplicate grant {tid}");
                assert!(
                    tid == "Currency:MtxPurchased" || old_era.supports_template_id(tid),
                    "unsupported grant {tid} leaked on 12.41"
                );
            }
            let items = entry["items"].as_array().expect("items");
            assert_eq!(items.len(), grants.len());
            assert!(entry.get("vbucksBonus").is_some());
        }
    }

    #[test]
    fn first_time_join_grants_once_and_persists() {
        let (dir, cfg) = temp_config("first");
        {
            let store = VaultStore::open(&cfg).expect("open redb vault");
            store
                .save_account(&build_default_vault(
                    "newbie",
                    "Newbie",
                    ProgressionMode::Progression,
                    0,
                    0,
                ))
                .expect("seed account");

            let first = store
                .mutate_account("newbie", |vault| {
                    assert!(ensure_first_time_join_pack(vault));
                    assert!(!ensure_first_time_join_pack(vault));
                    Ok(())
                })
                .expect("first claim");
            assert_eq!(first.vbucks, 1000);
            let athena = &first.profiles["athena"];
            assert!(athena
                .items
                .contains_key("AthenaCharacter:CID_017_Athena_Commando_M"));
            assert!(athena
                .items
                .contains_key("AthenaBackpack:BID_004_BlackKnight"));
            assert!(athena
                .items
                .contains_key("AthenaPickaxe:Pickaxe_ID_013_Teslacoil"));
            assert!(athena.items.contains_key(GIFT_BOX_TEMPLATE));
            assert_eq!(
                first.profiles["common_core"].items["Currency:MtxPurchased"].quantity,
                1000
            );
            assert!(first.claimed_special_packs[FIRST_TIME_JOIN_PACK_ID].timestamp() > 0);

            let second = store
                .mutate_account("newbie", |vault| {
                    assert!(!ensure_first_time_join_pack(vault));
                    Ok(())
                })
                .expect("second call");
            assert_eq!(second.vbucks, 1000);
        }
        // Reopen redb to prove the claim survives a restart.
        let store = VaultStore::open(&cfg).expect("reopen redb vault");
        let reloaded = store
            .get_or_create_account("newbie", "Newbie")
            .expect("reload account");
        assert!(reloaded
            .claimed_special_packs
            .contains_key(FIRST_TIME_JOIN_PACK_ID));
        assert_eq!(reloaded.vbucks, 1000);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claim_checks_funds_and_blocks_duplicates() {
        let (dir, cfg) = temp_config("claim");
        let store = VaultStore::open(&cfg).expect("open redb vault");
        store
            .save_account(&build_default_vault(
                "shopper",
                "Shopper",
                ProgressionMode::Progression,
                500,
                0,
            ))
            .expect("seed account");
        let christmas = find_pack_by_id(CHRISTMAS_PACK_ID).expect("christmas pack");

        // V-Bucks < 1200: rejected, nothing charged or claimed.
        let poor = store
            .mutate_account("shopper", |vault| {
                assert!(!claim_special_pack(vault, "shopper", &christmas));
                Ok(())
            })
            .expect("insufficient claim");
        assert_eq!(poor.vbucks, 500);
        assert!(!poor.claimed_special_packs.contains_key(CHRISTMAS_PACK_ID));
        assert!(!poor.profiles["athena"]
            .items
            .contains_key(GIFT_BOX_TEMPLATE));

        // V-Bucks >= 1200: succeeds, nets the 600 bonus (1500 - 1200 + 600).
        let paid = store
            .mutate_account("shopper", |vault| {
                vault.vbucks = 1500;
                assert!(claim_special_pack(vault, "shopper", &christmas));
                Ok(())
            })
            .expect("paid claim");
        assert_eq!(paid.vbucks, 900);
        assert!(paid.claimed_special_packs.contains_key(CHRISTMAS_PACK_ID));
        let athena = &paid.profiles["athena"];
        assert!(athena
            .items
            .contains_key("AthenaCharacter:CID_049_Athena_Commando_M_HolidayGingerbread"));
        assert!(athena
            .items
            .contains_key("AthenaGlider:Glider_ID_015_Holiday"));
        let gift_box = &athena.items[GIFT_BOX_TEMPLATE];
        let loot = gift_box.attributes["lootList"]
            .as_array()
            .expect("gift box lootList");
        assert!(loot
            .iter()
            .any(|entry| entry["itemType"] == "Currency:MtxPurchased" && entry["quantity"] == 600));
        assert_eq!(
            paid.profiles["common_core"].items["Currency:MtxPurchased"].quantity,
            900
        );

        // Duplicate claim is rejected and does not charge again.
        let dup = store
            .mutate_account("shopper", |vault| {
                assert!(!claim_special_pack(vault, "shopper", &christmas));
                Ok(())
            })
            .expect("duplicate claim");
        assert_eq!(dup.vbucks, 900);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unlock_all_still_grants_bonus_without_duplicate_errors() {
        let mut vault = build_default_vault(
            "collector",
            "Collector",
            ProgressionMode::UnlockAll,
            1000,
            3,
        );
        let before = vault.vbucks;
        let new_year = find_pack_by_id(NEW_YEARS_PACK_ID).expect("new years pack");
        assert!(claim_special_pack(&mut vault, "collector", &new_year));
        // Unlock All starts at >= 1,000,000 V-Bucks and still receives the 1,500 bonus.
        assert_eq!(vault.vbucks, before - 1500 + 1500);
        assert_eq!(
            vault.profiles["common_core"].items["Currency:MtxPurchased"].quantity,
            vault.vbucks
        );
        assert!(vault.profiles["athena"]
            .items
            .contains_key(GIFT_BOX_TEMPLATE));
        assert!(!claim_special_pack(&mut vault, "collector", &new_year));
    }

    #[test]
    fn active_pack_lookup_respects_seasonal_windows() {
        let dec23 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 23, 12, 0, 0).unwrap();
        let feb1 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2027, 2, 1, 12, 0, 0).unwrap();
        assert!(find_active_pack_at("projectr_pack_christmas_2026", dec23).is_some());
        assert!(find_active_pack_at("projectr_pack_new_years_2027", dec23).is_none());
        assert!(find_active_pack_at("projectr_pack_christmas_2026", feb1).is_none());
        assert!(find_active_pack_at("projectr_pack_new_years_2027", feb1).is_none());
        assert!(find_active_pack_at("projectr_pack_first_join_v1", feb1).is_some());
    }

    #[test]
    fn second_pack_claim_merges_unopened_gift_box_loot() {
        let mut vault =
            build_default_vault("gifter", "Gifter", ProgressionMode::Progression, 5000, 0);
        let first = find_pack_by_id(FIRST_TIME_JOIN_PACK_ID).unwrap();
        let christmas = find_pack_by_id(CHRISTMAS_PACK_ID).unwrap();
        assert!(claim_special_pack(&mut vault, "gifter", &first));
        assert!(claim_special_pack(&mut vault, "gifter", &christmas));
        let gift_box = &vault.profiles["athena"].items[GIFT_BOX_TEMPLATE];
        let loot = gift_box.attributes["lootList"]
            .as_array()
            .expect("gift box lootList");
        for tid in [
            "AthenaCharacter:CID_017_Athena_Commando_M",
            "AthenaCharacter:CID_049_Athena_Commando_M_HolidayGingerbread",
            "AthenaPickaxe:Pickaxe_ID_015_HolidayCandyCane",
        ] {
            assert!(
                loot.iter().any(|entry| entry["itemType"] == tid),
                "missing {tid} in merged gift box"
            );
        }
        let currency: Vec<i64> = loot
            .iter()
            .filter(|entry| entry["itemType"] == "Currency:MtxPurchased")
            .map(|entry| entry["quantity"].as_i64().unwrap_or(0))
            .collect();
        assert_eq!(currency, vec![1600]);
        let message = gift_box.attributes["params"]["userMessage"]
            .as_str()
            .unwrap_or("");
        assert!(message.contains("First-Time Join Pack"));
        assert!(message.contains("Christmas / Winterfest Pack 2026"));
    }

    #[test]
    fn seasonal_windows_and_storefront_entries_match_contract() {
        let dec23 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 23, 12, 0, 0).unwrap();
        let dec29 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 29, 12, 0, 0).unwrap();
        let jan3 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2027, 1, 3, 12, 0, 0).unwrap();
        let feb1 = chrono::TimeZone::with_ymd_and_hms(&Utc, 2027, 2, 1, 12, 0, 0).unwrap();

        let ids = |now| -> Vec<String> {
            get_active_special_packs_at(false, now)
                .into_iter()
                .map(|p| p.pack_id)
                .collect()
        };
        assert_eq!(ids(dec23), vec![FIRST_TIME_JOIN_PACK_ID, CHRISTMAS_PACK_ID]);
        assert_eq!(
            ids(dec29),
            vec![
                FIRST_TIME_JOIN_PACK_ID,
                CHRISTMAS_PACK_ID,
                NEW_YEARS_PACK_ID
            ]
        );
        assert_eq!(ids(jan3), vec![FIRST_TIME_JOIN_PACK_ID, NEW_YEARS_PACK_ID]);
        assert_eq!(ids(feb1), vec![FIRST_TIME_JOIN_PACK_ID]);
        assert_eq!(get_active_special_packs_at(true, feb1).len(), 3);

        let first = find_pack_by_id(FIRST_TIME_JOIN_PACK_ID).unwrap();
        assert_eq!(first.offer_id, "projectr_pack_first_join_v1");
        assert_eq!(first.vbucks_price, 0);
        assert_eq!(first.vbucks_bonus, 1000);
        let christmas = find_pack_by_id(CHRISTMAS_PACK_ID).unwrap();
        assert_eq!(christmas.offer_id, "projectr_pack_christmas_2026");
        assert_eq!(christmas.vbucks_price, 1200);
        assert_eq!(christmas.vbucks_bonus, 600);
        let new_year = find_pack_by_id(NEW_YEARS_PACK_ID).unwrap();
        assert_eq!(new_year.offer_id, "projectr_pack_new_years_2027");
        assert_eq!(new_year.vbucks_price, 1500);
        assert_eq!(new_year.vbucks_bonus, 1500);

        let entries = build_storefront_catalog_entries(true);
        assert_eq!(entries.len(), 3);
        for entry in &entries {
            assert_eq!(entry["currencyType"], "MtxCurrency");
            assert_eq!(entry["dailyLimit"], 1);
            assert_eq!(entry["TileSize"], "DoubleWide");
            assert_eq!(entry["SectionId"], "SpecialOffers");
            let grants = entry["itemGrants"].as_array().unwrap();
            assert!(grants
                .iter()
                .any(|g| g["templateId"] == "Currency:MtxPurchased"));
        }
        let winter = entries
            .iter()
            .find(|e| e["offerId"] == "projectr_pack_christmas_2026")
            .unwrap();
        assert!(winter["itemGrants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["templateId"] == "Currency:MtxPurchased" && g["quantity"] == 600));
    }
}
