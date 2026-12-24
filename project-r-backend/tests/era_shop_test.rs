//! Integration tests for the final-update era table, released-only catalog,
//! dual-gate filtering, 01:00 UTC non-repeating shop and offline/online
//! database isolation.

use chrono::{Duration, TimeZone, Utc};
use project_r_backend::catalog::ingest::{
    builtin_released_catalog_items, MasterCatalog, ReleaseAuditFilter,
};
use project_r_backend::era_catalog::EraCatalogFilter;
use project_r_backend::shop_engine::{
    build_catalog_outdated_stanza, build_storefront_json, filter_shop_for_client,
    pregeneration_window_open, shop_slot_utc, ProceduralShopEngine, ShopRotationHistory,
    CATALOG_OUTDATED_STANZA_TYPE,
};
use project_r_backend::timeline::clock::{
    check_token_storage_mode, offline_era_for_selected, OnlineEraClock, OFFLINE_TOKEN_PREFIX,
};
use project_r_backend::timeline::eras::{EraVersionTable, Version};
use project_r_shared::{ProjectRConfig, StorageMode};

#[test]
fn every_required_season_resolves_from_ch1s1_through_future_v45_20() {
    let table = EraVersionTable::canonical();
    let expected = [
        ("Ch1S1", "v1.10"),
        ("Ch1S2", "v2.5.0"),
        ("Ch1S3", "v3.6"),
        ("Ch1S4", "v4.5"),
        ("Ch1S5", "v5.41"),
        ("Ch1S6", "v6.31"),
        ("Ch1S7", "v7.40"),
        ("Ch1S8", "v8.51"),
        ("Ch1S9", "v9.41"),
        ("Ch1SX", "v10.40"),
        ("Ch2S1", "v11.50"),
        ("Ch2S2", "v12.61"),
        ("Ch2S3", "v13.40"),
        ("Ch2S4", "v14.60"),
        ("Ch2S5", "v15.50"),
        ("Ch2S6", "v16.50"),
        ("Ch2S7", "v17.50"),
        ("Ch2S8", "v18.40"),
        ("Ch3S1", "v19.40"),
        ("Ch3S2", "v20.40"),
        ("Ch3S3", "v21.51"),
        ("Ch3S4", "v22.40"),
        ("Ch4S1", "v23.50"),
        ("Ch4S2", "v24.40"),
        ("Ch4S3", "v25.30"),
        ("Ch4S4", "v26.30"),
        ("Ch4SOG", "v27.11"),
        ("Ch5S1", "v28.30"),
        ("Ch5S2", "v29.40"),
        ("Ch5S3", "v30.40"),
        ("Ch5S4", "v31.40"),
        ("Ch5Remix", "v32.11"),
        ("Ch6S1", "v33.30"),
        ("Ch6S2", "v34.40"),
        ("Ch6MS1", "v35.20"),
        ("Ch6S3", "v36.30"),
        ("Ch6S4", "v37.50"),
        ("Ch6MS2", "v38.11"),
        ("Ch7S1", "v39.51"),
        ("Ch7S2", "v40.41"),
        ("Ch7S3", "v41.30"),
        ("Ch7S4", "v42.40"),
        ("Ch7MS1", "v43.11"),
        ("InfiniteS1", "v44.10"),
    ];
    for (era_id, version) in expected {
        let resolved = table
            .resolve(era_id)
            .unwrap_or_else(|e| panic!("{era_id} must resolve: {e}"));
        assert_eq!(resolved.id, era_id);
        assert_eq!(
            resolved.final_build, version,
            "{era_id} must anchor to its final released patch"
        );
        assert_eq!(resolved.final_version, Version::parse(version).unwrap());
        assert_eq!(table.resolve(version).unwrap().id, era_id, "{version}");
    }

    // OT1–OT11 and Cert launch anchors.
    for ot in 1..=11 {
        assert!(table.resolve(&format!("OT{ot}")).is_ok());
    }
    let cert = table.resolve("Cert-CL-3532353").unwrap();
    assert_eq!(cert.id, "Cert");
    assert_eq!(cert.final_build, "Cert-CL-3532353");

    // Simulated future client parsed from a real User-Agent.
    let ua = "++Fortnite+Release-45.20-CL-9999999 Windows/10.0";
    let (client, future) = table.resolve_from_user_agent(ua).unwrap();
    assert_eq!(client.version(), Version::new(45, 20));
    assert_eq!(future.id, "FutureEra(45, 20)");
    assert!(future.is_future());
    assert_eq!(future.final_version, Version::new(45, 20));
    assert!(future.dynamic);
    assert!(future.allows_version(Version::new(45, 20)));
    assert!(!future.allows_version(Version::new(45, 21)));

    // Pre-cert ordering: OT11 < Cert < Ch1S1 (v1.10).
    let cert_v = Version::parse("Cert-CL-3532353").unwrap();
    assert!(Version::parse("OT11").unwrap() < cert_v);
    assert!(cert_v < Version::parse("1.10").unwrap());
    // A dynamic future slot can be persisted/registered on a mutable table.
    let mut dynamic_table = EraVersionTable::canonical();
    let before = dynamic_table.len();
    let registered = dynamic_table.resolve_and_register("v45.30").unwrap();
    assert_eq!(registered.id, "FutureEra(45, 30)");
    assert_eq!(dynamic_table.len(), before + 1);
    assert_eq!(
        dynamic_table.resolve_and_register("v45.30").unwrap().id,
        "FutureEra(45, 30)"
    );
    assert_eq!(dynamic_table.len(), before + 1);
}

#[test]
fn release_audit_filter_blocks_every_unreleased_encrypted_and_dev_item() {
    let filter = ReleaseAuditFilter::new();
    let base = builtin_released_catalog_items()
        .into_iter()
        .find(|i| i.template_type() == "AthenaCharacter")
        .unwrap();
    assert!(filter.accepts(&base));

    let mut unreleased = base.clone();
    unreleased.is_released = false;
    assert!(!filter.accepts(&unreleased));

    let mut encrypted = base.clone();
    encrypted.is_encrypted_unreleased = true;
    assert!(!filter.accepts(&encrypted));

    let mut dev = base.clone();
    dev.is_dev_or_test_asset = true;
    assert!(!filter.accepts(&dev));

    let mut encrypted_pak = base.clone();
    encrypted_pak.dynamic_pak_id = Some("Pak_Encrypted_SeasonX".to_string());
    encrypted_pak.release_date = None;
    assert!(!filter.accepts(&encrypted_pak));

    for prefix in ["CID_NPC_", "CID_TBD_", "WID_Test_", "Dev_", "QA_"] {
        let mut bad = base.clone();
        bad.template_id = format!("AthenaCharacter:{prefix}Hidden");
        bad.id = format!("{prefix}Hidden");
        assert!(!filter.accepts(&bad), "{prefix} must be rejected");
    }

    // Save the World items go through the same gate.
    let mut stw_dev = base.clone();
    stw_dev.is_stw = true;
    stw_dev.asset_type = "Schematic".to_string();
    stw_dev.template_id = "Schematic:WID_Test_Schematic".to_string();
    stw_dev.id = "WID_Test_Schematic".to_string();
    assert!(!filter.accepts(&stw_dev));

    // A mixed BR+STW batch loses every bad item and keeps only pure releases.
    let mut raw = builtin_released_catalog_items();
    let good_count = raw.len();
    let mut bad_br = base.clone();
    bad_br.is_released = false;
    raw.push(bad_br);
    let mut bad_stw = stw_dev;
    raw.push(bad_stw.clone());
    bad_stw.id = "WID_Test_Another".to_string();
    raw.push(bad_stw);
    let catalog = MasterCatalog::ingest_items(raw, "era-shop-test");
    assert_eq!(catalog.items.len(), good_count);
    assert_eq!(catalog.audit.rejected, 3);
    assert!(catalog.items.iter().all(|item| filter.accepts(item)));

    // Bucket mapping: v12.41 belongs to Ch2S2 (ceiling v12.61).
    let table = EraVersionTable::canonical();
    let bucket = table.era_for_item_version("v12.41").unwrap();
    assert_eq!(bucket.id, "Ch2S2");
    assert_eq!(bucket.final_version, Version::new(12, 61));
}

#[test]
fn dual_gate_blocks_newer_era_and_old_client_asset_types() {
    let table = EraVersionTable::canonical();
    let ch2s2 = table.resolve("Ch2S2").unwrap();
    let catalog = MasterCatalog::builtin();
    let filter = EraCatalogFilter::new(ch2s2.clone(), Version::new(44, 10));
    assert!(filter
        .filter_items(&catalog.items)
        .iter()
        .all(|item| item.version().unwrap() <= Version::new(12, 61)));
    assert!(!filter.accepts(
        catalog
            .find_template("AthenaCharacter:CID_C5S4_Doom_Armor")
            .unwrap()
    ));

    let old_client =
        EraCatalogFilter::new(table.resolve("InfiniteS1").unwrap(), Version::new(27, 11));
    assert!(!old_client.accepts(
        catalog
            .find_template("AthenaShoe:Shoes_Released_Classic")
            .unwrap()
    ));
    assert!(!old_client.accepts(
        catalog
            .find_template("SparksSong:JamTrack_Released_Anthem")
            .unwrap()
    ));
    assert!(!old_client.accepts(
        catalog
            .find_template("VehicleCosmetics_Body:CarBody_Octane_Classic")
            .unwrap()
    ));
    assert!(old_client
        .filter_items(&catalog.items)
        .iter()
        .all(|item| item.version().unwrap() <= Version::new(27, 11)));

    // Older client connecting to a newer active server gets incompatible
    // slots deterministically substituted with valid items <= client.version.
    let mut engine =
        ProceduralShopEngine::with_history(catalog.clone(), ShopRotationHistory::default());
    let now = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();
    let base = engine.generate_shop(
        now,
        &table.resolve("InfiniteS1").unwrap(),
        Version::new(44, 10),
    );
    let filtered = filter_shop_for_client(
        &base,
        &table.resolve("InfiniteS1").unwrap(),
        Version::new(11, 50),
        &catalog,
    );
    assert_eq!(filtered.daily_storefront.len(), 6);
    for grant in filtered
        .daily_storefront
        .iter()
        .chain(filtered.weekly_storefront.iter())
        .chain(filtered.special_featured.iter())
        .flat_map(|offer| offer.items.iter())
    {
        if grant.asset_type == "Currency" || grant.asset_type == "MtxPack" {
            continue;
        }
        let item = catalog
            .items
            .iter()
            .find(|item| item.template_id == grant.template_id)
            .expect("grant resolves");
        assert!(
            item.version().unwrap() <= Version::new(11, 50),
            "{} exceeded old client ceiling",
            item.template_id
        );
        assert!(item.era_id.as_deref().is_some());
    }
}

#[test]
fn fourteen_consecutive_0100_utc_rotations_are_distinct_with_no_back_to_back_repeats() {
    let table = EraVersionTable::canonical();
    let active = table.resolve("InfiniteS1").unwrap();
    let mut engine = ProceduralShopEngine::builtin();
    let start = Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap();

    // Exact reset anchors: active slot flips at 01:00:00 UTC = 8:00 PM EST.
    let before = start - Duration::seconds(1);
    let before_slot = shop_slot_utc(before);
    assert_eq!(
        before_slot.expires_at_utc,
        Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap()
    );
    assert_eq!(
        before_slot.pregenerate_at_utc,
        Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 55).unwrap()
    );
    assert!(pregeneration_window_open(
        Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 55).unwrap()
    ));
    let stanza = build_catalog_outdated_stanza(
        Some("acct_test"),
        Utc.with_ymd_and_hms(2026, 12, 24, 0, 59, 57).unwrap(),
    );
    assert!(stanza.contains(CATALOG_OUTDATED_STANZA_TYPE));
    assert!(stanza.contains("com.epicgames.catalog.catalog_outdated"));
    assert!(stanza.contains("acct_test@projectr.local"));
    let at_reset = shop_slot_utc(start);
    assert_eq!(at_reset.slot_key, "2026-12-24");
    assert_eq!(
        at_reset.expires_at_utc,
        Utc.with_ymd_and_hms(2026, 12, 25, 1, 0, 0).unwrap()
    );

    let mut signatures = Vec::new();
    let mut previous_offer_ids = std::collections::BTreeSet::new();
    let mut previous_item_ids = std::collections::BTreeSet::new();
    for day in 0..14 {
        let now = start + Duration::days(day);
        let shop = engine.generate_shop(now, &active, Version::new(44, 10));
        // Exact expiration is always the next 01:00:00 UTC.
        assert_eq!(shop.expiration, shop.expires_at);
        assert_eq!(shop.expires_at, start + Duration::days(day + 1));
        assert_eq!(
            shop.slot_key,
            shop.opens_at_utc.format("%Y-%m-%d").to_string()
        );
        // Required section counts.
        assert!((6..=8).contains(&shop.weekly_storefront.len())); // 2–4 sets + 2–4 spotlights
        assert_eq!(shop.daily_storefront.len(), 6);
        assert!((2..=3).contains(&shop.special_featured.len()));
        let kinds: std::collections::BTreeSet<&str> = shop
            .daily_storefront
            .iter()
            .map(|offer| offer.asset_type.as_str())
            .collect();
        assert!(kinds.contains("AthenaCharacter"));
        assert!(kinds.contains("AthenaDance"));
        assert!(kinds.contains("AthenaPickaxe"));
        assert!(kinds.contains("AthenaGlider") || kinds.contains("AthenaItemWrap"));

        let offer_ids: std::collections::BTreeSet<String> =
            shop.all_offer_ids().into_iter().collect();
        let item_ids: std::collections::BTreeSet<String> = shop
            .all_offer_item_ids()
            .into_iter()
            .filter(|id| id != "Currency:MtxPurchased" && id != "MtxPurchased")
            .collect();
        let signature = format!(
            "{}|{}|{}|{}",
            shop.rotation_id,
            offer_ids.iter().cloned().collect::<Vec<_>>().join(","),
            shop.daily_storefront
                .iter()
                .flat_map(|o| o.template_ids.clone())
                .collect::<Vec<_>>()
                .join(","),
            shop.special_featured
                .iter()
                .flat_map(|o| o.template_ids.clone())
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(
            !signatures.contains(&signature),
            "cycle {day} must not repeat an earlier shop"
        );
        signatures.push(signature);
        let repeated_offers: Vec<&String> = previous_offer_ids.intersection(&offer_ids).collect();
        assert!(
            repeated_offers.is_empty(),
            "cycle {day} repeated offers from the previous cycle: {repeated_offers:?}"
        );
        let repeated_items: Vec<&String> = previous_item_ids.intersection(&item_ids).collect();
        assert!(
            repeated_items.is_empty(),
            "cycle {day} repeated items from the previous cycle: {repeated_items:?}"
        );
        previous_offer_ids = offer_ids;
        previous_item_ids = item_ids;

        // Money packs are V-Bucks converted with strict amount ranges.
        for pack in &shop.special_featured {
            let amount = pack.vbucks_amount.unwrap();
            match pack.money_pack_kind.as_deref().unwrap() {
                "starter" => assert_eq!(amount, 600),
                "quest" => assert_eq!(amount, 1200),
                "legends" => assert!((2000..=2800).contains(&amount)),
                "stw_founder" => assert!((1500..=5000).contains(&amount)),
                other => panic!("unexpected money pack kind {other}"),
            }
            assert_eq!(pack.currency, "VB");
        }

        // December seasonal tab exists and is filtered to the era ceiling.
        let winterfest = shop
            .seasonal_tabs
            .iter()
            .find(|tab| tab.tag == "Winterfest")
            .expect("Winterfest tab active in December");
        assert!(!winterfest.offers.is_empty());
        let catalog = &engine.catalog;
        for offer in &winterfest.offers {
            for grant in &offer.items {
                let item = catalog
                    .items
                    .iter()
                    .find(|i| i.template_id == grant.template_id)
                    .unwrap();
                assert!(item.version().unwrap() <= active.final_version);
            }
        }
    }
    assert_eq!(engine.history.len(), 14);
    assert_eq!(engine.history.cycles.len(), 14);
    assert!(!previous_offer_ids.is_empty());

    // JSON shape exposes the exact required section ids.
    let last_shop = engine.preview_shop(start + Duration::days(14), &active, Version::new(44, 10));
    let json = build_storefront_json(&last_shop);
    let section_ids: Vec<&str> = json["storefronts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tab| tab.get("sectionId").and_then(|v| v.as_str()))
        .collect();
    for required in [
        "BRWeeklyStorefront",
        "BRDailyStorefront",
        "BRSpecialFeatured",
    ] {
        assert!(section_ids.contains(&required), "missing {required}");
    }
}

#[test]
fn offline_and_online_databases_and_tokens_remain_fully_isolated() {
    let root = std::env::temp_dir().join(format!(
        "projectr_era_shop_isolation_{}_{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    // Canonical default paths are the documented data/offline and data/online
    // files, never shared.
    let defaults = ProjectRConfig::default();
    let canonical_offline = defaults.storage.database_path(StorageMode::OfflineLocal);
    let canonical_online = defaults
        .storage
        .database_path(StorageMode::OnlineMultiplayer);
    assert_eq!(
        canonical_offline.to_string_lossy(),
        "data/offline/project_r_offline.db"
    );
    assert_eq!(
        canonical_online.to_string_lossy(),
        "data/online/project_r_online.db"
    );
    assert_ne!(canonical_offline, canonical_online);

    // Custom data dirs keep both databases inside distinct offline/online
    // folders, and the registry DBs are separate too.
    let mut config = ProjectRConfig::default();
    config.storage.database_dir = root.to_string_lossy().to_string();
    config.storage.offline_database_path = String::new();
    config.storage.online_database_path = String::new();
    let offline_path = config.storage.database_path(StorageMode::OfflineLocal);
    let online_path = config.storage.database_path(StorageMode::OnlineMultiplayer);
    assert!(offline_path.to_string_lossy().contains("offline"));
    assert!(online_path.to_string_lossy().contains("online"));
    assert_ne!(offline_path, online_path);
    assert_ne!(
        config
            .storage
            .registry_database_path(StorageMode::OfflineLocal),
        config
            .storage
            .registry_database_path(StorageMode::OnlineMultiplayer)
    );

    // Write a profile/shop-history marker into each SQLite database and prove
    // neither connection can see the other mode's rows.
    for (path, marker) in [
        (&offline_path, "offline_only"),
        (&online_path, "online_only"),
    ] {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS mode_probe (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO mode_probe(key, value) VALUES ('marker', ?1)",
            rusqlite::params![marker],
        )
        .unwrap();
    }
    let offline_conn = rusqlite::Connection::open(&offline_path).unwrap();
    let online_conn = rusqlite::Connection::open(&online_path).unwrap();
    let offline_marker: String = offline_conn
        .query_row(
            "SELECT value FROM mode_probe WHERE key='marker'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let online_marker: String = online_conn
        .query_row(
            "SELECT value FROM mode_probe WHERE key='marker'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(offline_marker, "offline_only");
    assert_eq!(online_marker, "online_only");
    assert_ne!(offline_marker, online_marker);

    // Config mode selects the matching isolated path.
    config.storage.mode = StorageMode::OfflineLocal;
    config.project.mode = "offline_single_player".to_string();
    assert_eq!(
        config.storage.effective_mode(&config.project),
        StorageMode::OfflineLocal
    );
    config.storage.mode = StorageMode::OnlineMultiplayer;
    assert_eq!(
        config.storage.effective_mode(&config.project),
        StorageMode::OnlineMultiplayer
    );

    // Offline tokens are rejected on online endpoints; online tokens pass.
    let offline_token = format!("{OFFLINE_TOKEN_PREFIX}test-123");
    assert_eq!(
        check_token_storage_mode(&offline_token, StorageMode::OnlineMultiplayer),
        Err("OFFLINE_MODE_TOKEN_REJECTED")
    );
    assert!(check_token_storage_mode(&offline_token, StorageMode::OfflineLocal).is_ok());
    assert!(
        check_token_storage_mode("projectr_token_test", StorageMode::OnlineMultiplayer).is_ok()
    );

    // Online clock advances one season per 365 days; override wins.
    let epoch = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let clock = OnlineEraClock {
        epoch_start_timestamp: epoch.timestamp(),
        start_era: "Ch1S1".to_string(),
        override_era: None,
    };
    assert_eq!(clock.active_era_at(epoch).id, "Ch1S1");
    assert_eq!(clock.active_era_at(epoch + Duration::days(365)).id, "Ch1S2");
    assert_eq!(
        clock.active_era_at(epoch + Duration::days(365 * 2)).id,
        "Ch1S3"
    );
    let overridden = OnlineEraClock {
        override_era: EraVersionTable::canonical().lookup("Ch2S2"),
        ..clock.clone()
    };
    assert_eq!(overridden.active_era_at(epoch).id, "Ch2S2");

    // Offline selected era comes from the launcher/build selection.
    let mut offline_cfg = ProjectRConfig::default();
    offline_cfg.project.build_version = "12.61".to_string();
    let offline_era = offline_era_for_selected(&offline_cfg, None);
    assert_eq!(offline_era.id, "Ch2S2");
    assert_eq!(offline_era.final_version, Version::new(12, 61));

    let _ = std::fs::remove_dir_all(&root);
}
