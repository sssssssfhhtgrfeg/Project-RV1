use chrono::{Duration, Utc};
use project_r_shared::auto_update::{AutoAsset, AutoUpdateManifest};
use project_r_shared::{
    AccountVault, MatchRewardBreakdown, MatchRewardMode, MatchRewardRequest, MatchRewardResponse,
    McpItem, ProjectRConfig, PurchaseCatalogRequest, PurchaseHistoryEntry, RefundMtxRequest,
    ShopAiCatalog, ShopAiEntry,
};
use serde_json::json;
use uuid::Uuid;

pub fn generate_shop_rotation(config: &ProjectRConfig, vault: &AccountVault) -> ShopAiCatalog {
    let now = Utc::now();
    let day_seed = now.format("%Y-%m-%d").to_string();
    let expires_at = now + Duration::hours(config.shop_ai.rotation_hours as i64);

    let pool = vec![
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_doom_bundle"),
            dev_name: "ProjectR_ShopAI_DoomBundle".to_string(),
            title: "Latverian Sovereign Bundle".to_string(),
            description: "AI-curated v31.40 seasonal bundle with LEGO compatibility.".to_string(),
            category: "CuratedBundle".to_string(),
            template_ids: vec![
                "AthenaCharacter:CID_C5S4_Doom_Armor".to_string(),
                "AthenaItemWrap:Wrap_C5S4_ArcaneForge".to_string(),
                "AthenaMusicPack:MusicPack_C5S4_AbsoluteDoom".to_string(),
            ],
            price_vbucks: 2400,
            ai_affinity_score: 0.98,
            bundle: true,
            lego_compatible: true,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_gwenpool"),
            dev_name: "ProjectR_ShopAI_Gwenpool".to_string(),
            title: "Gwenpool Backport Outfit".to_string(),
            description: "Backported v31.40 outfit with Super Styles & LEGO style.".to_string(),
            category: "Featured".to_string(),
            template_ids: vec!["AthenaCharacter:CID_C5S4_Gwenpool_Backport".to_string()],
            price_vbucks: 1500,
            ai_affinity_score: 0.95,
            bundle: false,
            lego_compatible: true,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_renegade"),
            dev_name: "ProjectR_ShopAI_Renegade".to_string(),
            title: "Renegade Raider (Vault Archive)".to_string(),
            description: "Classic Season 1 Beta preservation pick.".to_string(),
            category: "Featured".to_string(),
            template_ids: vec!["AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider".to_string()],
            price_vbucks: 1200,
            ai_affinity_score: 0.93,
            bundle: false,
            lego_compatible: true,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_raiders_revenge"),
            dev_name: "ProjectR_ShopAI_Teslacoil".to_string(),
            title: "Raider's Revenge".to_string(),
            description: "Classic Beta harvesting tool selected by ProjectR-ShopAI.".to_string(),
            category: "Daily".to_string(),
            template_ids: vec!["AthenaPickaxe:Pickaxe_ID_013_Teslacoil".to_string()],
            price_vbucks: 1500,
            ai_affinity_score: 0.91,
            bundle: false,
            lego_compatible: false,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_floss"),
            dev_name: "ProjectR_ShopAI_Floss".to_string(),
            title: "Floss".to_string(),
            description: "Classic emote matched to your locker profile.".to_string(),
            category: "Daily".to_string(),
            template_ids: vec!["AthenaDance:EID_Floss".to_string()],
            price_vbucks: 500,
            ai_affinity_score: 0.89,
            bundle: false,
            lego_compatible: true,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_octane"),
            dev_name: "ProjectR_ShopAI_Octane".to_string(),
            title: "Octane Classic + Gold OEM Wheels".to_string(),
            description: "Rocket Racing & Battle Royale vehicle bundle.".to_string(),
            category: "CuratedBundle".to_string(),
            template_ids: vec![
                "VehicleCosmetics_Body:CarBody_Octane_Classic".to_string(),
                "VehicleCosmetics_Wheel:Wheel_OEM_Gold".to_string(),
            ],
            price_vbucks: 1800,
            ai_affinity_score: 0.87,
            bundle: true,
            lego_compatible: false,
        },
        ShopAiEntry {
            offer_id: format!("shopai_{day_seed}_jam_track"),
            dev_name: "ProjectR_ShopAI_JamTrack".to_string(),
            title: "Project R Anthem (Jam Track)".to_string(),
            description: "Playable Festival Jam Track & Lobby Mix.".to_string(),
            category: "Daily".to_string(),
            template_ids: vec!["SparksSong:JamTrack_ProjectR_Anthem_v31_40".to_string()],
            price_vbucks: 500,
            ai_affinity_score: 0.86,
            bundle: false,
            lego_compatible: false,
        },
    ];

    let featured: Vec<ShopAiEntry> = pool
        .iter()
        .filter(|e| e.category == "Featured")
        .cloned()
        .collect();
    let daily: Vec<ShopAiEntry> = pool
        .iter()
        .filter(|e| e.category == "Daily")
        .cloned()
        .collect();
    let curated_bundles: Vec<ShopAiEntry> = pool
        .iter()
        .filter(|e| e.category == "CuratedBundle")
        .cloned()
        .collect();

    ShopAiCatalog {
        rotation_id: format!("projectr_shopai_{day_seed}"),
        generated_at: now,
        expires_at,
        curator_summary: format!(
            "Offline ProjectR-ShopAI rotation for {} (Balance: {} V-Bucks)",
            vault.display_name, vault.vbucks
        ),
        featured,
        daily,
        curated_bundles,
    }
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

    if req.expected_total_price >= 0 && req.expected_total_price != offer.price_vbucks {
        return Err(format!(
            "Price mismatch for {}: expected {}, actual {}",
            offer.offer_id, req.expected_total_price, offer.price_vbucks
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

    if let Some(athena) = vault.profiles.get_mut("athena") {
        for tid in &offer.template_ids {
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
        template_ids: offer.template_ids,
        total_mtx_paid: offer.price_vbucks,
        purchased_at: now,
        refunded: false,
        free_undo_eligible_until: now + Duration::hours(24),
    };
    vault.purchase_history.push(entry.clone());
    Ok(entry)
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
            return Err("No Return Tickets remaining and purchase is outside free undo window.".to_string());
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
        if let Some(attrs) = cc.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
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
        "AthenaCharacter" | "AthenaBackpack" | "AthenaPickaxe" | "AthenaDance"
        | "AthenaItemWrap" | "AthenaGlider" | "AthenaSkyDiveContrail" | "CosmeticShoes"
        | "SparksSong" | "CosmeticCompanion" => kind,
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
pub fn generate_manifest_shop(
    config: &ProjectRConfig,
    _vault: &AccountVault,
    manifest: &AutoUpdateManifest,
) -> ShopAiCatalog {
    let now = Utc::now();
    let price = config.offline_shop.effective_price();
    let daily_cap = config.offline_shop.daily_offers.max(1);
    let weekly_cap = config.offline_shop.weekly_offers.max(1);
    let seasonal_cap = config.offline_shop.seasonal_offers.max(1);
    let build = if manifest.build_version.trim().is_empty() {
        config.project.build_version.as_str()
    } else {
        manifest.build_version.trim()
    };

    // Newest discovered cosmetics first, then built-in catalog entries.
    let mut cosmetics: Vec<(String, String)> = Vec::new();
    let mut seen_templates = std::collections::BTreeSet::new();
    for asset in &manifest.cosmetics {
        let template = template_for_cosmetic(asset);
        if seen_templates.insert(template.clone()) {
            cosmetics.push((template, asset.name.clone()));
        }
    }
    for seed in crate::catalog::preseeded_cosmetic_catalog() {
        if seen_templates.insert(seed.template_id.to_string()) {
            let name = seed
                .template_id
                .split_once(':')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| seed.template_id.to_string());
            cosmetics.push((seed.template_id.to_string(), name));
        }
    }

    let make_entry = |section: &str, offer_suffix: &str, title: &str, description: &str, template_ids: Vec<String>, bundle: bool| -> ShopAiEntry {
        let entry_slug = slug(offer_suffix);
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

    for asset in &manifest.storefront {
        if weekly.len() >= weekly_cap {
            break;
        }
        let mut templates: Vec<String> = Vec::new();
        if let Some(t) = asset.template_id.as_ref().filter(|t| !t.trim().is_empty()) {
            templates.push(t.trim().to_string());
        } else {
            // Bundle up to three upcoming cosmetics under this storefront entry.
            for _ in 0..3 {
                if let Some((template, _)) = cosmetics.get(cursor) {
                    templates.push(template.clone());
                    cursor += 1;
                }
            }
        }
        weekly.push(make_entry(
            "Weekly",
            &asset.id,
            &asset.name,
            &format!("Offline storefront bundle from build {build}"),
            templates,
            true,
        ));
    }
    while weekly.len() < weekly_cap {
        if let Some((template, name)) = cosmetics.get(cursor) {
            weekly.push(make_entry(
                "Weekly",
                template,
                name,
                &format!("Offline weekly offer from build {build}"),
                vec![template.clone()],
                false,
            ));
            cursor += 1;
        } else {
            break;
        }
    }

    for asset in &manifest.passes {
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
            seasonal.push(make_entry(
                "Seasonal",
                template,
                name,
                &format!("Offline seasonal offer from build {build}"),
                vec![template.clone()],
                false,
            ));
            cursor += 1;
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

    ShopAiCatalog {
        rotation_id: format!("projectr_offline_{}_manifest", slug(build)),
        generated_at: now,
        expires_at: now + Duration::hours(24),
        curator_summary: format!("Offline storefront for build {build} ({} offers)", daily.len() + weekly.len() + seasonal.len()),
        featured: weekly,
        daily,
        curated_bundles: seasonal,
    }
}

fn storefront_offer_json(entry: &ShopAiEntry, tab: &str, priority: usize) -> serde_json::Value {
    let items: Vec<serde_json::Value> = entry
        .template_ids
        .iter()
        .map(|template| {
            let item_id = template
                .split_once(':')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| template.clone());
            json!({ "itemType": template, "itemId": item_id, "quantity": 1 })
        })
        .collect();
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
        "items": items,
        "gifted": false,
        "refundable": false
    })
}

/// Convert the offline shop rotation into Fortnite's `/storefront/v2/catalog` JSON shape.
pub fn build_storefront_catalog(shop: &ShopAiCatalog, manifest: &AutoUpdateManifest) -> serde_json::Value {
    let tabs: [(&str, &str, Vec<&ShopAiEntry>); 3] = [
        (
            "BRDailyStorefront",
            "Daily",
            shop.daily.iter().collect(),
        ),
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
            let offers: Vec<serde_json::Value> = entries
                .iter()
                .enumerate()
                .map(|(i, e)| storefront_offer_json(e, tab_id, i))
                .collect();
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
        "expiration": (Utc::now() + Duration::hours(24)).to_rfc3339(),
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
        if let Some(attrs) = athena.stats.get_mut("attributes").and_then(|v| v.as_object_mut()) {
            attrs.insert("level".to_string(), json!(vault.battle_pass_level));
            attrs.insert("book_level".to_string(), json!(vault.battle_pass_level));
            attrs.insert("xp".to_string(), json!(vault.xp));
            attrs.insert("battlestars".to_string(), json!(vault.battle_stars));
        }
        athena.rvn += 1;
        athena.command_revision += 1;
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
        let shop = generate_manifest_shop(&config, &vault, &manifest);
        let catalog = build_storefront_catalog(&shop, &manifest);
        let storefronts = catalog["storefronts"].as_array().unwrap();
        assert_eq!(storefronts.len(), 3);
        let names: Vec<&str> = storefronts.iter().filter_map(|s| s["name"].as_str()).collect();
        assert!(names.contains(&"BRDailyStorefront"));
        assert!(names.contains(&"BRWeeklyStorefront"));
        assert!(names.iter().any(|n| n.to_lowercase().contains("season")));
        let first_offer = &storefronts[0]["catalogGroups"][0]["offers"][0];
        assert_eq!(first_offer["prices"][0]["price"], 0);
        assert_eq!(first_offer["items"][0]["itemType"], "AthenaCharacter:CID_9000_TestHero");
        let daily_offer = shop.daily[0].clone();
        assert_eq!(daily_offer.offer_id, first_offer["offerId"].as_str().unwrap());
        assert_eq!(daily_offer.price_vbucks, 0);
        let req = PurchaseCatalogRequest {
            offer_id: daily_offer.offer_id.clone(),
            currency: "VB".to_string(),
            expected_total_price: 0,
            game_context: None,
        };
        let receipt = execute_purchase(&mut vault, &shop, &req).unwrap();
        assert_eq!(receipt.total_mtx_paid, 0);
        assert!(vault.profiles["athena"].items.contains_key("AthenaCharacter:CID_9000_TestHero"));
    }

    #[test]
    fn pass_tier_offer_ids_are_detected() {
        assert_eq!(parse_pass_tier_offer("SeasonTier_12"), Some(("battle".to_string(), 12)));
        assert_eq!(parse_pass_tier_offer("AthenaSeason:SeasonTier_OG_5"), Some(("og".to_string(), 5)));
        assert_eq!(parse_pass_tier_offer("ProjectR_Pass_music_7"), Some(("music".to_string(), 7)));
        assert_eq!(parse_pass_tier_offer("ProjectR_Daily_cid_123"), None);
    }
}
