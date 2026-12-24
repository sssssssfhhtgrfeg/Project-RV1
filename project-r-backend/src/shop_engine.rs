//! Non-repeating procedural Item Shop anchored to 01:00:00 UTC (8:00 PM EST).
//!
//! * Exact daily reset/expiration at 01:00 UTC, pre-generation 5 seconds early.
//! * Anti-duplicate history excludes the last `min(14, pool_size / 3)` cycles
//!   and prefers items unseen for the longest time.
//! * Required sections: BRWeeklyStorefront (2–4 complete sets + 2–4 spotlight
//!   outfits), BRDailyStorefront (6 items: 2 outfits, 2 emotes, 1 pickaxe,
//!   1 glider/wrap), BRSpecialFeatured (2–3 V-Bucks money packs with a
//!   14-cycle cooldown), plus calendar-driven seasonal tabs.

use crate::catalog::ingest::{CatalogItem, MasterCatalog, ReleaseAuditFilter};
use crate::era_catalog::EraCatalogFilter;
use crate::timeline::eras::{EraEntry, Version};
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const SHOP_RESET_UTC_HOUR: u32 = 1;
pub const SHOP_RESET_UTC_MINUTE: u32 = 0;
pub const SHOP_PREGENERATE_SECONDS: i64 = 5;
pub const SHOP_HISTORY_MAX_CYCLES: usize = 14;
pub const MONEY_PACK_COOLDOWN_CYCLES: usize = 14;

/// One 01:00 UTC shop cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UtcShopSlot {
    pub slot_key: String,
    pub opens_at_utc: DateTime<Utc>,
    pub expires_at_utc: DateTime<Utc>,
    pub pregenerate_at_utc: DateTime<Utc>,
    pub seconds_until_reset: i64,
}

impl UtcShopSlot {
    pub fn next_rotation_utc(&self) -> DateTime<Utc> {
        self.expires_at_utc
    }

    pub fn should_pregenerate(&self, now: DateTime<Utc>) -> bool {
        now >= self.pregenerate_at_utc && now < self.expires_at_utc
    }
}

fn utc_at_hms_01(date: chrono::NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(
        &date
            .and_hms_opt(SHOP_RESET_UTC_HOUR, SHOP_RESET_UTC_MINUTE, 0)
            .expect("valid 01:00 UTC"),
    )
}

/// Next 01:00:00 UTC strictly after `now`.
pub fn next_shop_reset_utc(now: DateTime<Utc>) -> DateTime<Utc> {
    let today_boundary = utc_at_hms_01(now.date_naive());
    if now < today_boundary {
        today_boundary
    } else {
        utc_at_hms_01(now.date_naive() + Duration::days(1))
    }
}

/// The active 01:00-to-01:00 UTC cycle for `now`.
pub fn shop_slot_utc(now: DateTime<Utc>) -> UtcShopSlot {
    let today_boundary = utc_at_hms_01(now.date_naive());
    let (opens, expires) = if now >= today_boundary {
        (
            today_boundary,
            utc_at_hms_01(now.date_naive() + Duration::days(1)),
        )
    } else {
        (
            utc_at_hms_01(now.date_naive() - Duration::days(1)),
            today_boundary,
        )
    };
    UtcShopSlot {
        slot_key: opens.format("%Y-%m-%d").to_string(),
        opens_at_utc: opens,
        expires_at_utc: expires,
        pregenerate_at_utc: expires - Duration::seconds(SHOP_PREGENERATE_SECONDS),
        seconds_until_reset: (expires - now).num_seconds().max(0),
    }
}

pub const CATALOG_OUTDATED_STANZA_TYPE: &str = "com.epicgames.catalog.catalog_outdated";

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// XMPP push emitted with pre-generated shops 5 seconds before 01:00 UTC.
pub fn build_catalog_outdated_stanza(account_id: Option<&str>, now: DateTime<Utc>) -> String {
    let target = account_id
        .map(|id| format!("{}@projectr.local", xml_escape(id.trim())))
        .unwrap_or_else(|| "projectr.local".to_string());
    let next_reset = next_shop_reset_utc(now);
    let body = json!({
        "type": CATALOG_OUTDATED_STANZA_TYPE,
        "payload": {
            "catalogType": "storefront",
            "refreshCatalog": true,
            "rotationAt": next_reset.to_rfc3339(),
            "expiration": next_reset.to_rfc3339(),
        },
        "timestamp": now.to_rfc3339(),
    })
    .to_string();
    format!(
        "<message from=\"xmpp-admin@projectr.local\" to=\"{target}\" type=\"{CATALOG_OUTDATED_STANZA_TYPE}\"><body>{}</body></message>",
        xml_escape(&body)
    )
}

/// True during the 5-second window before the next 01:00 UTC reset.
pub fn pregeneration_window_open(now: DateTime<Utc>) -> bool {
    let next = next_shop_reset_utc(now);
    let start = next - Duration::seconds(SHOP_PREGENERATE_SECONDS);
    now >= start && now < next
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopGrant {
    pub template_id: String,
    pub item_id: String,
    pub quantity: i64,
    pub asset_type: String,
    pub introduced_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopOffer {
    pub offer_id: String,
    pub dev_name: String,
    pub title: String,
    pub description: String,
    pub section_id: String,
    pub template_ids: Vec<String>,
    pub items: Vec<ShopGrant>,
    pub price_vbucks: i64,
    pub currency: String,
    pub bundle: bool,
    pub set_id: Option<String>,
    pub introduced_version: String,
    pub asset_type: String,
    pub vbucks_amount: Option<i64>,
    pub money_pack_kind: Option<String>,
    pub seasonal_tags: Vec<String>,
    pub lego_compatible: bool,
}

impl ShopOffer {
    pub fn item_count(&self) -> usize {
        self.items.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalTab {
    pub tab_id: String,
    pub name: String,
    pub tag: String,
    pub offers: Vec<ShopOffer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProceduralShop {
    pub rotation_id: String,
    pub slot_key: String,
    pub generated_at: DateTime<Utc>,
    pub opens_at_utc: DateTime<Utc>,
    /// Exact next 01:00:00 UTC boundary.
    pub expires_at: DateTime<Utc>,
    #[serde(rename = "expiration")]
    pub expiration: DateTime<Utc>,
    pub active_era_id: String,
    pub active_era_final_version: String,
    pub client_version: String,
    pub cycle_index: u64,
    pub weekly_storefront: Vec<ShopOffer>,
    pub daily_storefront: Vec<ShopOffer>,
    pub special_featured: Vec<ShopOffer>,
    pub seasonal_tabs: Vec<SeasonalTab>,
    pub curator_summary: String,
}

impl ProceduralShop {
    pub fn weekly(&self) -> &[ShopOffer] {
        &self.weekly_storefront
    }

    pub fn daily(&self) -> &[ShopOffer] {
        &self.daily_storefront
    }

    pub fn money_packs(&self) -> &[ShopOffer] {
        &self.special_featured
    }

    pub fn seasonal(&self) -> &[SeasonalTab] {
        &self.seasonal_tabs
    }

    pub fn storefronts_json(&self) -> Value {
        build_storefront_json(self)
    }

    /// Aliases matching the Fortnite tab names.
    pub fn section(&self, section_id: &str) -> Vec<&ShopOffer> {
        match section_id {
            "BRWeeklyStorefront" | "Weekly" | "Featured" => self.weekly_storefront.iter().collect(),
            "BRDailyStorefront" | "Daily" => self.daily_storefront.iter().collect(),
            "BRSpecialFeatured" | "Special" | "MoneyPacks" => {
                self.special_featured.iter().collect()
            }
            other => self
                .seasonal_tabs
                .iter()
                .find(|t| t.tab_id == other || t.name == other)
                .map(|t| t.offers.iter().collect())
                .unwrap_or_default(),
        }
    }

    pub fn all_offer_item_ids(&self) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        for offer in self
            .weekly_storefront
            .iter()
            .chain(self.daily_storefront.iter())
            .chain(self.special_featured.iter())
            .chain(self.seasonal_tabs.iter().flat_map(|t| t.offers.iter()))
        {
            for grant in &offer.items {
                if grant.asset_type == "Currency" || grant.item_id == "MtxPurchased" {
                    continue;
                }
                ids.insert(grant.item_id.clone());
                ids.insert(grant.template_id.clone());
            }
        }
        ids
    }

    pub fn all_offer_ids(&self) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        for offer in self
            .weekly_storefront
            .iter()
            .chain(self.daily_storefront.iter())
            .chain(self.special_featured.iter())
            .chain(self.seasonal_tabs.iter().flat_map(|t| t.offers.iter()))
        {
            ids.insert(offer.offer_id.clone());
        }
        ids
    }
}

/// One archived shop cycle used to prevent repeats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopHistoryCycle {
    pub cycle_index: u64,
    pub slot_key: String,
    pub rotation_id: String,
    pub generated_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub item_ids: Vec<String>,
    pub offer_ids: Vec<String>,
}

/// Persistent rotation history (stored per isolated database).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopRotationHistory {
    pub cycles: Vec<ShopHistoryCycle>,
}

impl ShopRotationHistory {
    pub fn from_slice(cycles: Vec<ShopHistoryCycle>) -> Self {
        Self { cycles }
    }

    pub fn last_cycle(&self) -> Option<&ShopHistoryCycle> {
        self.cycles.last()
    }

    pub fn len(&self) -> usize {
        self.cycles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cycles.is_empty()
    }

    pub fn next_cycle_index(&self) -> u64 {
        self.cycles
            .last()
            .map(|c| c.cycle_index.saturating_add(1))
            .unwrap_or(0)
    }

    fn prune(&mut self, keep: usize) {
        let max_keep = keep.max(SHOP_HISTORY_MAX_CYCLES * 2);
        if self.cycles.len() > max_keep {
            let drop_count = self.cycles.len() - max_keep;
            self.cycles.drain(0..drop_count);
        }
    }

    /// Most recent cycle index in which an item was featured.
    pub fn last_seen(&self) -> BTreeMap<String, u64> {
        let mut map = BTreeMap::new();
        for cycle in &self.cycles {
            for id in &cycle.item_ids {
                map.insert(id.clone(), cycle.cycle_index);
            }
        }
        map
    }
}

fn hash64(seed: u64, value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ seed;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn exclusion_window(pool_size: usize) -> usize {
    SHOP_HISTORY_MAX_CYCLES.min(pool_size / 3)
}

fn ids_excluded_in_last_cycles(
    history: &ShopRotationHistory,
    pool: &[&CatalogItem],
    window: usize,
) -> BTreeSet<String> {
    let mut excluded = BTreeSet::new();
    if window == 0 {
        return excluded;
    }
    let skip = history.cycles.len().saturating_sub(window);
    for cycle in history.cycles.iter().skip(skip) {
        for id in &cycle.item_ids {
            excluded.insert(id.clone());
        }
    }
    // Only count exclusions that belong to this pool; a tiny pool can still
    // cycle safely once its window shrinks below 14.
    let pool_ids: BTreeSet<&str> = pool
        .iter()
        .flat_map(|item| [item.id.as_str(), item.template_id.as_str()])
        .collect();
    excluded.retain(|id| pool_ids.contains(id.as_str()));
    excluded
}

fn grant_for(item: &CatalogItem) -> ShopGrant {
    ShopGrant {
        template_id: item.template_id.clone(),
        item_id: item.id.clone(),
        quantity: 1,
        asset_type: item.template_type().to_string(),
        introduced_version: item.introduced_version.clone(),
    }
}

fn offer_from_item(item: &CatalogItem, section: &str, bundle: bool, price: i64) -> ShopOffer {
    let slug = item
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>();
    let grant = grant_for(item);
    ShopOffer {
        offer_id: format!("Pr_{section}_{slug}"),
        dev_name: format!("ProjectR_{section}_{slug}"),
        title: item.name.clone(),
        description: item.description.clone(),
        section_id: section.to_string(),
        template_ids: vec![item.template_id.clone()],
        items: vec![grant],
        price_vbucks: price,
        currency: item.currency().to_string(),
        bundle,
        set_id: item.set_id.clone(),
        introduced_version: item.introduced_version.clone(),
        asset_type: item.template_type().to_string(),
        vbucks_amount: item.vbucks_amount,
        money_pack_kind: item.money_pack_kind.clone(),
        seasonal_tags: item.seasonal_tags.clone(),
        lego_compatible: true,
    }
}

fn bundle_offer(items: &[&CatalogItem], section: &str, seed: u64) -> Option<ShopOffer> {
    let outfit = items
        .iter()
        .find(|item| item.template_type() == "AthenaCharacter")?;
    if items.len() < 2 {
        return None;
    }
    let set_id = outfit.set_id.clone();
    let grants: Vec<ShopGrant> = items.iter().map(|item| grant_for(item)).collect();
    let template_ids: Vec<String> = grants.iter().map(|g| g.template_id.clone()).collect();
    let suffix = hash64(seed, &outfit.id) % 10_000;
    let title = set_id
        .as_deref()
        .map(|s| s.replace('_', " "))
        .unwrap_or_else(|| outfit.name.clone());
    let price = 2800.max(outfit.price_vbucks + 800);
    Some(ShopOffer {
        offer_id: format!("Pr_Bundle_{}_{suffix:04}", outfit.id),
        dev_name: format!("ProjectR_Bundle_{}_{suffix:04}", outfit.id),
        title: format!("{title} Bundle"),
        description: format!(
            "Complete released {} set ({} items).",
            outfit.name,
            grants.len()
        ),
        section_id: section.to_string(),
        template_ids,
        items: grants,
        price_vbucks: price,
        currency: "VB".to_string(),
        bundle: true,
        set_id,
        introduced_version: outfit.introduced_version.clone(),
        asset_type: "Bundle".to_string(),
        vbucks_amount: None,
        money_pack_kind: None,
        seasonal_tags: Vec::new(),
        lego_compatible: true,
    })
}

fn money_pack_offer(item: &CatalogItem, seed: u64) -> ShopOffer {
    let amount = item
        .vbucks_amount
        .unwrap_or_else(|| item.price_vbucks.max(600));
    let suffix = hash64(seed, &item.id) % 10_000;
    ShopOffer {
        offer_id: format!("Pr_MoneyPack_{}_{suffix:04}", item.id),
        dev_name: format!("ProjectR_MoneyPack_{}", item.id),
        title: item.name.clone(),
        description: item.description.clone(),
        section_id: "BRSpecialFeatured".to_string(),
        template_ids: vec![
            item.template_id.clone(),
            "Currency:MtxPurchased".to_string(),
        ],
        items: vec![
            ShopGrant {
                template_id: "Currency:MtxPurchased".to_string(),
                item_id: "MtxPurchased".to_string(),
                quantity: amount,
                asset_type: "Currency".to_string(),
                introduced_version: item.introduced_version.clone(),
            },
            grant_for(item),
        ],
        price_vbucks: item.price_vbucks.max(amount),
        currency: "VB".to_string(),
        bundle: false,
        set_id: None,
        introduced_version: item.introduced_version.clone(),
        asset_type: "MtxPack".to_string(),
        vbucks_amount: Some(amount),
        money_pack_kind: item.money_pack_kind.clone(),
        seasonal_tags: Vec::new(),
        lego_compatible: true,
    }
}

fn select_least_seen<'a>(
    pool: &[&'a CatalogItem],
    history: &ShopRotationHistory,
    excluded: &BTreeSet<String>,
    count: usize,
    seed: u64,
    already_used: &mut BTreeSet<String>,
) -> Vec<&'a CatalogItem> {
    let last_seen = history.last_seen();
    let mut candidates: Vec<&CatalogItem> = pool
        .iter()
        .copied()
        .filter(|item| {
            !excluded.contains(&item.id)
                && !excluded.contains(&item.template_id)
                && !already_used.contains(&item.id)
                && !already_used.contains(&item.template_id)
        })
        .collect();
    // Longest unseen first; deterministic seeded hash breaks ties.
    candidates.sort_by_key(|item| {
        let unseen = last_seen.get(&item.id).copied().unwrap_or(u64::MAX);
        let recency = u64::MAX - unseen; // smaller = older/never seen
        (recency, hash64(seed, &item.template_id))
    });
    if candidates.len() < count {
        // Pool exhausted after exclusions: fall back to longest-unseen items
        // that are not already in this cycle, so the shop is never empty.
        let mut fallback: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|item| {
                !already_used.contains(&item.id) && !already_used.contains(&item.template_id)
            })
            .collect();
        fallback.sort_by_key(|item| {
            let unseen = last_seen.get(&item.id).copied().unwrap_or(u64::MAX);
            (u64::MAX - unseen, hash64(seed, &item.template_id))
        });
        for item in fallback {
            if candidates
                .iter()
                .all(|existing| existing.template_id != item.template_id)
            {
                candidates.push(item);
            }
            if candidates.len() >= count {
                break;
            }
        }
    }
    let picked: Vec<&CatalogItem> = candidates.into_iter().take(count).collect();
    for item in &picked {
        already_used.insert(item.id.clone());
        already_used.insert(item.template_id.clone());
    }
    picked
}

/// Return the calendar-active seasonal tab tags for `now`.
pub fn active_seasonal_tags(now: DateTime<Utc>) -> Vec<&'static str> {
    let month = now.month();
    let day = now.day();
    let mut tags = Vec::new();
    if month == 10 || (month == 11 && day <= 5) {
        tags.push("Fortnitemares");
    }
    if month == 12 || (month == 1 && day <= 6) {
        tags.push("Winterfest");
    }
    if (6..=8).contains(&month) {
        tags.push("Summer");
    }
    if month == 2 && day <= 28 {
        tags.push("Love & War");
    }
    if month == 5 && day <= 31 {
        tags.push("Star Wars");
    }
    tags
}

fn seasonal_slug(tag: &str) -> String {
    tag.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

/// Non-repeating shop generator with persistent history.
#[derive(Debug, Clone)]
pub struct ProceduralShopEngine {
    pub catalog: MasterCatalog,
    pub history: ShopRotationHistory,
}

impl Default for ProceduralShopEngine {
    fn default() -> Self {
        Self::builtin()
    }
}

impl ProceduralShopEngine {
    pub fn new(catalog: MasterCatalog) -> Self {
        Self {
            catalog,
            history: ShopRotationHistory::default(),
        }
    }

    pub fn with_history(catalog: MasterCatalog, history: ShopRotationHistory) -> Self {
        Self { catalog, history }
    }

    pub fn builtin() -> Self {
        Self::new(MasterCatalog::builtin())
    }

    pub fn history(&self) -> &ShopRotationHistory {
        &self.history
    }

    pub fn history_mut(&mut self) -> &mut ShopRotationHistory {
        &mut self.history
    }

    pub fn set_history(&mut self, history: ShopRotationHistory) {
        self.history = history;
    }

    fn eligible_pool(&self, active_era: &EraEntry, client_version: Version) -> Vec<&CatalogItem> {
        let filter = EraCatalogFilter::new(active_era.clone(), client_version);
        self.catalog
            .items
            .iter()
            .filter(|item| filter.accepts(item))
            .collect()
    }

    /// Alias kept for callers that name the operation by time.
    pub fn generate_shop_at(
        &mut self,
        now: DateTime<Utc>,
        active_era: &EraEntry,
        client_version: Version,
    ) -> ProceduralShop {
        self.generate_shop(now, active_era, client_version)
    }

    /// Generate a shop and record it in rotation history.
    pub fn generate_shop(
        &mut self,
        now: DateTime<Utc>,
        active_era: &EraEntry,
        client_version: Version,
    ) -> ProceduralShop {
        let shop = self.preview_shop(now, active_era, client_version);
        self.record(&shop);
        shop
    }

    /// Generate without mutating history. Repeated calls for the same slot
    /// return identical shop content up to the cycle number.
    pub fn preview_shop(
        &self,
        now: DateTime<Utc>,
        active_era: &EraEntry,
        client_version: Version,
    ) -> ProceduralShop {
        let slot = shop_slot_utc(now);
        let cycle_index = self.history.next_cycle_index();
        let rotation_id = format!("procedural_{}_{cycle_index}", slot.slot_key);
        let seed = hash64(cycle_index, &format!("{}|{}", slot.slot_key, active_era.id));
        let pool = self.eligible_pool(active_era, client_version);
        let mut already_used = BTreeSet::new();

        // Complete released sets/bundles grouped by set_id.
        let mut by_set: BTreeMap<String, Vec<&CatalogItem>> = BTreeMap::new();
        for item in &pool {
            if let Some(set_id) = item.set_id.as_deref().filter(|s| !s.trim().is_empty()) {
                by_set.entry(set_id.to_string()).or_default().push(*item);
            }
        }
        let complete_groups: Vec<Vec<&CatalogItem>> = by_set
            .values()
            .filter(|items| {
                items
                    .iter()
                    .filter(|i| i.template_type() == "AthenaCharacter")
                    .count()
                    == 1
                    && items.iter().any(|i| i.template_type() == "AthenaCharacter")
                    && items.len() >= 3
            })
            .cloned()
            .collect();
        let set_window = exclusion_window(complete_groups.len());
        let all_set_items: Vec<&CatalogItem> = complete_groups.iter().flatten().copied().collect();
        let excluded_set_items =
            ids_excluded_in_last_cycles(&self.history, &all_set_items, set_window);
        let complete_sets: Vec<&CatalogItem> = complete_groups
            .iter()
            .filter(|group| {
                group.iter().all(|item| {
                    !excluded_set_items.contains(&item.id)
                        && !excluded_set_items.contains(&item.template_id)
                })
            })
            .filter_map(|group| {
                group
                    .iter()
                    .copied()
                    .find(|i| i.template_type() == "AthenaCharacter")
            })
            .collect();
        let excluded_sets: BTreeSet<String> = BTreeSet::new();
        let weekly_set_count = 3usize;
        let chosen_sets = select_least_seen(
            &complete_sets,
            &self.history,
            &excluded_sets,
            weekly_set_count,
            seed ^ 0x51,
            &mut already_used,
        );
        let mut weekly_storefront = Vec::new();
        for set_outfit in chosen_sets {
            let set_id = set_outfit.set_id.as_deref().unwrap_or_default();
            if let Some(items) = by_set.get(set_id) {
                if let Some(offer) = bundle_offer(items, "BRWeeklyStorefront", seed) {
                    already_used.insert(set_outfit.id.clone());
                    already_used.insert(set_outfit.template_id.clone());
                    for i in items {
                        already_used.insert(i.id.clone());
                        already_used.insert(i.template_id.clone());
                    }
                    weekly_storefront.push(offer);
                }
            }
        }

        let spotlight_pool: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|item| {
                item.template_type() == "AthenaCharacter"
                    && item
                        .set_id
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .is_empty()
            })
            .collect();
        let spot_window = exclusion_window(spotlight_pool.len());
        let excluded_spots =
            ids_excluded_in_last_cycles(&self.history, &spotlight_pool, spot_window);
        let weekly_spots = select_least_seen(
            &spotlight_pool,
            &self.history,
            &excluded_spots,
            3,
            seed ^ 0x52,
            &mut already_used,
        );
        for item in weekly_spots {
            weekly_storefront.push(offer_from_item(
                item,
                "BRWeeklyStorefront",
                false,
                item.price_vbucks,
            ));
        }

        // Daily: exactly 6 distinct released items (2 outfits, 2 emotes,
        // 1 pickaxe, 1 glider/wrap).
        let not_in_set = |item: &CatalogItem| {
            item.set_id
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        };
        let daily_outfits: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|i| i.template_type() == "AthenaCharacter" && not_in_set(i))
            .collect();
        let emotes: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|i| i.template_type() == "AthenaDance")
            .collect();
        let pickaxes: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|i| i.template_type() == "AthenaPickaxe" && not_in_set(i))
            .collect();
        let gliders_wraps: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|i| {
                (i.template_type() == "AthenaGlider" || i.template_type() == "AthenaItemWrap")
                    && not_in_set(i)
            })
            .collect();

        let pick = |category_pool: &[&CatalogItem],
                    count: usize,
                    salt: u64,
                    used: &mut BTreeSet<String>|
         -> Vec<ShopOffer> {
            let window = exclusion_window(category_pool.len());
            let excluded = ids_excluded_in_last_cycles(&self.history, category_pool, window);
            select_least_seen(
                category_pool,
                &self.history,
                &excluded,
                count,
                seed ^ salt,
                used,
            )
            .into_iter()
            .map(|item| offer_from_item(item, "BRDailyStorefront", false, item.price_vbucks))
            .collect()
        };
        let mut daily_storefront = Vec::new();
        daily_storefront.extend(pick(&daily_outfits, 2, 0xD1, &mut already_used));
        daily_storefront.extend(pick(&emotes, 2, 0xD2, &mut already_used));
        daily_storefront.extend(pick(&pickaxes, 1, 0xD3, &mut already_used));
        daily_storefront.extend(pick(&gliders_wraps, 1, 0xD4, &mut already_used));

        // Money packs converted to V-Bucks, 2–3 per cycle, strict 14-cycle cooldown.
        let money_packs: Vec<&CatalogItem> = pool
            .iter()
            .copied()
            .filter(|i| i.template_type().eq_ignore_ascii_case("MtxPack"))
            .collect();
        let pack_window = MONEY_PACK_COOLDOWN_CYCLES.min(money_packs.len() / 3);
        let mut excluded_packs =
            ids_excluded_in_last_cycles(&self.history, &money_packs, pack_window);
        // Hard 14-cycle cooldown even if the pool is small.
        let hard_skip = self
            .history
            .cycles
            .len()
            .saturating_sub(MONEY_PACK_COOLDOWN_CYCLES);
        let pack_ids: BTreeSet<&str> = money_packs
            .iter()
            .flat_map(|i| [i.id.as_str(), i.template_id.as_str()])
            .collect();
        for cycle in self.history.cycles.iter().skip(hard_skip) {
            for id in &cycle.item_ids {
                if pack_ids.contains(id.as_str()) {
                    excluded_packs.insert(id.clone());
                }
            }
        }
        let pack_count = if cycle_index.is_multiple_of(2) { 2 } else { 3 };
        let chosen_packs = select_least_seen(
            &money_packs,
            &self.history,
            &excluded_packs,
            pack_count.min(money_packs.len()),
            seed ^ 0xA5,
            &mut already_used,
        );
        let special_featured: Vec<ShopOffer> = chosen_packs
            .into_iter()
            .map(|item| money_pack_offer(item, seed))
            .collect();

        // Seasonal tabs triggered by calendar dates and already filtered to
        // <= active_era.final_version and client.version via `pool`.
        let mut seasonal_tabs = Vec::new();
        for tag in active_seasonal_tags(now) {
            let tagged: Vec<&CatalogItem> = pool
                .iter()
                .copied()
                .filter(|item| item.has_seasonal_tag(tag))
                .collect();
            if tagged.is_empty() {
                continue;
            }
            let mut seasonal_used = BTreeSet::new();
            let window = exclusion_window(tagged.len());
            let excluded = ids_excluded_in_last_cycles(&self.history, &tagged, window);
            let picks = select_least_seen(
                &tagged,
                &self.history,
                &excluded,
                3.min(tagged.len()),
                seed ^ hash64(1, tag),
                &mut seasonal_used,
            );
            let tab_id = format!("BRSeasonal_{}", seasonal_slug(tag));
            let offers: Vec<ShopOffer> = picks
                .into_iter()
                .enumerate()
                .map(|(idx, item)| {
                    let mut o = offer_from_item(item, &tab_id, false, item.price_vbucks);
                    o.offer_id = format!("{}_{idx}", o.offer_id);
                    o
                })
                .collect();
            seasonal_tabs.push(SeasonalTab {
                tab_id,
                name: tag.to_string(),
                tag: tag.to_string(),
                offers,
            });
        }

        let total = weekly_storefront.len()
            + daily_storefront.len()
            + special_featured.len()
            + seasonal_tabs.iter().map(|t| t.offers.len()).sum::<usize>();
        let core_offer_count =
            weekly_storefront.len() + daily_storefront.len() + special_featured.len();
        ProceduralShop {
            rotation_id,
            slot_key: slot.slot_key.clone(),
            generated_at: now,
            opens_at_utc: slot.opens_at_utc,
            expires_at: slot.expires_at_utc,
            expiration: slot.expires_at_utc,
            active_era_id: active_era.id.clone(),
            active_era_final_version: active_era.final_build.clone(),
            client_version: client_version.as_label(),
            cycle_index,
            weekly_storefront,
            daily_storefront,
            special_featured,
            seasonal_tabs,
            curator_summary: format!(
                "Procedural shop {} · era {} ({}) · client {} · {} offers · {} items",
                slot.slot_key,
                active_era.id,
                active_era.final_build,
                client_version.as_label(),
                core_offer_count,
                total
            ),
        }
    }

    fn record(&mut self, shop: &ProceduralShop) {
        let item_ids: Vec<String> = shop.all_offer_item_ids().into_iter().collect();
        let offer_ids: Vec<String> = shop.all_offer_ids().into_iter().collect();
        self.history.cycles.push(ShopHistoryCycle {
            cycle_index: shop.cycle_index,
            slot_key: shop.slot_key.clone(),
            rotation_id: shop.rotation_id.clone(),
            generated_at: shop.generated_at,
            expires_at: shop.expires_at,
            item_ids,
            offer_ids,
        });
        // Keep enough archived cycles for auditing while pruning old history.
        let keep = SHOP_HISTORY_MAX_CYCLES * 4;
        self.history.prune(keep);
    }
}

fn storefront_offer_json(offer: &ShopOffer, tab_id: &str, priority: usize) -> Value {
    let items: Vec<Value> = offer
        .items
        .iter()
        .map(|grant| {
            json!({
                "itemType": grant.template_id,
                "itemId": grant.item_id,
                "quantity": grant.quantity
            })
        })
        .collect();
    let count = items.len();
    json!({
        "offerId": offer.offer_id,
        "devName": offer.dev_name,
        "offerType": "Static",
        "fulfillmentIds": [],
        "dailyLimit": -1,
        "weeklyLimit": -1,
        "monthlyLimit": 0,
        "categories": [],
        "prices": [{
            "currencyType": offer.currency,
            "price": offer.price_vbucks,
            "saleExpiration": "2099-12-31T23:59:59.999Z"
        }],
        "bannerText": offer.title,
        "tileSize": if offer.bundle { "Size_2_x_1" } else { "Size_1_x_1" },
        "quantityLimit": 0,
        "attributes": {
            "maxQuantity": 1,
            "tabId": tab_id,
            "sectionId": tab_id,
            "bundle": offer.bundle,
            "setId": offer.set_id,
            "introducedVersion": offer.introduced_version,
            "assetType": offer.asset_type,
            "vbucksAmount": offer.vbucks_amount,
            "moneyPackKind": offer.money_pack_kind,
            "seasonalTags": offer.seasonal_tags,
            "legoCompatible": offer.lego_compatible,
            "title": offer.title,
            "description": offer.description
        },
        "meta": {},
        "metaInfo": [],
        "displayPriority": priority,
        "sortPriority": priority,
        "groupPriority": 0,
        "items": items.clone(),
        "itemGrants": items,
        "itemCount": count,
        "item_count": count,
        "gifted": false,
        "refundable": false
    })
}

fn tab_json(tab_id: &str, name: &str, offers: &[ShopOffer]) -> Value {
    let offer_entries: Vec<Value> = offers
        .iter()
        .enumerate()
        .map(|(idx, offer)| storefront_offer_json(offer, tab_id, idx))
        .collect();
    let group = json!({
        "catalogGroupName": name,
        "catalogGroupPriority": 0,
        "offers": offer_entries.clone()
    });
    json!({
        "name": tab_id,
        "sectionId": tab_id,
        "tabName": name,
        "catalogGroups": [group],
        "catalogEntries": offer_entries.clone(),
        "offers": offer_entries
    })
}

/// Serialize a procedural shop to Fortnite `/storefront/v2/catalog` shape.
pub fn build_storefront_json(shop: &ProceduralShop) -> Value {
    let mut storefronts = vec![
        tab_json("BRWeeklyStorefront", "Featured", &shop.weekly_storefront),
        tab_json("BRDailyStorefront", "Daily", &shop.daily_storefront),
        tab_json(
            "BRSpecialFeatured",
            "Special Offers",
            &shop.special_featured,
        ),
    ];
    for tab in &shop.seasonal_tabs {
        if !tab.offers.is_empty() {
            storefronts.push(tab_json(&tab.tab_id, &tab.name, &tab.offers));
        }
    }
    json!({
        "storefronts": storefronts,
        "rotationId": shop.rotation_id,
        "slotKey": shop.slot_key,
        "generatedAt": shop.generated_at,
        "expiration": shop.expiration.to_rfc3339(),
        "expiresAt": shop.expires_at.to_rfc3339(),
        "buildVersion": shop.client_version,
        "activeEra": shop.active_era_id,
        "activeEraFinalVersion": shop.active_era_final_version
    })
}

/// Re-validate an already generated shop for a new client build. Any grant
/// above `client_version`, unsupported asset type, or unreleased item is
/// removed; incompatible/empty slots are deterministically substituted with
/// valid released items `<= client.version`.
pub fn filter_shop_for_client(
    shop: &ProceduralShop,
    active_era: &EraEntry,
    client_version: Version,
    catalog: &MasterCatalog,
) -> ProceduralShop {
    let filter = EraCatalogFilter::new(active_era.clone(), client_version);
    let mut out = shop.clone();
    let mut used = BTreeSet::new();
    let audit = ReleaseAuditFilter::new();

    let filter_offers = |offers: &mut Vec<ShopOffer>,
                         section: &str,
                         kind_hint: &str,
                         used: &mut BTreeSet<String>| {
        for offer in offers.iter_mut() {
            offer.items.retain(|grant| {
                catalog
                    .items
                    .iter()
                    .find(|i| i.template_id == grant.template_id && i.id == grant.item_id)
                    .map(|i| audit.accepts(i) && filter.accepts(i))
                    .unwrap_or(false)
            });
            offer.template_ids = offer.items.iter().map(|g| g.template_id.clone()).collect();
            for grant in &offer.items {
                used.insert(grant.item_id.clone());
                used.insert(grant.template_id.clone());
            }
        }
        offers.retain(|offer| !offer.items.is_empty());
        // Fill missing slots if any were stripped.
        let wanted: usize = match kind_hint {
            "daily" => 6,
            "money" => 2,
            _ => 3,
        };
        if kind_hint == "money" {
            return;
        }
        let mut missing = wanted.saturating_sub(offers.len());
        while missing > 0 {
            let slot = match kind_hint {
                "daily" => match offers.len() {
                    0 | 1 => "outfit",
                    2 | 3 => "emote",
                    4 => "pickaxe",
                    _ => "glider_or_wrap",
                },
                _ => "outfit",
            };
            let used_list: Vec<String> = used.iter().cloned().collect();
            let Some(item) =
                filter.substitute_slot(slot, &catalog.items, &used_list, missing as u64)
            else {
                break;
            };
            used.insert(item.id.clone());
            used.insert(item.template_id.clone());
            offers.push(offer_from_item(
                item,
                section,
                kind_hint != "daily",
                item.price_vbucks,
            ));
            missing -= 1;
        }
    };

    filter_offers(
        &mut out.weekly_storefront,
        "BRWeeklyStorefront",
        "weekly",
        &mut used,
    );
    filter_offers(
        &mut out.daily_storefront,
        "BRDailyStorefront",
        "daily",
        &mut used,
    );
    filter_offers(
        &mut out.special_featured,
        "BRSpecialFeatured",
        "money",
        &mut used,
    );
    for tab in out.seasonal_tabs.iter_mut() {
        for offer in tab.offers.iter_mut() {
            offer.items.retain(|grant| {
                catalog
                    .items
                    .iter()
                    .find(|i| i.template_id == grant.template_id && i.id == grant.item_id)
                    .map(|i| audit.accepts(i) && filter.accepts(i))
                    .unwrap_or(false)
            });
            offer.template_ids = offer.items.iter().map(|g| g.template_id.clone()).collect();
        }
        tab.offers.retain(|offer| !offer.items.is_empty());
    }
    out.seasonal_tabs.retain(|tab| !tab.offers.is_empty());
    out.client_version = client_version.as_label();
    out.active_era_id = active_era.id.clone();
    out.active_era_final_version = active_era.final_build.clone();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::eras::EraVersionTable;

    fn era(id: &str) -> EraEntry {
        EraVersionTable::canonical().lookup(id).unwrap()
    }

    #[test]
    fn slot_resets_exactly_at_0100_utc_and_pregenerates_5s_before() {
        let before = Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 59).unwrap();
        let slot = shop_slot_utc(before);
        assert_eq!(
            slot.expires_at_utc,
            Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap()
        );
        assert_eq!(slot.slot_key, "2026-12-23");

        let pre = Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 55).unwrap();
        assert!(pregeneration_window_open(pre));
        assert!(!pregeneration_window_open(
            Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 54).unwrap()
        ));
        let after = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();
        let new_slot = shop_slot_utc(after);
        assert_eq!(new_slot.slot_key, "2026-12-24");
        assert_eq!(
            new_slot.opens_at_utc,
            Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap()
        );
        assert_eq!(
            new_slot.expires_at_utc,
            Utc.with_ymd_and_hms(2026, 12, 25, 1, 0, 0).unwrap()
        );
    }

    #[test]
    fn sections_have_required_counts_and_money_pack_vbucks_ranges() {
        let mut engine = ProceduralShopEngine::builtin();
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();
        let shop = engine.generate_shop(now, &era("InfiniteS1"), Version::new(44, 10));
        // Weekly 3 complete sets + 3 spotlight outfits = 6 offers.
        assert_eq!(shop.weekly_storefront.len(), 6);
        assert_eq!(
            shop.weekly_storefront.iter().filter(|o| o.bundle).count(),
            3
        );
        assert_eq!(shop.daily_storefront.len(), 6);
        assert!((2..=3).contains(&shop.special_featured.len()));
        let kinds: BTreeSet<&str> = shop
            .daily_storefront
            .iter()
            .map(|o| o.asset_type.as_str())
            .collect();
        assert!(kinds.contains("AthenaCharacter"));
        assert!(kinds.contains("AthenaDance"));
        assert!(kinds.contains("AthenaPickaxe"));
        assert!(kinds.contains("AthenaGlider") || kinds.contains("AthenaItemWrap"));
        for pack in &shop.special_featured {
            let amount = pack.vbucks_amount.unwrap();
            let kind = pack.money_pack_kind.as_deref().unwrap();
            match kind {
                "starter" => assert_eq!(amount, 600),
                "quest" => assert_eq!(amount, 1200),
                "legends" => assert!((2000..=2800).contains(&amount)),
                "stw_founder" => assert!((1500..=5000).contains(&amount)),
                other => panic!("unexpected kind {other}"),
            }
            assert_eq!(pack.currency, "VB");
        }
        // December triggers Winterfest.
        assert!(shop
            .seasonal_tabs
            .iter()
            .any(|t| t.tag == "Winterfest" && !t.offers.is_empty()));
    }

    #[test]
    fn fourteen_consecutive_cycles_are_distinct_without_back_to_back_repeats() {
        let mut engine = ProceduralShopEngine::builtin();
        let active = era("InfiniteS1");
        let client = Version::new(44, 10);
        let start = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();
        let mut signatures = Vec::new();
        let mut previous_offers = BTreeSet::new();
        for day in 0..14 {
            let now = start + Duration::days(day);
            let shop = engine.generate_shop(now, &active, client);
            let offers: Vec<String> = shop.all_offer_ids().into_iter().collect();
            let signature = offers.join("|");
            assert!(
                !signatures.contains(&signature),
                "cycle {day} repeated an earlier shop"
            );
            signatures.push(signature);
            let offer_set: BTreeSet<String> = offers.iter().cloned().collect();
            assert!(
                previous_offers.is_disjoint(&offer_set),
                "cycle {day} repeated previous cycle offers"
            );
            previous_offers = offer_set;
        }
        assert_eq!(engine.history.cycles.len(), 14);
    }

    #[test]
    fn old_era_shop_never_exceeds_era_or_client_ceiling() {
        let mut engine = ProceduralShopEngine::builtin();
        let active = era("Ch2S2");
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();
        let shop = engine.generate_shop(now, &active, Version::new(44, 10));
        let catalog = engine.catalog.clone();
        for offer in shop
            .weekly_storefront
            .iter()
            .chain(shop.daily_storefront.iter())
            .chain(shop.special_featured.iter())
            .chain(shop.seasonal_tabs.iter().flat_map(|t| t.offers.iter()))
        {
            for grant in &offer.items {
                if grant.asset_type == "Currency" || grant.asset_type == "MtxPack" {
                    continue;
                }
                let item = catalog
                    .items
                    .iter()
                    .find(|i| i.template_id == grant.template_id)
                    .expect("shop item exists in catalog");
                assert!(
                    item.version().unwrap() <= Version::new(12, 61),
                    "{} leaked past Ch2S2",
                    item.template_id
                );
            }
        }
    }

    #[test]
    fn seasonal_tabs_follow_calendar() {
        assert!(
            active_seasonal_tags(Utc.with_ymd_and_hms(2026, 10, 20, 1, 0, 0).unwrap())
                .contains(&"Fortnitemares")
        );
        assert!(
            !active_seasonal_tags(Utc.with_ymd_and_hms(2026, 3, 20, 1, 0, 0).unwrap())
                .contains(&"Fortnitemares")
        );
        assert!(
            active_seasonal_tags(Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap())
                .contains(&"Winterfest")
        );
    }
}
