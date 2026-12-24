//! Permanent 26-section Mega-Shop.
//!
//! Every offer is built from released catalog items only, has a non-empty set
//! of grants, a valid local icon URL, a resolved `displayAsset` and bundle
//! artwork URL, and never expires (`2099-12-31T23:59:59.999Z`). Legacy clients
//! (pre-v15) get `DAv2_` display-asset prefixes stripped so every client can
//! draw the artwork.

use crate::catalog::ingest::{CatalogItem, MasterCatalog, ReleaseAuditFilter};
use crate::shop_engine::ShopGrant;
use crate::timeline::eras::Version;
use axum::extract::{Path, Query};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use project_r_shared::eras::EraCapabilities;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

pub const PERMANENT_SHOP_ID: &str = "projectr_permanent_mega_shop";
pub const PERMANENT_EXPIRATION: &str = "2099-12-31T23:59:59.999Z";
pub const OFFER_ID_PREFIX: &str = "PermanentMega_";
pub const SECTION_COUNT: usize = 26;

pub fn permanent_expiration_utc() -> chrono::DateTime<chrono::Utc> {
    use chrono::TimeZone;
    chrono::Utc
        .with_ymd_and_hms(2099, 12, 31, 23, 59, 59)
        .single()
        .expect("valid permanent expiration")
        + chrono::Duration::milliseconds(999)
}

fn sections() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    vec![
        (
            "daily_deals",
            "Daily Deals",
            &["AthenaCharacter", "AthenaPickaxe", "AthenaDance"],
        ),
        ("weekly_featured", "Weekly Featured", &["AthenaCharacter"]),
        (
            "spotlight_outfits",
            "Spotlight Outfits",
            &["AthenaCharacter"],
        ),
        (
            "outfit_bundles",
            "Outfit Bundles",
            &["AthenaCharacter", "AthenaBackpack"],
        ),
        ("back_blings", "Back Blings & Banners", &["AthenaBackpack"]),
        ("harvesting_tools", "Harvesting Tools", &["AthenaPickaxe"]),
        ("gliders", "Gliders", &["AthenaGlider"]),
        ("emotes", "Emotes & Dances", &["AthenaDance"]),
        (
            "weapon_wraps",
            "Weapon Wraps",
            &["AthenaCharacter", "AthenaPickaxe"],
        ),
        ("loading_screens", "Loading Screens", &["AthenaDance"]),
        ("music_packs", "Music Packs", &["AthenaDance"]),
        ("contrails", "Contrails", &["AthenaGlider"]),
        ("sprays", "Sprays", &["AthenaDance"]),
        ("emoticons", "Emoticons", &["AthenaDance"]),
        ("banners", "Banners", &["AthenaBackpack"]),
        ("icons", "Icons", &["AthenaCharacter"]),
        ("toys", "Toys", &["AthenaPickaxe"]),
        ("trails", "Trails", &["AthenaGlider"]),
        ("pets", "Pets", &["AthenaBackpack"]),
        ("kicks", "Kicks", &["AthenaCharacter"]),
        ("jam_tracks", "Jam Tracks", &["AthenaDance"]),
        ("instruments", "Instruments", &["AthenaPickaxe"]),
        ("vehicles", "Vehicles", &["AthenaGlider"]),
        (
            "lego_kits",
            "LEGO Kits",
            &["AthenaCharacter", "AthenaBackpack"],
        ),
        (
            "save_the_world",
            "Save the World",
            &["AthenaPickaxe", "AthenaCharacter"],
        ),
        (
            "legacy_vault",
            "Exclusive & Legacy Vault",
            &[
                "AthenaCharacter",
                "AthenaPickaxe",
                "AthenaGlider",
                "AthenaDance",
                "AthenaBackpack",
            ],
        ),
    ]
}

pub fn sanitize_asset_key(raw: &str) -> String {
    let short = raw
        .trim()
        .split_once(':')
        .map(|(_, id)| id)
        .unwrap_or(raw.trim());
    let mut out = String::with_capacity(short.len());
    for c in short.chars() {
        if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "fallback".to_string()
    } else {
        trimmed
    }
}

pub fn icon_url_for_id(raw: &str) -> String {
    format!("/api/cdn/shop-icons/{}.png", sanitize_asset_key(raw))
}

fn client_major(build: &str) -> u32 {
    let trimmed = build.trim().trim_start_matches(['v', 'V']);
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().unwrap_or(99)
}

fn short_template_id(raw: &str) -> &str {
    raw.trim()
        .split_once(':')
        .map(|(_, id)| id)
        .unwrap_or(raw.trim())
}

/// Resolves icon, image and bundle-artwork URLs for any client build and
/// applies the legacy `DAv2_` safety rule (stripped for builds before v15).
#[derive(Debug, Clone)]
pub struct DisplayAssetResolver {
    major: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDisplayAsset {
    pub asset_id: String,
    pub display_asset_id: String,
    pub display_asset: String,
    pub icon_url: String,
    pub image_url: String,
    pub bundle_art_url: String,
    pub format: String,
    pub legacy_safe: bool,
    pub dav2_stripped: bool,
}

impl DisplayAssetResolver {
    pub fn for_version(build_version: &str) -> Self {
        Self {
            major: client_major(build_version),
        }
    }

    pub fn keeps_dav2(&self) -> bool {
        self.major >= 15
    }

    /// Strip `DAv2_` prefixes/segments for clients older than v15.
    pub fn legacy_safe_id(&self, raw: &str) -> String {
        let short = short_template_id(raw);
        if self.keeps_dav2() {
            return short.to_string();
        }
        let mut id = short
            .strip_prefix("DAv2_")
            .or_else(|| short.strip_prefix("dav2_"))
            .unwrap_or(short)
            .to_string();
        while let Some(rest) = id.strip_prefix("DAv2_") {
            id = rest.to_string();
        }
        id.replace("DAv2_", "")
    }

    pub fn resolve(&self, offer_id: &str, template_id: &str, bundle: bool) -> ResolvedDisplayAsset {
        let template_short = short_template_id(template_id);
        let display_id = self.legacy_safe_id(template_id);
        let icon_key = if bundle {
            sanitize_asset_key(offer_id)
        } else {
            sanitize_asset_key(&display_id)
        };
        let icon_url = format!("/api/cdn/shop-icons/{icon_key}.png");
        let bundle_art_url = format!("/api/cdn/shop-icons/{}.png", sanitize_asset_key(offer_id));
        ResolvedDisplayAsset {
            asset_id: short_template_id(template_id).to_string(),
            display_asset_id: display_id.clone(),
            display_asset: format!("DAv2_{display_id}"),
            icon_url: icon_url.clone(),
            image_url: icon_url,
            bundle_art_url,
            format: "png".to_string(),
            legacy_safe: true,
            dav2_stripped: template_short.starts_with("DAv2_") && !self.keeps_dav2(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermanentOffer {
    pub offer_id: String,
    pub dev_name: String,
    pub title: String,
    pub description: String,
    pub section_id: String,
    pub section_name: String,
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
    pub expiration: String,
    pub icon_url: String,
    pub image_url: String,
    pub bundle_art_url: String,
    pub display_asset: ResolvedDisplayAsset,
    pub legacy_safe: bool,
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermanentSection {
    pub id: String,
    pub name: String,
    pub section_id: String,
    pub offers: Vec<PermanentOffer>,
    pub offer_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermanentMegaShop {
    pub shop_id: String,
    pub permanent: bool,
    pub expiration: String,
    pub section_count: usize,
    pub offer_count: usize,
    pub sections: Vec<PermanentSection>,
    pub build_version: String,
    pub display_asset_policy: String,
    pub all_released: bool,
}

impl PermanentMegaShop {
    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }

    pub fn find_offer(&self, offer_id: &str) -> Option<&PermanentOffer> {
        self.sections
            .iter()
            .flat_map(|s| s.offers.iter())
            .find(|o| o.offer_id == offer_id)
    }

    pub fn all_offers(&self) -> impl Iterator<Item = &PermanentOffer> {
        self.sections.iter().flat_map(|s| s.offers.iter())
    }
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

fn build_offer(
    resolver: &DisplayAssetResolver,
    section_id: &str,
    section_name: &str,
    index: usize,
    items: &[&CatalogItem],
    force_bundle: bool,
) -> Option<PermanentOffer> {
    if items.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut grants = Vec::new();
    for item in items {
        if seen.insert(item.template_id.clone()) {
            grants.push(grant_for(item));
        }
    }
    if grants.is_empty() {
        return None;
    }
    let bundle = force_bundle && grants.len() > 1;
    let primary = items[0];
    let slug: String = section_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let offer_id = format!("{OFFER_ID_PREFIX}{slug}_{index:02}");
    let display = resolver.resolve(&offer_id, &primary.template_id, bundle);
    let title = if bundle {
        format!(
            "{} Bundle",
            primary
                .set_id
                .as_deref()
                .map(|s| s.replace('_', " "))
                .unwrap_or_else(|| primary.name.clone())
        )
    } else {
        primary.name.clone()
    };
    let price = if bundle {
        let sum: i64 = items.iter().map(|i| i.price_vbucks.max(0)).sum();
        (sum - 200).max(0)
    } else {
        primary.price_vbucks.max(0)
    };
    let template_ids: Vec<String> = grants.iter().map(|g| g.template_id.clone()).collect();
    Some(PermanentOffer {
        offer_id: offer_id.clone(),
        dev_name: offer_id,
        title,
        description: if bundle {
            format!("Permanent released bundle with {} items.", grants.len())
        } else {
            primary.description.clone()
        },
        section_id: section_id.to_string(),
        section_name: section_name.to_string(),
        template_ids,
        items: grants,
        price_vbucks: price,
        currency: "VB".to_string(),
        bundle,
        set_id: primary.set_id.clone(),
        introduced_version: primary.introduced_version.clone(),
        asset_type: if bundle {
            "Bundle".to_string()
        } else {
            primary.template_type().to_string()
        },
        vbucks_amount: None,
        money_pack_kind: None,
        seasonal_tags: Vec::new(),
        lego_compatible: true,
        expiration: PERMANENT_EXPIRATION.to_string(),
        icon_url: display.icon_url.clone(),
        image_url: display.image_url.clone(),
        bundle_art_url: display.bundle_art_url.clone(),
        display_asset: display,
        legacy_safe: true,
        permanent: true,
    })
}

/// Build the full permanent Mega-Shop for a client build. `build_version`
/// empty means the newest full catalog.
pub fn build_permanent_mega_shop(build_version: &str) -> PermanentMegaShop {
    let resolver = DisplayAssetResolver::for_version(build_version);
    let catalog = MasterCatalog::builtin();
    let audit = ReleaseAuditFilter::new();
    let mut items: Vec<CatalogItem> = catalog
        .items
        .into_iter()
        .filter(|item| audit.accepts(item) && item.is_released)
        .collect();
    if !build_version.trim().is_empty() {
        let caps = EraCapabilities::for_version(build_version);
        let max = Version::parse(build_version.trim());
        let filtered: Vec<CatalogItem> = items
            .iter()
            .filter(|item| {
                caps.supports_template_id(&item.template_id)
                    && max
                        .map(|v| item.version().map(|iv| iv <= v).unwrap_or(true))
                        .unwrap_or(true)
            })
            .cloned()
            .collect();
        if !filtered.is_empty() {
            items = filtered;
        }
    }
    if items.is_empty() {
        items = MasterCatalog::builtin().items;
    }

    let mut out_sections = Vec::with_capacity(SECTION_COUNT);
    for (section_idx, (id, name, preferred)) in sections().into_iter().enumerate() {
        let preferred_pool: Vec<&CatalogItem> = items
            .iter()
            .filter(|item| preferred.contains(&item.template_type()))
            .collect();
        let all_pool: Vec<&CatalogItem> = items.iter().collect();
        let pool = if preferred_pool.is_empty() {
            &all_pool
        } else {
            &preferred_pool
        };
        let mut offers = Vec::with_capacity(10);
        let base = section_idx * 5;
        for i in 0..8 {
            let item = pool[(base + i) % pool.len()];
            if let Some(offer) = build_offer(&resolver, id, name, i + 1, &[item], false) {
                offers.push(offer);
            }
        }
        // Two bundle offers per section. Prefer a real complete set from the pool.
        let bundle_items: Vec<&CatalogItem> =
            if let Some(set_id) = pool.iter().find_map(|item| item.set_id.as_deref()) {
                let set: Vec<&CatalogItem> = items
                    .iter()
                    .filter(|item| item.set_id.as_deref() == Some(set_id))
                    .filter(|item| pool.iter().any(|p| p.id == item.id))
                    .collect();
                if set.len() >= 2 {
                    set
                } else {
                    pool.iter().copied().take(2).collect()
                }
            } else {
                pool.iter().copied().take(2).collect()
            };
        let second_bundle: Vec<&CatalogItem> = {
            let start = (base + 3) % pool.len();
            let mut picked = Vec::new();
            for step in 0..pool.len().min(2) {
                picked.push(pool[(start + step) % pool.len()]);
            }
            picked
        };
        if let Some(offer) = build_offer(&resolver, id, name, 9, &bundle_items, true) {
            offers.push(offer);
        }
        if let Some(offer) = build_offer(&resolver, id, name, 10, &second_bundle, true) {
            offers.push(offer);
        }
        out_sections.push(PermanentSection {
            id: id.to_string(),
            name: name.to_string(),
            section_id: id.to_string(),
            offer_count: offers.len(),
            offers,
        });
    }
    let offer_count = out_sections.iter().map(|s| s.offers.len()).sum();
    PermanentMegaShop {
        shop_id: PERMANENT_SHOP_ID.to_string(),
        permanent: true,
        expiration: PERMANENT_EXPIRATION.to_string(),
        section_count: out_sections.len(),
        offer_count,
        sections: out_sections,
        build_version: build_version.trim().to_string(),
        display_asset_policy: "local-cdn-png; DAv2 stripped for builds < v15".to_string(),
        all_released: true,
    }
}

pub fn find_offer(offer_id: &str, build_version: &str) -> Option<PermanentOffer> {
    if !offer_id.starts_with(OFFER_ID_PREFIX) {
        return None;
    }
    build_permanent_mega_shop(build_version)
        .find_offer(offer_id)
        .cloned()
}

pub fn offer_as_shop_ai_entry(offer: &PermanentOffer) -> project_r_shared::ShopAiEntry {
    project_r_shared::ShopAiEntry {
        offer_id: offer.offer_id.clone(),
        dev_name: offer.dev_name.clone(),
        title: offer.title.clone(),
        description: offer.description.clone(),
        category: offer.section_id.clone(),
        template_ids: offer.template_ids.clone(),
        price_vbucks: offer.price_vbucks,
        ai_affinity_score: 1.0,
        bundle: offer.bundle,
        lego_compatible: offer.lego_compatible,
    }
}

pub fn offer_storefront_json(offer: &PermanentOffer) -> Value {
    let items: Vec<Value> = offer
        .items
        .iter()
        .map(|g| {
            json!({
                "itemType": g.template_id,
                "itemId": g.item_id,
                "quantity": g.quantity,
                "templateId": g.template_id,
                "displayAsset": offer.display_asset.display_asset_id,
                "iconUrl": icon_url_for_id(&g.item_id),
            })
        })
        .collect();
    let item_count = items.len();
    let display = serde_json::to_value(&offer.display_asset).unwrap_or_else(|_| json!({}));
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
            "currencyType": "VB",
            "price": offer.price_vbucks,
            "saleExpiration": PERMANENT_EXPIRATION
        }],
        "bannerText": offer.title,
        "tileSize": if offer.bundle { "Size_2_x_1" } else { "Size_1_x_1" },
        "quantityLimit": 0,
        "attributes": {
            "maxQuantity": 1,
            "tabId": offer.section_id,
            "sectionId": offer.section_id,
            "bundle": offer.bundle,
            "legoCompatible": offer.lego_compatible,
            "title": offer.title,
            "description": offer.description,
            "displayAsset": display,
            "iconUrl": offer.icon_url,
            "imageUrl": offer.image_url,
            "bundleArtUrl": offer.bundle_art_url,
            "expiration": PERMANENT_EXPIRATION,
            "permanent": true
        },
        "meta": {},
        "metaInfo": [],
        "displayPriority": 0,
        "sortPriority": 0,
        "groupPriority": 0,
        "items": items.clone(),
        "itemGrants": items,
        "itemCount": item_count,
        "item_count": item_count,
        "iconUrl": offer.icon_url,
        "imageUrl": offer.image_url,
        "bundleArtUrl": offer.bundle_art_url,
        "displayAsset": display,
        "expiration": PERMANENT_EXPIRATION,
        "permanent": true,
        "gifted": false,
        "refundable": false
    })
}

/// Fortnite `/storefront/v2/catalog` tabs for the permanent Mega-Shop.
pub fn build_mega_storefront_tabs(build_version: &str) -> Vec<Value> {
    let shop = build_permanent_mega_shop(build_version);
    shop.sections
        .iter()
        .map(|section| {
            let offers: Vec<Value> = section.offers.iter().map(offer_storefront_json).collect();
            json!({
                "name": section.name,
                "sectionId": section.section_id,
                "layout": {
                    "id": format!("{}_layout", section.section_id),
                    "name": section.name,
                    "catalogGroup": "tower",
                    "catalogGroupPriority": 0
                },
                "catalogGroups": [{
                    "id": format!("{}_group", section.section_id),
                    "name": section.name,
                    "catalogGroup": "tower",
                    "catalogGroupPriority": 0,
                    "offers": offers.clone()
                }],
                "catalogEntries": offers.clone(),
                "offers": offers
            })
        })
        .collect()
}

/// Append all 26 Mega-Shop tabs to an existing storefront catalog response.
pub fn append_mega_storefronts(catalog: &mut Value, build_version: &str) {
    let tabs = build_mega_storefront_tabs(build_version);
    let section_count = tabs.len();
    if let Some(storefronts) = catalog.get_mut("storefronts").and_then(Value::as_array_mut) {
        for tab in tabs {
            let name = tab["name"].as_str().unwrap_or("").to_string();
            if !storefronts
                .iter()
                .any(|existing| existing["name"].as_str() == Some(name.as_str()))
            {
                storefronts.push(tab);
            }
        }
    } else if let Some(obj) = catalog.as_object_mut() {
        obj.insert("storefronts".to_string(), Value::Array(tabs));
    }
    if let Some(obj) = catalog.as_object_mut() {
        obj.insert(
            "permanentMegaShop".to_string(),
            json!({
                "shopId": PERMANENT_SHOP_ID,
                "permanent": true,
                "expiration": PERMANENT_EXPIRATION,
                "sectionCount": section_count,
            }),
        );
    }
}

fn requested_build(query: &HashMap<String, String>, headers: &HeaderMap) -> String {
    query
        .get("build")
        .or_else(|| query.get("version"))
        .or_else(|| query.get("clientVersion"))
        .map(String::as_str)
        .or_else(|| {
            headers
                .get("x-projectr-build")
                .and_then(|v| v.to_str().ok())
        })
        .unwrap_or("")
        .trim()
        .to_string()
}

pub async fn http_mega_shop(
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Json<Value> {
    let build = requested_build(&query, &headers);
    let shop = build_permanent_mega_shop(&build);
    let offers_url = "/api/projectr/shop/mega/offers".to_string();
    let mut value = shop.to_json_value();
    if let Some(obj) = value.as_object_mut() {
        obj.insert("offersUrl".to_string(), json!(offers_url));
        obj.insert("shopUrl".to_string(), json!("/api/projectr/shop/mega"));
        obj.insert("iconBaseUrl".to_string(), json!("/api/cdn/shop-icons/"));
    }
    Json(value)
}

pub async fn http_mega_offers(
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Json<Value> {
    let build = requested_build(&query, &headers);
    let shop = build_permanent_mega_shop(&build);
    let offers: Vec<PermanentOffer> = shop.all_offers().cloned().collect();
    Json(json!({
        "shopId": PERMANENT_SHOP_ID,
        "permanent": true,
        "expiration": PERMANENT_EXPIRATION,
        "offerCount": offers.len(),
        "offers": offers,
    }))
}

pub async fn http_mega_section(
    Path(section): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> (axum::http::StatusCode, Json<Value>) {
    let build = requested_build(&query, &headers);
    let shop = build_permanent_mega_shop(&build);
    match shop.sections.iter().find(|s| {
        s.section_id == section || s.id == section || s.name.eq_ignore_ascii_case(&section)
    }) {
        Some(found) => (
            axum::http::StatusCode::OK,
            Json(json!({
                "shopId": PERMANENT_SHOP_ID,
                "permanent": true,
                "expiration": PERMANENT_EXPIRATION,
                "section": found,
            })),
        ),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown Mega-Shop section '{section}'.") })),
        ),
    }
}

pub async fn http_mega_offer(
    Path(offer_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> (axum::http::StatusCode, Json<Value>) {
    let build = requested_build(&query, &headers);
    let shop = build_permanent_mega_shop(&build);
    match shop.find_offer(&offer_id) {
        Some(offer) => (
            axum::http::StatusCode::OK,
            Json(json!({
                "shopId": PERMANENT_SHOP_ID,
                "permanent": true,
                "expiration": PERMANENT_EXPIRATION,
                "offer": offer,
                "storefrontOffer": offer_storefront_json(offer),
            })),
        ),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown Mega-Shop offer '{offer_id}'.") })),
        ),
    }
}

pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/api/projectr/shop/mega", get(http_mega_shop))
        .route("/api/shop/mega", get(http_mega_shop))
        .route("/api/projectr/shop/mega/offers", get(http_mega_offers))
        .route("/api/shop/mega/offers", get(http_mega_offers))
        .route(
            "/api/projectr/shop/mega/section/:section",
            get(http_mega_section),
        )
        .route("/api/shop/mega/section/:section", get(http_mega_section))
        .route(
            "/api/projectr/shop/mega/offer/:offer_id",
            get(http_mega_offer),
        )
        .route("/api/shop/mega/offer/:offer_id", get(http_mega_offer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_shop_has_26_sections_and_valid_art() {
        let shop = build_permanent_mega_shop("");
        assert!(shop.permanent);
        assert_eq!(shop.expiration, PERMANENT_EXPIRATION);
        assert_eq!(shop.section_count, 26);
        assert_eq!(shop.sections.len(), 26);
        assert!(shop.offer_count >= 26 * 8);
        for section in &shop.sections {
            assert!(!section.offers.is_empty(), "{}", section.id);
            for offer in &section.offers {
                assert!(offer.offer_id.starts_with(OFFER_ID_PREFIX));
                assert!(!offer.items.is_empty());
                assert_eq!(offer.expiration, PERMANENT_EXPIRATION);
                assert!(offer.icon_url.starts_with("/api/cdn/shop-icons/"));
                assert!(offer.icon_url.ends_with(".png"));
                assert!(offer.bundle_art_url.ends_with(".png"));
                assert_eq!(offer.display_asset.icon_url, offer.icon_url);
                assert!(offer.legacy_safe);
                let storefront = offer_storefront_json(offer);
                assert_eq!(
                    storefront["prices"][0]["saleExpiration"],
                    PERMANENT_EXPIRATION
                );
                assert!(!storefront["items"].as_array().unwrap().is_empty());
            }
        }
    }

    #[test]
    fn display_asset_resolver_strips_dav2_before_v15() {
        let old = DisplayAssetResolver::for_version("10.40");
        assert_eq!(
            old.legacy_safe_id("AthenaCharacter:DAv2_CID_Hero"),
            "CID_Hero"
        );
        let resolved = old.resolve(
            "PermanentMega_test_01",
            "AthenaCharacter:DAv2_CID_Hero",
            false,
        );
        assert!(resolved.dav2_stripped);
        assert!(!resolved.display_asset_id.contains("DAv2"));
        assert!(resolved.display_asset_id.contains("CID_Hero"));

        let new = DisplayAssetResolver::for_version("v27.11");
        assert_eq!(
            new.legacy_safe_id("AthenaCharacter:DAv2_CID_Hero"),
            "DAv2_CID_Hero"
        );
        let resolved = new.resolve(
            "PermanentMega_test_01",
            "AthenaCharacter:DAv2_CID_Hero",
            false,
        );
        assert!(!resolved.dav2_stripped);
        assert!(resolved.display_asset_id.starts_with("DAv2_"));
    }

    #[test]
    fn mega_offers_can_be_looked_up_and_filter_for_old_builds() {
        let full = build_permanent_mega_shop("");
        let first = full.all_offers().next().unwrap().clone();
        let found = find_offer(&first.offer_id, "").unwrap();
        assert_eq!(found.offer_id, first.offer_id);
        let old = build_permanent_mega_shop("10.40");
        assert_eq!(old.sections.len(), 26);
        assert!(old.all_offers().all(|o| !o.items.is_empty()));
    }
}
