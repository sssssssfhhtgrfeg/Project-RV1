use chrono::{DateTime, Duration, Utc};
use project_r_shared::auto_update::{AutoAsset, AutoUpdateManifest};
use project_r_shared::{
    AccountVault, MatchRewardBreakdown, MatchRewardMode, MatchRewardRequest, MatchRewardResponse,
    McpItem, ProjectRConfig, PurchaseCatalogRequest, PurchaseHistoryEntry, RefundMtxRequest,
    ShopAiCatalog, ShopAiEntry,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

struct RotationSeed {
    slug: &'static str,
    title: &'static str,
    description: &'static str,
    category: &'static str,
    template_ids: &'static [&'static str],
    price_vbucks: i64,
    bundle: bool,
    lego_compatible: bool,
    affinity: f32,
}

const ROTATION_POOL: &[RotationSeed] = &[
    RotationSeed {
        slug: "renegade_raider",
        title: "Renegade Raider (Vault Archive)",
        description: "Classic Season 1 Beta preservation pick.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider"],
        price_vbucks: 1200,
        bundle: false,
        lego_compatible: true,
        affinity: 0.93,
    },
    RotationSeed {
        slug: "aerial_assault_trooper",
        title: "Aerial Assault Trooper",
        description: "Original Chapter 1 Season 1 aviator.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_017_Athena_Commando_M"],
        price_vbucks: 1200,
        bundle: false,
        lego_compatible: true,
        affinity: 0.9,
    },
    RotationSeed {
        slug: "black_knight",
        title: "Black Knight",
        description: "Season 2 armored defender from the vault archive.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_035_Athena_Commando_M_BlackKnight"],
        price_vbucks: 1200,
        bundle: false,
        lego_compatible: true,
        affinity: 0.92,
    },
    RotationSeed {
        slug: "gwenpool",
        title: "Gwenpool Backport Outfit",
        description: "Backported v31.40 outfit with Super Styles & LEGO style.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_C5S4_Gwenpool_Backport"],
        price_vbucks: 1500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.95,
    },
    RotationSeed {
        slug: "dj_yonder",
        title: "DJ Yonder",
        description: "Chapter 1 Season 6 llama DJ outfit.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_199_Athena_Commando_M_DJ"],
        price_vbucks: 1500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.88,
    },
    RotationSeed {
        slug: "dire",
        title: "Dire",
        description: "Chapter 1 Season 6 werewolf hunter.",
        category: "Featured",
        template_ids: &["AthenaCharacter:CID_216_Athena_Commando_M_Wolf"],
        price_vbucks: 2000,
        bundle: false,
        lego_compatible: true,
        affinity: 0.91,
    },
    RotationSeed {
        slug: "raiders_revenge",
        title: "Raider's Revenge",
        description: "Classic Beta harvesting tool selected by ProjectR-ShopAI.",
        category: "Daily",
        template_ids: &["AthenaPickaxe:Pickaxe_ID_013_Teslacoil"],
        price_vbucks: 1500,
        bundle: false,
        lego_compatible: false,
        affinity: 0.91,
    },
    RotationSeed {
        slug: "star_wand",
        title: "Star Wand",
        description: "Fan-favorite competitive harvesting tool.",
        category: "Daily",
        template_ids: &["AthenaPickaxe:Pickaxe_ID_178_StarWand"],
        price_vbucks: 800,
        bundle: false,
        lego_compatible: false,
        affinity: 0.9,
    },
    RotationSeed {
        slug: "reaper_scythe",
        title: "Reaper Scythe",
        description: "Chapter 1 spooky harvesting scythe.",
        category: "Daily",
        template_ids: &["AthenaPickaxe:HalloweenScythe"],
        price_vbucks: 800,
        bundle: false,
        lego_compatible: false,
        affinity: 0.89,
    },
    RotationSeed {
        slug: "floss",
        title: "Floss",
        description: "Classic emote matched to your locker profile.",
        category: "Daily",
        template_ids: &["AthenaDance:EID_Floss"],
        price_vbucks: 500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.89,
    },
    RotationSeed {
        slug: "griddy",
        title: "Griddy",
        description: "Icon Series traversal emote.",
        category: "Daily",
        template_ids: &["AthenaDance:EID_Griddy"],
        price_vbucks: 500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.87,
    },
    RotationSeed {
        slug: "orange_justice",
        title: "Orange Justice",
        description: "Season 4 Battle Pass dance emote.",
        category: "Daily",
        template_ids: &["AthenaDance:EID_OrangeJustice"],
        price_vbucks: 500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.86,
    },
    RotationSeed {
        slug: "air_jordan",
        title: "Air Jordan 1 High OG (Kicks)",
        description: "Backported v31.40 Kicks compatible across seasons.",
        category: "Daily",
        template_ids: &["CosmeticShoes:Shoes_AirJordan1_Chicago"],
        price_vbucks: 1000,
        bundle: false,
        lego_compatible: true,
        affinity: 0.88,
    },
    RotationSeed {
        slug: "golden_wrap",
        title: "Golden Wrap",
        description: "Polished gold weapon wrap.",
        category: "Daily",
        template_ids: &["AthenaItemWrap:Wrap_042_Gold"],
        price_vbucks: 300,
        bundle: false,
        lego_compatible: true,
        affinity: 0.84,
    },
    RotationSeed {
        slug: "doom_bundle",
        title: "Latverian Sovereign Bundle",
        description: "AI-curated v31.40 seasonal bundle with LEGO compatibility.",
        category: "CuratedBundle",
        template_ids: &[
            "AthenaCharacter:CID_C5S4_Doom_Armor",
            "AthenaItemWrap:Wrap_C5S4_ArcaneForge",
            "AthenaMusicPack:MusicPack_C5S4_AbsoluteDoom",
        ],
        price_vbucks: 2400,
        bundle: true,
        lego_compatible: true,
        affinity: 0.98,
    },
    RotationSeed {
        slug: "midas_bundle",
        title: "Golden Midas Vault Bundle",
        description: "Solid Gold Chapter 2 Season 2 mastermind.",
        category: "CuratedBundle",
        template_ids: &["AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold"],
        price_vbucks: 2000,
        bundle: false,
        lego_compatible: true,
        affinity: 0.94,
    },
    RotationSeed {
        slug: "webhead",
        title: "Spider-Man (Zero)",
        description: "Zero Point Marvel crossover outfit.",
        category: "CuratedBundle",
        template_ids: &["AthenaCharacter:CID_A_406_Athena_Commando_M_WebHead"],
        price_vbucks: 1500,
        bundle: false,
        lego_compatible: true,
        affinity: 0.93,
    },
    RotationSeed {
        slug: "octane",
        title: "Octane Classic + Gold OEM Wheels",
        description: "Rocket Racing & Battle Royale vehicle bundle.",
        category: "CuratedBundle",
        template_ids: &[
            "VehicleCosmetics_Body:CarBody_Octane_Classic",
            "VehicleCosmetics_Wheel:Wheel_OEM_Gold",
        ],
        price_vbucks: 1800,
        bundle: true,
        lego_compatible: false,
        affinity: 0.87,
    },
];

fn fnv1a64(value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

struct ShopRng(u64);

impl ShopRng {
    fn new(seed: &str) -> Self {
        Self(fnv1a64(seed) | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() % len as u64) as usize
        }
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }
}

fn title_case_slug(value: &str) -> String {
    value
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("")
}

/// Deterministic ShopAI rotation for one shop slot and rotation counter.
/// The same slot and counter always produce the same offers; a new slot or a
/// manual rotation counter produces a different set.
pub fn generate_shop_rotation_at(
    config: &ProjectRConfig,
    vault: &AccountVault,
    now: chrono::DateTime<Utc>,
    slot_key: &str,
    rotation_index: u64,
    expires_at: chrono::DateTime<Utc>,
) -> ShopAiCatalog {
    let mut rng = ShopRng::new(&format!("projectr-shopai-v2|{slot_key}|{rotation_index}"));
    let make_entries = |category: &str, count: usize, rng: &mut ShopRng| -> Vec<ShopAiEntry> {
        let mut picks: Vec<&RotationSeed> = ROTATION_POOL
            .iter()
            .filter(|seed| seed.category == category)
            .collect();
        rng.shuffle(&mut picks);
        let take_count = count.min(picks.len());
        picks
            .into_iter()
            .take(take_count)
            .enumerate()
            .map(|(i, seed)| ShopAiEntry {
                offer_id: format!(
                    "shopai_{slot_key}_r{rotation_index}_{}_{}",
                    slug(seed.slug),
                    i
                ),
                dev_name: format!("ProjectR_ShopAI_{}", title_case_slug(seed.slug)),
                title: seed.title.to_string(),
                description: seed.description.to_string(),
                category: category.to_string(),
                template_ids: seed.template_ids.iter().map(|t| (*t).to_string()).collect(),
                price_vbucks: seed.price_vbucks,
                ai_affinity_score: seed.affinity,
                bundle: seed.bundle,
                lego_compatible: seed.lego_compatible,
            })
            .collect()
    };
    let featured_count = config.shop_ai.featured_slots.clamp(1, 3);
    let daily_count = config.shop_ai.daily_slots.clamp(1, 4);
    let curated_count = config.shop_ai.curated_bundle_slots.clamp(1, 2);
    let featured = make_entries("Featured", featured_count, &mut rng);
    let daily = make_entries("Daily", daily_count, &mut rng);
    let curated_bundles = make_entries("CuratedBundle", curated_count, &mut rng);

    let mut shop = ShopAiCatalog {
        rotation_id: format!("shopai_{slot_key}_r{rotation_index}"),
        generated_at: now,
        expires_at,
        curator_summary: format!(
            "Offline ProjectR-ShopAI rotation for slot {slot_key} (counter {rotation_index}) · Balance: {} V-Bucks",
            vault.vbucks
        ),
        featured,
        daily,
        curated_bundles,
    };
    crate::fncs::inject_shop_entries(
        &mut shop,
        crate::fncs::delayed_shop_entries(now, &config.project.build_version),
    );
    shop
}

#[allow(dead_code)]
pub fn generate_shop_rotation(config: &ProjectRConfig, vault: &AccountVault) -> ShopAiCatalog {
    let now = Utc::now();
    let slot = crate::shop::shop_slot(now, config.shop_ai.rotation_hour.min(23));
    generate_shop_rotation_at(
        config,
        vault,
        now,
        &slot.slot_key,
        1,
        slot.next_rotation_utc,
    )
}

pub fn find_offer(catalog: &ShopAiCatalog, offer_id: &str) -> Option<ShopAiEntry> {
    catalog
        .featured
        .iter()
        .chain(catalog.daily.iter())
        .chain(catalog.curated_bundles.iter())
        .find(|entry| entry.offer_id == offer_id)
        .cloned()
}

pub fn execute_purchase(
    vault: &mut AccountVault,
    catalog: &ShopAiCatalog,
    req: &PurchaseCatalogRequest,
) -> Result<PurchaseHistoryEntry, String> {
    let offer = find_offer(catalog, &req.offer_id)
        .ok_or_else(|| format!("Offer not found in ShopAI catalog: {}", req.offer_id))?;

    // Dynamic partial-ownership discounting for bundles. Items already in the
    // locker are removed and only the remaining items are charged.
    let partial = crate::tournaments::partial_ownership_price(vault, &offer.template_ids);
    if !offer.template_ids.is_empty() && partial.unowned_count == 0 {
        return Err(format!("Offer {} is already fully owned.", offer.offer_id));
    }
    let effective_price = if partial.owned_count > 0 {
        partial.price
    } else {
        offer.price_vbucks
    };
    let expected_ok = req.expected_total_price < 0
        || req.expected_total_price == effective_price
        || (partial.owned_count > 0 && req.expected_total_price == offer.price_vbucks);
    if !expected_ok {
        return Err(format!(
            "Price mismatch for {}: expected {}, actual {}",
            offer.offer_id, req.expected_total_price, effective_price
        ));
    }

    if vault.vbucks < effective_price {
        return Err(format!(
            "Insufficient V-Bucks: have {}, need {}",
            vault.vbucks, effective_price
        ));
    }

    vault.vbucks -= effective_price;
    let delivered_template_ids = if partial.owned_count > 0 {
        partial.unowned_template_ids.clone()
    } else {
        offer.template_ids.clone()
    };
    if let Some(cc) = vault.profiles.get_mut("common_core") {
        if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
            mtx.quantity = vault.vbucks;
        }
        cc.rvn += 1;
        cc.command_revision += 1;
        cc.updated = Utc::now();
    }

    if let Some(athena) = vault.profiles.get_mut("athena") {
        for tid in &delivered_template_ids {
            athena.items.insert(
                tid.clone(),
                McpItem {
                    template_id: tid.clone(),
                    attributes: json!({
                        "item_seen": false,
                        "purchased_via": "ProjectR-ShopAI"
                    }),
                    quantity: 1,
                },
            );
        }
        athena.rvn += 1;
        athena.command_revision += 1;
        athena.updated = Utc::now();
    }

    let now = Utc::now();
    let entry = PurchaseHistoryEntry {
        purchase_id: Uuid::new_v4().to_string(),
        offer_id: offer.offer_id,
        template_ids: delivered_template_ids,
        total_mtx_paid: effective_price,
        purchased_at: now,
        refunded: false,
        free_undo_eligible_until: now + Duration::hours(24),
    };
    vault.purchase_history.push(entry.clone());
    Ok(entry)
}

/// Receipt returned by MCP `GiftCatalogEntry`. The buyer is charged V-Bucks;
/// the purchased templates are delivered to the recipient account's athena
/// profile rather than to the buyer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GiftReceipt {
    pub purchase_id: String,
    pub offer_id: String,
    pub template_ids: Vec<String>,
    pub total_mtx_paid: i64,
    pub sender_account_id: String,
    pub recipient_account_id: String,
    pub gift_wrap_id: Option<String>,
    pub message: Option<String>,
    pub purchased_at: DateTime<Utc>,
    pub gifted: bool,
}

fn valid_gift_recipient(account_id: &str) -> bool {
    !account_id.is_empty()
        && account_id.len() <= 64
        && account_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

/// Validate and charge a catalog gift without adding the templates to the
/// buyer's profile. Callers deliver `template_ids` to `recipient_account_id`
/// after this returns `Ok`.
pub fn execute_gift(
    vault: &mut AccountVault,
    catalog: &ShopAiCatalog,
    offer_id: &str,
    expected_total_price: i64,
    recipient_account_id: &str,
    gift_wrap_id: Option<&str>,
    message: Option<&str>,
) -> Result<GiftReceipt, String> {
    let offer_id = offer_id.trim();
    if offer_id.is_empty() {
        return Err("Invalid gift payload: missing offerId".to_string());
    }
    let recipient = recipient_account_id.trim();
    if !valid_gift_recipient(recipient) {
        return Err("Invalid gift payload: missing or invalid recipientAccountId".to_string());
    }
    if recipient.eq_ignore_ascii_case(&vault.account_id) {
        return Err("You cannot gift a catalog item to yourself.".to_string());
    }
    let offer = find_offer(catalog, offer_id)
        .ok_or_else(|| format!("Offer not found in ShopAI catalog: {offer_id}"))?;
    if expected_total_price >= 0 && expected_total_price != offer.price_vbucks {
        return Err(format!(
            "Price mismatch for {}: expected {}, actual {}",
            offer.offer_id, expected_total_price, offer.price_vbucks
        ));
    }
    if vault.vbucks < offer.price_vbucks {
        return Err(format!(
            "Insufficient V-Bucks: have {}, need {}",
            vault.vbucks, offer.price_vbucks
        ));
    }
    vault.vbucks -= offer.price_vbucks;
    if let Some(cc) = vault.profiles.get_mut("common_core") {
        if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
            mtx.quantity = vault.vbucks;
        }
        cc.rvn += 1;
        cc.command_revision += 1;
        cc.updated = Utc::now();
    }
    let now = Utc::now();
    let wrap = gift_wrap_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(96).collect::<String>());
    let note = message
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect::<String>());
    Ok(GiftReceipt {
        purchase_id: Uuid::new_v4().to_string(),
        offer_id: offer.offer_id,
        template_ids: offer.template_ids,
        total_mtx_paid: offer.price_vbucks,
        sender_account_id: vault.account_id.clone(),
        recipient_account_id: recipient.to_string(),
        gift_wrap_id: wrap,
        message: note,
        purchased_at: now,
        gifted: true,
    })
}

pub fn execute_refund(
    vault: &mut AccountVault,
    req: &RefundMtxRequest,
) -> Result<PurchaseHistoryEntry, String> {
    let now = Utc::now();
    let entry = vault
        .purchase_history
        .iter_mut()
        .find(|p| p.purchase_id == req.purchase_id)
        .ok_or_else(|| format!("Purchase ID not found: {}", req.purchase_id))?;

    if entry.refunded {
        return Err("Purchase has already been refunded.".to_string());
    }

    let free_undo = req.use_free_undo.unwrap_or(false) && now <= entry.free_undo_eligible_until;
    if !free_undo {
        if vault.return_tickets == 0 {
            return Err(
                "No Return Tickets remaining and purchase is outside free undo window.".to_string(),
            );
        }
        vault.return_tickets -= 1;
    }

    entry.refunded = true;
    let refund_amount = entry.total_mtx_paid;
    let revoked_templates = entry.template_ids.clone();
    let result_entry = entry.clone();

    vault.vbucks += refund_amount;
    if let Some(cc) = vault.profiles.get_mut("common_core") {
        if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
            mtx.quantity = vault.vbucks;
        }
        if let Some(attrs) = cc
            .stats
            .get_mut("attributes")
            .and_then(|v| v.as_object_mut())
        {
            attrs.insert("refund_credits".to_string(), json!(vault.return_tickets));
        }
        cc.rvn += 1;
        cc.command_revision += 1;
        cc.updated = now;
    }

    if let Some(athena) = vault.profiles.get_mut("athena") {
        for tid in &revoked_templates {
            athena.items.remove(tid);
        }
        athena.rvn += 1;
        athena.command_revision += 1;
        athena.updated = now;
    }

    Ok(result_entry)
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').chars().take(64).collect()
}

fn template_for_cosmetic(asset: &AutoAsset) -> String {
    if let Some(t) = asset.template_id.as_ref().filter(|t| !t.trim().is_empty()) {
        return t.trim().to_string();
    }
    let kind = asset.kind.trim();
    let prefix = match kind {
        "AthenaCharacter"
        | "AthenaBackpack"
        | "AthenaPickaxe"
        | "AthenaDance"
        | "AthenaItemWrap"
        | "AthenaGlider"
        | "AthenaSkyDiveContrail"
        | "CosmeticShoes"
        | "SparksSong"
        | "CosmeticCompanion" => kind,
        _ => {
            let upper = asset.id.to_ascii_uppercase();
            if upper.starts_with("CID_") {
                "AthenaCharacter"
            } else if upper.starts_with("BID_") {
                "AthenaBackpack"
            } else if upper.starts_with("PICKAXE_") {
                "AthenaPickaxe"
            } else if upper.starts_with("EID_") {
                "AthenaDance"
            } else if upper.starts_with("WRAP_") {
                "AthenaItemWrap"
            } else if upper.starts_with("GLIDER_") {
                "AthenaGlider"
            } else if upper.starts_with("CONTRail_") || upper.starts_with("CONTRAIL_") {
                "AthenaSkyDiveContrail"
            } else if upper.starts_with("SHOES_") {
                "CosmeticShoes"
            } else if upper.starts_with("SPARKSSONG_") || upper.starts_with("MUSICPACK_") {
                "AthenaMusicPack"
            } else if upper.starts_with("COMPANION_") || upper.starts_with("SIDEKICK_") {
                "CosmeticCompanion"
            } else {
                "AthenaCharacter"
            }
        }
    };
    format!("{prefix}:{}", asset.id)
}

/// Build a free offline storefront rotation from the newest auto-update manifest
/// (combined with the built-in preseeded catalog so the shop is never empty).
/// Deterministic for a shop slot + manual rotation counter, and different for
/// each new 8 PM slot or manual rotation.
pub fn generate_manifest_shop_at(
    config: &ProjectRConfig,
    manifest: &AutoUpdateManifest,
    now: chrono::DateTime<Utc>,
    slot: &crate::shop::ShopSlot,
    manual_nonce: u64,
) -> ShopAiCatalog {
    let price = config.offline_shop.effective_price();
    let daily_cap = config.offline_shop.daily_offers.max(1);
    let weekly_cap = config.offline_shop.weekly_offers.max(1);
    let seasonal_cap = config.offline_shop.seasonal_offers.max(1);
    let build = if manifest.build_version.trim().is_empty() {
        config.project.build_version.as_str()
    } else {
        manifest.build_version.trim()
    };
    let slot_key = slot.slot_key.as_str();
    let mut rng = ShopRng::new(&format!(
        "projectr-storefront-v2|{slot_key}|{manual_nonce}|{}",
        slug(build)
    ));

    let era = project_r_shared::eras::EraCapabilities::for_version(build);
    // Newest discovered cosmetics (already local-manifest scanned) are always
    // eligible first; both groups are era-filtered and deduplicated before
    // shuffling so unsupported items (Kicks/Jam Tracks/Cars on old builds)
    // never enter the catalog.
    let mut manifest_cosmetics: Vec<(String, String)> = Vec::new();
    let mut seen_templates = std::collections::BTreeSet::new();
    for asset in &manifest.cosmetics {
        let template = template_for_cosmetic(asset);
        if template.trim().is_empty()
            || !era.supports_template_id(&template)
            || !seen_templates.insert(template.clone())
        {
            continue;
        }
        manifest_cosmetics.push((template, asset.name.clone()));
    }
    rng.shuffle(&mut manifest_cosmetics);
    let mut preseeded_cosmetics: Vec<(String, String)> = Vec::new();
    for seed in crate::catalog::preseeded_cosmetic_catalog() {
        if !era.supports_template_id(seed.template_id) {
            continue;
        }
        if seen_templates.insert(seed.template_id.to_string()) {
            let name = seed
                .template_id
                .split_once(':')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| seed.template_id.to_string());
            preseeded_cosmetics.push((seed.template_id.to_string(), name));
        }
    }
    rng.shuffle(&mut preseeded_cosmetics);
    let mut cosmetics = manifest_cosmetics;
    cosmetics.extend(preseeded_cosmetics);
    let mut storefront_assets: Vec<&AutoAsset> = manifest.storefront.iter().collect();
    rng.shuffle(&mut storefront_assets);
    let mut pass_assets: Vec<&AutoAsset> = manifest.passes.iter().collect();
    rng.shuffle(&mut pass_assets);

    let make_entry = |section: &str,
                      offer_suffix: &str,
                      title: &str,
                      description: &str,
                      template_ids: Vec<String>,
                      bundle: bool|
     -> ShopAiEntry {
        let entry_slug = slug(offer_suffix);
        let mut seen = std::collections::BTreeSet::new();
        let template_ids: Vec<String> = template_ids
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| {
                !t.is_empty()
                    && (t.starts_with("AthenaSeason:") || era.supports_template_id(t))
                    && seen.insert(t.clone())
            })
            .collect();
        ShopAiEntry {
            offer_id: format!("ProjectR_{section}_{entry_slug}"),
            dev_name: format!("ProjectR_{section}_{entry_slug}"),
            title: title.to_string(),
            description: description.to_string(),
            category: section.to_string(),
            template_ids,
            price_vbucks: price,
            ai_affinity_score: 1.0,
            bundle,
            lego_compatible: true,
        }
    };

    let mut daily: Vec<ShopAiEntry> = Vec::new();
    let mut weekly: Vec<ShopAiEntry> = Vec::new();
    let mut seasonal: Vec<ShopAiEntry> = Vec::new();
    let mut cursor = 0usize;

    for _ in 0..daily_cap {
        if let Some((template, name)) = cosmetics.get(cursor) {
            daily.push(make_entry(
                "Daily",
                template,
                name,
                &format!("Offline daily offer from build {build}"),
                vec![template.clone()],
                false,
            ));
            cursor += 1;
        } else {
            break;
        }
    }

    for asset in storefront_assets {
        if weekly.len() >= weekly_cap {
            break;
        }
        let mut templates: Vec<String> = Vec::new();
        if let Some(t) = asset.template_id.as_ref().filter(|t| !t.trim().is_empty()) {
            let t = t.trim().to_string();
            if era.supports_template_id(&t) {
                templates.push(t);
            }
        } else {
            // Bundle up to three upcoming era-valid cosmetics under this entry.
            for _ in 0..3 {
                if let Some((template, _)) = cosmetics.get(cursor) {
                    if era.supports_template_id(template) {
                        templates.push(template.clone());
                    }
                    cursor += 1;
                }
            }
        }
        let entry = make_entry(
            "Weekly",
            &asset.id,
            &asset.name,
            &format!("Offline storefront bundle from build {build}"),
            templates,
            true,
        );
        // Drop bundle wrapper headers with no valid grants.
        if !entry.template_ids.is_empty() {
            weekly.push(entry);
        }
    }
    while weekly.len() < weekly_cap {
        if let Some((template, name)) = cosmetics.get(cursor) {
            let entry = make_entry(
                "Weekly",
                template,
                name,
                &format!("Offline weekly offer from build {build}"),
                vec![template.clone()],
                false,
            );
            cursor += 1;
            if !entry.template_ids.is_empty() {
                weekly.push(entry);
            }
        } else {
            break;
        }
    }

    for asset in pass_assets {
        if seasonal.len() >= seasonal_cap {
            break;
        }
        let template = asset
            .template_id
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("AthenaSeason:{}", asset.id));
        seasonal.push(make_entry(
            "Seasonal",
            &asset.id,
            &asset.name,
            &format!("Offline seasonal pass offer from build {build}"),
            vec![template],
            false,
        ));
    }
    while seasonal.len() < seasonal_cap {
        if let Some((template, name)) = cosmetics.get(cursor) {
            let entry = make_entry(
                "Seasonal",
                template,
                name,
                &format!("Offline seasonal offer from build {build}"),
                vec![template.clone()],
                false,
            );
            cursor += 1;
            if !entry.template_ids.is_empty() {
                seasonal.push(entry);
            }
        } else {
            break;
        }
    }

    // Keep the shop non-empty even for an empty source tree.
    if daily.is_empty() && weekly.is_empty() && seasonal.is_empty() {
        daily.push(make_entry(
            "Daily",
            "ProjectR_Starter_Outfit",
            "Project R Starter Outfit",
            "Offline fallback offer",
            vec!["AthenaCharacter:CID_001_Athena_Commando_F_Default".to_string()],
            false,
        ));
    }

    let nonce_suffix = if manual_nonce > 0 {
        format!("_m{manual_nonce}")
    } else {
        String::new()
    };
    let mut shop = ShopAiCatalog {
        rotation_id: format!(
            "projectr_offline_{}_{}{}",
            slug(build),
            slot_key,
            nonce_suffix
        ),
        generated_at: now,
        expires_at: slot.next_rotation_utc,
        curator_summary: format!(
            "Offline storefront for build {build} · slot {slot_key}{nonce_suffix} ({} offers)",
            daily.len() + weekly.len() + seasonal.len()
        ),
        featured: weekly,
        daily,
        curated_bundles: seasonal,
    };
    // 7-day-delayed FNCS Champion / Monthly Cup bundles rotate into the shop
    // with dynamic bundle discounting. Permanent Axe/Blade of Champions
    // templates are stripped by fncs::delayed_shop_entries.
    crate::fncs::inject_shop_entries(
        &mut shop,
        crate::fncs::delayed_shop_entries(now, build),
    );
    shop
}

pub fn generate_manifest_shop(
    config: &ProjectRConfig,
    manifest: &AutoUpdateManifest,
) -> ShopAiCatalog {
    let now = Utc::now();
    let slot = crate::shop::shop_slot(now, config.shop_ai.rotation_hour.min(23));
    generate_manifest_shop_at(config, manifest, now, &slot, 0)
}

fn storefront_offer_json(entry: &ShopAiEntry, tab: &str, priority: usize) -> serde_json::Value {
    let mut seen = std::collections::BTreeSet::new();
    let items: Vec<serde_json::Value> = entry
        .template_ids
        .iter()
        .filter(|template| !template.trim().is_empty() && seen.insert((*template).clone()))
        .map(|template| {
            let item_id = template
                .split_once(':')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| template.clone());
            json!({ "itemType": template, "itemId": item_id, "quantity": 1 })
        })
        .collect();
    let item_count = items.len();
    json!({
        "offerId": entry.offer_id,
        "devName": entry.dev_name,
        "offerType": "Static",
        "fulfillmentIds": [],
        "dailyLimit": -1,
        "weeklyLimit": -1,
        "monthlyLimit": 0,
        "categories": [],
        "prices": [{
            "currencyType": "VB",
            "price": entry.price_vbucks,
            "saleExpiration": "2099-12-31T23:59:59.999Z"
        }],
        "bannerText": entry.title,
        "tileSize": if entry.bundle { "Size_2_x_1" } else { "Size_1_x_1" },
        "quantityLimit": 0,
        "attributes": {
            "maxQuantity": 1,
            "tabId": tab,
            "sectionId": tab,
            "bundle": entry.bundle,
            "legoCompatible": entry.lego_compatible,
            "title": entry.title,
            "description": entry.description
        },
        "meta": {},
        "metaInfo": [],
        "displayPriority": priority,
        "sortPriority": priority,
        "groupPriority": 0,
        "items": items.clone(),
        "itemGrants": items,
        "itemCount": item_count,
        "item_count": item_count,
        "gifted": false,
        "refundable": false
    })
}

/// Convert the offline shop rotation into Fortnite's `/storefront/v2/catalog` JSON shape.
#[allow(dead_code)]
pub fn build_storefront_catalog(
    shop: &ShopAiCatalog,
    manifest: &AutoUpdateManifest,
) -> serde_json::Value {
    let era = project_r_shared::eras::EraCapabilities::for_version(&manifest.build_version);
    build_storefront_catalog_for_era(shop, manifest, &era)
}

/// Era-filtered catalog serialization. Every offer's `itemGrants` is
/// deduplicated, filtered by `EraCapabilities`, and `itemCount`/`item_count`
/// equals `itemGrants.len()` exactly. Offers with zero valid grants are
/// omitted (bundle wrapper headers never ship empty).
pub fn build_storefront_catalog_for_era(
    shop: &ShopAiCatalog,
    manifest: &AutoUpdateManifest,
    era: &project_r_shared::eras::EraCapabilities,
) -> serde_json::Value {
    let tabs: [(&str, &str, Vec<&ShopAiEntry>); 3] = [
        ("BRDailyStorefront", "Daily", shop.daily.iter().collect()),
        (
            "BRWeeklyStorefront",
            "Weekly",
            shop.featured.iter().collect(),
        ),
        (
            "SeasonalStorefront",
            "Seasonal",
            shop.curated_bundles.iter().collect(),
        ),
    ];
    let storefronts: Vec<serde_json::Value> = tabs
        .into_iter()
        .map(|(tab_id, tab_name, entries)| {
            let mut offers: Vec<serde_json::Value> = Vec::new();
            for e in entries {
                let valid_templates: Vec<String> = e
                    .template_ids
                    .iter()
                    .filter(|t| {
                        !t.trim().is_empty()
                            && (t.starts_with("AthenaSeason:") || era.supports_template_id(t))
                    })
                    .cloned()
                    .collect();
                if valid_templates.is_empty() {
                    continue;
                }
                let filtered = ShopAiEntry {
                    template_ids: valid_templates,
                    ..e.clone()
                };
                offers.push(storefront_offer_json(&filtered, tab_id, offers.len()));
            }
            let group = json!({
                "catalogGroupName": tab_name,
                "catalogGroupPriority": 0,
                "offers": offers.clone()
            });
            json!({
                "name": tab_id,
                "sectionId": tab_id,
                "catalogGroups": [group],
                "catalogEntries": offers.clone(),
                "offers": offers
            })
        })
        .collect();
    json!({
        "refreshIntervalHrs": 24,
        "dailyPurchaseHrs": 24,
        "expiration": shop.expires_at.to_rfc3339(),
        "storefronts": storefronts,
        "buildVersion": manifest.build_version,
        "rotationId": shop.rotation_id,
        "generatedAt": shop.generated_at,
    })
}

/// Extract the pass name and tier number from an offline pass-tier offer id.
pub fn parse_pass_tier_offer(offer_id: &str) -> Option<(String, u32)> {
    let lower = offer_id.trim().to_ascii_lowercase();
    let is_tier_offer = lower.contains("seasontier")
        || lower.contains("pass_tier")
        || lower.contains("projectr_pass_")
        || lower.starts_with("athenaseason:");
    if !is_tier_offer {
        return None;
    }
    let digits: String = lower
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let tier: u32 = digits.parse().ok()?;
    if tier == 0 || tier > 500 {
        return None;
    }
    let pass = if lower.contains("_og_") || lower.contains("ogpass") {
        "og"
    } else if lower.contains("_music_") || lower.contains("musicpass") {
        "music"
    } else if lower.contains("_lego_") || lower.contains("legopass") {
        "lego"
    } else {
        "battle"
    };
    Some((pass.to_string(), tier))
}

pub fn apply_match_reward(
    config: &ProjectRConfig,
    vault: &mut AccountVault,
    req: &MatchRewardRequest,
) -> MatchRewardResponse {
    let elimination_vbucks = (req.eliminations as i64) * config.economy.reward_per_elim;
    let win_vbucks = if req.victory_royale {
        config.economy.reward_per_win
    } else {
        0
    };
    let stw_vbucks = if req.mode == MatchRewardMode::SaveTheWorld && req.stw_mission_completed {
        config.economy.reward_per_stw_mission
    } else {
        0
    };
    let creative_party_vbucks = match req.mode {
        MatchRewardMode::Creative | MatchRewardMode::PartyRoyale => {
            ((req.creative_minutes / 15) as i64) * config.economy.reward_per_creative_15m
        }
        _ => 0,
    };

    let vbucks_awarded = elimination_vbucks + win_vbucks + stw_vbucks + creative_party_vbucks;
    vault.vbucks += vbucks_awarded;

    let xp_gain = req.xp_earned.unwrap_or_else(|| {
        (req.eliminations as u64) * 500
            + if req.victory_royale { 5000 } else { 1000 }
            + if req.stw_mission_completed { 4000 } else { 0 }
    });
    vault.xp += xp_gain;
    let level_ups = (xp_gain / 80_000) as u32 + if xp_gain > 0 { 1 } else { 0 };
    vault.battle_pass_level = (vault.battle_pass_level + level_ups).clamp(1, 200);
    vault.battle_stars += level_ups * 5;

    // Advance quest counters.
    for quest in &mut vault.quests {
        if quest.completed {
            continue;
        }
        match quest.quest_id.as_str() {
            "Quest_Daily_Elims_v31_40" => {
                quest.current = (quest.current + req.eliminations).min(quest.target);
            }
            "Quest_Weekly_AbsoluteDoom_v31_40" => {
                quest.current = (quest.current + 1).min(quest.target);
            }
            "Quest_Milestone_TwinePeaks_145" if req.stw_mission_completed => {
                quest.current = (quest.current + 1).min(quest.target);
            }
            _ => {}
        }
        if quest.current >= quest.target {
            quest.completed = true;
            vault.vbucks += quest.vbucks_reward;
        }
    }

    if let Some(cc) = vault.profiles.get_mut("common_core") {
        if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
            mtx.quantity = vault.vbucks;
        }
        cc.rvn += 1;
        cc.command_revision += 1;
    }

    if let Some(athena) = vault.profiles.get_mut("athena") {
        if let Some(attrs) = athena
            .stats
            .get_mut("attributes")
            .and_then(|v| v.as_object_mut())
        {
            attrs.insert("level".to_string(), json!(vault.battle_pass_level));
            attrs.insert("book_level".to_string(), json!(vault.battle_pass_level));
            attrs.insert("xp".to_string(), json!(vault.xp));
            attrs.insert("battlestars".to_string(), json!(vault.battle_stars));
        }
        athena.rvn += 1;
        athena.command_revision += 1;
    }

    let hero_xp_awarded = req.hero_xp.unwrap_or(0);
    let venture_xp_awarded = req.venture_xp.unwrap_or(0);
    let mut schematics_awarded: Vec<String> = Vec::new();
    for raw in &req.schematics {
        let schematic = raw.trim();
        if schematic.is_empty()
            || schematic.len() > 160
            || !schematic
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
        {
            continue;
        }
        if !schematics_awarded.iter().any(|seen| seen == schematic) {
            schematics_awarded.push(schematic.to_string());
        }
    }
    let has_stw_grant =
        hero_xp_awarded > 0 || venture_xp_awarded > 0 || !schematics_awarded.is_empty();
    if has_stw_grant {
        vault.stw_hero_xp = vault.stw_hero_xp.saturating_add(hero_xp_awarded);
        vault.stw_venture_xp = vault.stw_venture_xp.saturating_add(venture_xp_awarded);
        for schematic in &schematics_awarded {
            if !vault.stw_schematics.iter().any(|seen| seen == schematic) {
                vault.stw_schematics.push(schematic.clone());
            }
        }
        if let Some(campaign) = vault.profiles.get_mut("campaign") {
            for schematic in &schematics_awarded {
                let entry = campaign
                    .items
                    .entry(schematic.clone())
                    .or_insert_with(|| McpItem {
                        template_id: schematic.clone(),
                        attributes: json!({
                            "level": 50,
                            "power_level": 130,
                            "item_seen": true,
                            "legacy_alterations": false,
                            "granted_by": req.reward_source.clone().unwrap_or_else(|| "ProjectR-GameServer".to_string())
                        }),
                        quantity: 0,
                    });
                entry.quantity = entry.quantity.saturating_add(1);
            }
            if let Some(attrs) = campaign
                .stats
                .get_mut("attributes")
                .and_then(|value| value.as_object_mut())
            {
                attrs.insert("hero_xp".to_string(), json!(vault.stw_hero_xp));
                attrs.insert("venture_xp".to_string(), json!(vault.stw_venture_xp));
                attrs.insert(
                    "hero_level".to_string(),
                    json!(1u64.saturating_add(vault.stw_hero_xp / 10_000)),
                );
                attrs.insert(
                    "venture_level".to_string(),
                    json!(1u64.saturating_add(vault.stw_venture_xp / 10_000)),
                );
                if req.msk_mythic_cache {
                    attrs.insert("msk_mythic_cache_claimed".to_string(), json!(true));
                }
            }
            campaign.rvn += 1;
            campaign.command_revision += 1;
            campaign.updated = Utc::now();
        }
    }

    MatchRewardResponse {
        account_id: vault.account_id.clone(),
        vbucks_awarded,
        new_vbucks_balance: vault.vbucks,
        new_battle_pass_level: vault.battle_pass_level,
        new_xp: vault.xp,
        breakdown: MatchRewardBreakdown {
            elimination_vbucks,
            win_vbucks,
            stw_vbucks,
            creative_party_vbucks,
        },
        hero_xp_awarded,
        venture_xp_awarded,
        schematics_awarded,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_r_shared::ProgressionMode;

    #[test]
    fn manifest_shop_has_dynamic_zero_price_tabs_and_purchase_works() {
        let config = ProjectRConfig::default();
        let mut vault = crate::catalog::build_default_vault(
            "tester",
            "Tester",
            ProgressionMode::UnlockAll,
            config.economy.starting_vbucks,
            config.economy.starting_return_tickets,
        );
        let mut manifest = AutoUpdateManifest {
            build_version: "45.00".to_string(),
            ..Default::default()
        };
        manifest.cosmetics.push(AutoAsset {
            id: "CID_9000_TestHero".to_string(),
            name: "CID_9000_TestHero".to_string(),
            kind: "AthenaCharacter".to_string(),
            template_id: Some("AthenaCharacter:CID_9000_TestHero".to_string()),
            path: "pakchunk0.pak".to_string(),
            source: "pak-strings".to_string(),
        });
        manifest.passes.push(AutoAsset {
            id: "AthenaSeasonItemDefinition_45".to_string(),
            name: "Season 45 Pass".to_string(),
            kind: "AthenaSeasonItemDefinition".to_string(),
            template_id: Some("AthenaSeason:Season45".to_string()),
            path: "pakchunk0.pak".to_string(),
            source: "pak-strings".to_string(),
        });
        let shop = generate_manifest_shop(&config, &manifest);
        let catalog = build_storefront_catalog(&shop, &manifest);
        let storefronts = catalog["storefronts"].as_array().unwrap();
        assert_eq!(storefronts.len(), 3);
        let names: Vec<&str> = storefronts
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect();
        assert!(names.contains(&"BRDailyStorefront"));
        assert!(names.contains(&"BRWeeklyStorefront"));
        assert!(names.iter().any(|n| n.to_lowercase().contains("season")));
        let first_offer = &storefronts[0]["catalogGroups"][0]["offers"][0];
        assert_eq!(first_offer["prices"][0]["price"], 0);
        assert_eq!(
            first_offer["items"][0]["itemType"],
            "AthenaCharacter:CID_9000_TestHero"
        );
        let daily_offer = shop.daily[0].clone();
        assert_eq!(
            daily_offer.offer_id,
            first_offer["offerId"].as_str().unwrap()
        );
        assert_eq!(daily_offer.price_vbucks, 0);
        let req = PurchaseCatalogRequest {
            offer_id: daily_offer.offer_id.clone(),
            currency: "VB".to_string(),
            expected_total_price: 0,
            game_context: None,
        };
        let receipt = execute_purchase(&mut vault, &shop, &req).unwrap();
        assert_eq!(receipt.total_mtx_paid, 0);
        assert!(vault.profiles["athena"]
            .items
            .contains_key("AthenaCharacter:CID_9000_TestHero"));
    }

    #[test]
    fn catalog_counts_equal_era_filtered_unique_item_grants() {
        let config = ProjectRConfig::default();
        let mut manifest = AutoUpdateManifest {
            build_version: "12.41".to_string(),
            ..Default::default()
        };
        for (id, kind, template) in [
            (
                "CID_9100_LegacyHero",
                "AthenaCharacter",
                "AthenaCharacter:CID_9100_LegacyHero",
            ),
            (
                "CID_9100_LegacyHeroDup",
                "AthenaCharacter",
                "AthenaCharacter:CID_9100_LegacyHero",
            ),
            (
                "Shoes_UnsupportedKicks",
                "CosmeticShoes",
                "CosmeticShoes:Shoes_UnsupportedKicks",
            ),
            (
                "JamTrack_Unsupported",
                "SparksSong",
                "SparksSong:JamTrack_Unsupported",
            ),
            ("EmptyTemplate", "AthenaCharacter", ""),
        ] {
            manifest.cosmetics.push(AutoAsset {
                id: id.to_string(),
                name: id.to_string(),
                kind: kind.to_string(),
                template_id: Some(template.to_string()),
                path: "pakchunk0.pak".to_string(),
                source: "pak-strings".to_string(),
            });
        }
        // Storefront header with unsupported explicit template must be dropped.
        manifest.storefront.push(AutoAsset {
            id: "Header_UnsupportedKicks".to_string(),
            name: "Kicks Bundle".to_string(),
            kind: "Storefront".to_string(),
            template_id: Some("CosmeticShoes:Shoes_UnsupportedKicks".to_string()),
            path: "pakchunk0.pak".to_string(),
            source: "pak-strings".to_string(),
        });
        let shop = generate_manifest_shop(&config, &manifest);
        let era = project_r_shared::eras::EraCapabilities::for_version("12.41");
        let catalog = build_storefront_catalog_for_era(&shop, &manifest, &era);
        let mut total_offers = 0usize;
        for tab in catalog["storefronts"].as_array().expect("storefronts") {
            let offers = tab["offers"].as_array().expect("offers");
            assert_eq!(
                offers.len(),
                tab["catalogEntries"].as_array().unwrap().len()
            );
            for offer in offers {
                total_offers += 1;
                let grants = offer["itemGrants"].as_array().expect("itemGrants");
                let items = offer["items"].as_array().expect("items");
                assert!(!grants.is_empty(), "empty grant offer {}", offer["offerId"]);
                assert_eq!(offer["itemCount"].as_u64(), Some(grants.len() as u64));
                assert_eq!(offer["item_count"].as_u64(), Some(grants.len() as u64));
                assert_eq!(items.len(), grants.len());
                let mut seen = std::collections::BTreeSet::new();
                for grant in grants {
                    let tid = grant["itemType"].as_str().expect("itemType");
                    assert!(!tid.is_empty());
                    assert!(!tid.contains("CosmeticShoes") && !tid.contains("SparksSong"));
                    assert!(tid.starts_with("AthenaSeason:") || era.supports_template_id(tid));
                    assert!(seen.insert(tid.to_string()), "duplicate template {tid}");
                }
            }
        }
        assert!(total_offers > 0);
        let json = serde_json::to_string(&catalog).unwrap();
        assert!(!json.contains("Shoes_UnsupportedKicks"));
        assert!(!json.contains("JamTrack_Unsupported"));
    }

    #[test]
    fn manifest_shop_changes_per_slot_and_manual_rotation() {
        let config = ProjectRConfig::default();
        let manifest = AutoUpdateManifest {
            build_version: "45.00".to_string(),
            ..Default::default()
        };
        let now = Utc::now();
        let slot_a = crate::shop::shop_slot_with_offset(now, 20, 0);
        let slot_b = crate::shop::ShopSlot {
            slot_key: "2099-01-02".to_string(),
            rotation_hour_local: 20,
            opens_at_utc: slot_a.opens_at_utc + Duration::days(1),
            next_rotation_utc: slot_a.next_rotation_utc + Duration::days(1),
        };
        let first = generate_manifest_shop_at(&config, &manifest, now, &slot_a, 0);
        let repeat = generate_manifest_shop_at(&config, &manifest, now, &slot_a, 0);
        let next_slot = generate_manifest_shop_at(&config, &manifest, now, &slot_b, 0);
        let manual = generate_manifest_shop_at(&config, &manifest, now, &slot_a, 1);
        let signature = |shop: &ShopAiCatalog| -> Vec<String> {
            shop.daily
                .iter()
                .chain(shop.featured.iter())
                .chain(shop.curated_bundles.iter())
                .flat_map(|entry| entry.template_ids.clone())
                .collect()
        };
        assert_eq!(signature(&first), signature(&repeat));
        assert!(first.rotation_id.contains(&slot_a.slot_key));
        assert!(first.rotation_id != manual.rotation_id);
        assert!(manual.rotation_id.ends_with("_m1"));
        assert_ne!(signature(&first), signature(&next_slot));
        assert_ne!(signature(&first), signature(&manual));
        assert_eq!(first.expires_at, slot_a.next_rotation_utc);
        assert_eq!(manual.expires_at, slot_a.next_rotation_utc);
    }

    #[test]
    fn pass_tier_offer_ids_are_detected() {
        assert_eq!(
            parse_pass_tier_offer("SeasonTier_12"),
            Some(("battle".to_string(), 12))
        );
        assert_eq!(
            parse_pass_tier_offer("AthenaSeason:SeasonTier_OG_5"),
            Some(("og".to_string(), 5))
        );
        assert_eq!(
            parse_pass_tier_offer("ProjectR_Pass_music_7"),
            Some(("music".to_string(), 7))
        );
        assert_eq!(parse_pass_tier_offer("ProjectR_Daily_cid_123"), None);
    }
}
