//! Permanent Mega-Shop icon, DisplayAsset and bundle artwork coverage across
//! all client versions. Every tile must have a valid local PNG icon URL, a
//! resolved DisplayAsset, and legacy clients (pre-v15) must never receive a
//! `DAv2_` asset identifier.

use project_r_backend::permanent_shop::{
    build_mega_storefront_tabs, build_permanent_mega_shop, offer_storefront_json,
    DisplayAssetResolver, PERMANENT_EXPIRATION, PERMANENT_SHOP_ID, SECTION_COUNT,
};
use std::path::Path;

fn valid_png(bytes: &[u8]) -> bool {
    bytes.len() > 24
        && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        && bytes.ends_with(&[0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82])
}

#[test]
fn mega_shop_has_26_sections_and_zero_blank_tiles() {
    let shop = build_permanent_mega_shop("");
    assert_eq!(shop.shop_id, PERMANENT_SHOP_ID);
    assert_eq!(shop.sections.len(), SECTION_COUNT);
    assert_eq!(shop.section_count, 26);
    assert!(shop.permanent);
    assert_eq!(shop.expiration, PERMANENT_EXPIRATION);
    assert!(shop.offer_count >= 26 * 8);

    let mut section_ids = std::collections::BTreeSet::new();
    let mut offer_ids = std::collections::BTreeSet::new();
    for section in &shop.sections {
        assert!(
            section_ids.insert(section.id.clone()),
            "duplicate section {}",
            section.id
        );
        assert!(
            section.offer_count >= 8,
            "{} has too few offers",
            section.id
        );
        for offer in &section.offers {
            assert!(
                offer_ids.insert(offer.offer_id.clone()),
                "duplicate offer {}",
                offer.offer_id
            );
            assert!(!offer.items.is_empty(), "{} has no grants", offer.offer_id);
            assert!(offer.permanent);
            assert_eq!(offer.expiration, PERMANENT_EXPIRATION);
            assert!(offer.legacy_safe);
            assert!(offer.icon_url.starts_with("/api/cdn/shop-icons/"));
            assert!(offer.icon_url.ends_with(".png"));
            assert!(offer.image_url.ends_with(".png"));
            assert!(offer.bundle_art_url.ends_with(".png"));
            assert!(!offer.display_asset.display_asset_id.is_empty());
            assert!(!offer.display_asset.icon_url.is_empty());
            if offer.bundle {
                assert!(
                    offer.items.len() >= 2,
                    "bundle {} needs artwork items",
                    offer.offer_id
                );
                assert!(
                    offer.bundle_art_url.contains("permanentmega_"),
                    "{}",
                    offer.bundle_art_url
                );
            }
            let storefront = offer_storefront_json(offer);
            assert_eq!(
                storefront["prices"][0]["saleExpiration"],
                PERMANENT_EXPIRATION
            );
            assert!(storefront["iconUrl"].as_str().unwrap().ends_with(".png"));
            assert!(storefront["displayAsset"]["iconUrl"]
                .as_str()
                .unwrap()
                .ends_with(".png"));
            assert_eq!(
                storefront["itemCount"].as_u64().unwrap() as usize,
                offer.items.len()
            );
            // Only released catalog templates are allowed in the permanent shop.
            for grant in &offer.items {
                assert!(!grant.template_id.to_uppercase().contains("UNRELEASED"));
                assert!(!grant.template_id.to_uppercase().contains("DEV_"));
            }
        }
    }
    assert_eq!(section_ids.len(), 26);
    assert!(offer_ids.len() >= 26 * 8);
}

#[test]
fn legacy_dav2_display_assets_are_stripped_before_v15() {
    let old = DisplayAssetResolver::for_version("10.40");
    let resolved = old.resolve(
        "PermanentMega_test_01",
        "AthenaCharacter:DAv2_CID_Hero",
        false,
    );
    assert!(resolved.legacy_safe);
    assert!(resolved.dav2_stripped);
    assert!(!resolved.display_asset_id.to_lowercase().contains("dav2"));
    assert!(resolved.icon_url.ends_with("/cid_hero.png"));

    let old2 = DisplayAssetResolver::for_version("14.60");
    assert_eq!(
        old2.legacy_safe_id("AthenaDance:DAv2_EID_Floss"),
        "EID_Floss"
    );

    let new = DisplayAssetResolver::for_version("27.11");
    let resolved_new = new.resolve(
        "PermanentMega_test_01",
        "AthenaCharacter:DAv2_CID_Hero",
        false,
    );
    assert!(!resolved_new.dav2_stripped);
    assert!(resolved_new.display_asset_id.starts_with("DAv2_"));
}

#[test]
fn mega_shop_filters_for_old_clients_but_keeps_all_26_sections() {
    for build in ["10.40", "12.61", "18.40", "27.11", "44.10"] {
        let shop = build_permanent_mega_shop(build);
        assert_eq!(shop.sections.len(), 26, "build {build}");
        assert!(
            shop.all_offers().all(|o| !o.items.is_empty()),
            "build {build}"
        );
        for offer in shop.all_offers() {
            assert!(offer.icon_url.starts_with("/api/cdn/shop-icons/"));
            if build.starts_with("10.") || build.starts_with("12.") || build.starts_with("14.") {
                assert!(!offer.display_asset.display_asset_id.contains("DAv2_"));
            }
        }
    }
}

#[test]
fn mega_storefront_tabs_and_fallback_icon_are_valid() {
    let tabs = build_mega_storefront_tabs("");
    assert_eq!(tabs.len(), 26);
    for tab in &tabs {
        let offers = tab["offers"].as_array().expect("offers array");
        assert!(!offers.is_empty());
        for offer in offers {
            assert_eq!(offer["prices"][0]["saleExpiration"], PERMANENT_EXPIRATION);
            assert!(offer["items"]
                .as_array()
                .is_some_and(|items| !items.is_empty()));
        }
    }
    let fallback = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/assets/icons/fallback.png"),
    )
    .expect("fallback.png must exist");
    assert!(valid_png(&fallback), "fallback icon must be a valid PNG");
}

#[test]
fn every_mega_shop_tile_uses_real_precomputed_artwork() {
    let icons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/assets/icons");
    let shop = build_permanent_mega_shop("");
    let mut checked = 0usize;
    for offer in shop.all_offers() {
        for url in [&offer.icon_url, &offer.bundle_art_url] {
            let name = url.rsplit('/').next().expect("icon filename");
            assert!(name.ends_with(".png"), "{url}");
            let path = icons.join(name);
            let bytes =
                std::fs::read(&path).unwrap_or_else(|e| panic!("missing icon {path:?}: {e}"));
            assert!(valid_png(&bytes), "invalid PNG {path:?}");
            assert!(
                bytes.len() > 2000,
                "placeholder-sized icon {path:?}: {} bytes",
                bytes.len()
            );
            checked += 1;
        }
        for grant in &offer.items {
            let name = format!(
                "{}.png",
                grant
                    .template_id
                    .split_once(':')
                    .map(|(_, id)| id)
                    .unwrap_or(&grant.template_id)
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    })
                    .collect::<String>()
                    .trim_matches('_')
            );
            let path = icons.join(&name);
            let bytes =
                std::fs::read(&path).unwrap_or_else(|e| panic!("missing item icon {path:?}: {e}"));
            assert!(valid_png(&bytes), "invalid item PNG {path:?}");
            assert!(bytes.len() > 2000, "placeholder-sized item icon {path:?}");
        }
    }
    assert!(
        checked >= 500,
        "expected every offer/bundle URL to be checked, got {checked}"
    );
    let fallback = std::fs::read(icons.join("fallback.png")).expect("fallback.png");
    assert!(valid_png(&fallback));
    assert!(fallback.len() > 2000, "fallback must be real artwork");
}
