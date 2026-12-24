use chrono::{Duration, Utc};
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

pub fn calculate_offer_price(vault: &AccountVault, offer: &ShopAiEntry) -> (i64, usize, usize) {
    let total = offer.template_ids.len();
    if total == 0 {
        return (offer.price_vbucks.max(0), 0, 0);
    }
    let athena_items = vault.profiles.get("athena").map(|p| &p.items);
    let owned_count = offer
        .template_ids
        .iter()
        .filter(|tid| {
            athena_items
                .map(|items| items.contains_key(tid.as_str()))
                .unwrap_or(false)
        })
        .count();

    if owned_count >= total {
        return (0, owned_count, total);
    }
    if !offer.bundle || owned_count == 0 {
        return (offer.price_vbucks.max(0), owned_count, total);
    }

    let remaining = (total - owned_count) as i64;
    let prorated = (offer.price_vbucks.max(0) * remaining) / (total as i64);
    (prorated.max(0), owned_count, total)
}

pub fn execute_purchase(
    vault: &mut AccountVault,
    catalog: &ShopAiCatalog,
    req: &PurchaseCatalogRequest,
) -> Result<PurchaseHistoryEntry, String> {
    let offer = find_offer(catalog, &req.offer_id)
        .ok_or_else(|| format!("Offer not found in ShopAI catalog: {}", req.offer_id))?;

    let (effective_price, owned_count, total_count) = calculate_offer_price(vault, &offer);
    if total_count > 0 && owned_count >= total_count {
        return Err(format!("All items in {} are already owned.", offer.offer_id));
    }

    if req.expected_total_price != effective_price {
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
        total_mtx_paid: effective_price,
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
    use crate::catalog::build_default_vault;
    use project_r_shared::ProgressionMode;

    #[test]
    fn partial_bundle_purchase_deducts_owned_items() {
        let mut vault = build_default_vault(
            "test_fresh_account",
            "FreshTester",
            ProgressionMode::Progression,
            5000,
            3,
        );
        let cfg = ProjectRConfig::default();
        let catalog = generate_shop_rotation(&cfg, &vault);
        let bundle = catalog
            .curated_bundles
            .iter()
            .find(|b| b.template_ids.len() == 3)
            .expect("3-item bundle present");

        // Grant 1 of the 3 bundle items to simulate partial ownership.
        if let Some(athena) = vault.profiles.get_mut("athena") {
            let owned_id = bundle.template_ids[0].clone();
            athena.items.insert(
                owned_id.clone(),
                McpItem {
                    template_id: owned_id,
                    attributes: json!({ "item_seen": true }),
                    quantity: 1,
                },
            );
        }

        let (prorated, owned_count, total_count) = calculate_offer_price(&vault, bundle);
        assert_eq!(owned_count, 1);
        assert_eq!(total_count, 3);
        assert_eq!(prorated, (bundle.price_vbucks * 2) / 3);

        let receipt = execute_purchase(
            &mut vault,
            &catalog,
            &PurchaseCatalogRequest {
                offer_id: bundle.offer_id.clone(),
                purchase_quantity: 1,
                currency: "MtxCurrency".to_string(),
                currency_sub_type: "".to_string(),
                expected_total_price: prorated,
                game_context: "".to_string(),
            },
        )
        .expect("partial bundle purchase should succeed");

        assert_eq!(receipt.total_mtx_paid, prorated);
        assert_eq!(vault.vbucks, 5000 - prorated);
    }
}
