use chrono::Utc;
use project_r_shared::{
    AccountVault, LockerV4Loadout, LockerV4SlotEntry, LockerV4Slots, McpItem, McpProfile,
    McpProfileId, ProgressionMode, QuestCategory, QuestProgress, StwMissionNode, VariantSelection,
};
use serde_json::json;
use std::collections::BTreeMap;

pub struct CatalogEntrySeed {
    pub template_id: &'static str,
    pub era: &'static str,
    pub variants: Vec<(&'static str, &'static str, Vec<&'static str>)>,
    pub extra_attributes: serde_json::Value,
}

pub fn preseeded_cosmetic_catalog() -> Vec<CatalogEntrySeed> {
    vec![
        // 2011–2017 Alpha / Online Test (OT1–OT11) / Beta / Founder exclusives
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_001_Athena_Commando_F_Default",
            era: "Alpha_OT1",
            variants: vec![],
            extra_attributes: json!({ "era": "2011_2017_OT1", "favorite": false }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_Alpha_OT3_Recon_Specialist",
            era: "Alpha_OT3",
            variants: vec![],
            extra_attributes: json!({ "era": "OT3", "lego_style": "Juno_OT3_Recon" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_Alpha_OT6_Outlander_Prototype",
            era: "Alpha_OT6",
            variants: vec![],
            extra_attributes: json!({ "era": "OT6", "lego_style": "Juno_OT6_Outlander" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_Alpha_OT11_Constructor_Vanguard",
            era: "Alpha_OT11",
            variants: vec![],
            extra_attributes: json!({ "era": "OT11", "lego_style": "Juno_OT11_Constructor" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaGlider:Glider_Founder_Umbrella",
            era: "Founder_2017",
            variants: vec![],
            extra_attributes: json!({ "era": "Founder" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_017_Athena_Commando_M_AerialAssault",
            era: "Season1_Beta",
            variants: vec![],
            extra_attributes: json!({ "lego_style": "Juno_CID_017_Aerial" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider",
            era: "Season1_Beta",
            variants: vec![("Material", "Checkered", vec!["Default", "Checkered"])],
            extra_attributes: json!({ "lego_style": "Juno_CID_028_Renegade" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_035_Athena_Commando_M_Medieval",
            era: "Season2_BlackKnight",
            variants: vec![],
            extra_attributes: json!({ "lego_style": "Juno_CID_035_BlackKnight" }),
        },
        // 100% Scratched 8-Ball
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_563_Athena_Commando_M_8Ball",
            era: "Chapter2_Season1",
            variants: vec![(
                "Corrupted",
                "100_Scratched",
                vec!["Base", "White", "Gold", "100_Scratched"],
            )],
            extra_attributes: json!({
                "corruption_level": 100,
                "scratched_percent": 100,
                "lego_style": "Juno_CID_563_8Ball"
            }),
        },
        // 100% Solid Gold Peely (Level 350) & Midas
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold",
            era: "Chapter2_Season2",
            variants: vec![(
                "Progressive",
                "Stage4_SolidGold",
                vec!["Stage1", "Stage2", "Stage3", "Stage4_SolidGold"],
            )],
            extra_attributes: json!({ "level": 350, "lego_style": "Juno_CID_690_Midas" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold",
            era: "Chapter2_Season2",
            variants: vec![(
                "Progressive",
                "SolidGold_Level350",
                vec!["Base", "Tuxedo", "GoldenTip", "SolidGold_Level350"],
            )],
            extra_attributes: json!({
                "solid_gold_level": 350,
                "gold_progress_percent": 100,
                "lego_style": "Juno_CID_694_AgentPeely"
            }),
        },
        // Chapter 5 Season 4 (v31.40) + Super Levels + Backported Cosmetics
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_C5S4_Doom_Armor",
            era: "Chapter5_Season4_v31_40",
            variants: vec![(
                "SuperLevel",
                "Doom_Pandora_Super",
                vec!["Default", "Pandora", "Doom_Pandora_Super"],
            )],
            extra_attributes: json!({ "super_level": 200, "lego_style": "Juno_C5S4_Doom" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_C5S4_WarMachine_MK2",
            era: "Chapter5_Season4_v31_40",
            variants: vec![(
                "SuperLevel",
                "IronPatriot_Super",
                vec!["Default", "IronPatriot", "IronPatriot_Super"],
            )],
            extra_attributes: json!({ "super_level": 200, "lego_style": "Juno_C5S4_WarMachine" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaCharacter:CID_C5S4_Gwenpool_Backport",
            era: "Chapter5_Season4_v31_40",
            variants: vec![(
                "Style",
                "DarkGwen_Super",
                vec!["Pink", "DarkGwen", "DarkGwen_Super"],
            )],
            extra_attributes: json!({ "backported": true, "lego_style": "Juno_C5S4_Gwenpool" }),
        },
        CatalogEntrySeed {
            template_id: "AthenaPickaxe:Pickaxe_ID_013_Teslacoil",
            era: "Season1_Beta",
            variants: vec![],
            extra_attributes: json!({ "raiders_revenge": true }),
        },
        CatalogEntrySeed {
            template_id: "AthenaPickaxe:DefaultPickaxe",
            era: "Base",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "AthenaGlider:DefaultGlider",
            era: "Base",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "AthenaSkyDiveContrail:Contrail_C5S4_Latverian_Energy",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "AthenaDance:EID_Floss",
            era: "Season2",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "AthenaItemWrap:Wrap_C5S4_ArcaneForge",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "AthenaMusicPack:MusicPack_C5S4_AbsoluteDoom",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({}),
        },
        // Rocket Racing / Cars
        CatalogEntrySeed {
            template_id: "VehicleCosmetics_Body:CarBody_Octane_Classic",
            era: "Chapter5_Racing",
            variants: vec![("Paint", "TitaniumWhite", vec!["Stock", "TitaniumWhite", "Gold"])],
            extra_attributes: json!({ "vehicle_class": "SportsCar" }),
        },
        CatalogEntrySeed {
            template_id: "VehicleCosmetics_Wheel:Wheel_OEM_Gold",
            era: "Chapter5_Racing",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "VehicleCosmetics_Booster:Boost_Nitrous_Doom",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({}),
        },
        // Fortnite Festival Instruments & Jam Tracks
        CatalogEntrySeed {
            template_id: "SparksGuitar:Sparks_Guitar_Classic",
            era: "Chapter5_Festival",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "SparksBass:Sparks_Bass_Latveria",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "SparksDrums:Sparks_Drums_Titanium",
            era: "Chapter5_Festival",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "SparksMic:Sparks_Mic_StagePro",
            era: "Chapter5_Festival",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "SparksKeyboard:Sparks_Keytar_SynthWave",
            era: "Chapter5_Festival",
            variants: vec![],
            extra_attributes: json!({}),
        },
        CatalogEntrySeed {
            template_id: "SparksSong:JamTrack_ProjectR_Anthem_v31_40",
            era: "Chapter5_Season4_v31_40",
            variants: vec![],
            extra_attributes: json!({ "bpm": 128, "key": "Am" }),
        },
    ]
}

pub fn preseeded_stw_144_schematics() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Schematic:SID_Assault_Nocturno_R_Ore_T05", "Nocturno"),
        ("Schematic:SID_Assault_GraveDigger_R_Ore_T05", "Grave Digger"),
        ("Schematic:SID_Launcher_StormKing_WRATH_T05", "Storm King's Wrath"),
        ("Schematic:SID_Sword_StormKing_RAVAGER_T05", "Storm King's Ravager"),
        ("Schematic:SID_Pistol_StormKing_ONSLAUGHT_T05", "Storm King's Onslaught"),
        ("Schematic:SID_Hardware_StormKing_FURY_T05", "Storm King's Fury"),
        ("Schematic:SID_Launcher_StormKing_SCOURGE_T05", "Storm King's Scourge"),
        ("Schematic:SID_Sniper_XenonBow_Crystal_T05", "Xenon Bow"),
        ("Schematic:SID_Sniper_VacuumTubeBow_Crystal_T05", "Vacuum Tube Bow"),
        ("Schematic:SID_Shotgun_PlasmaticDischarger_T05", "Plasmatic Discharger"),
        ("Schematic:SID_Trap_Floor_CeilingElectricField_T05", "Ceiling Electric Field"),
        ("Schematic:SID_Trap_Wall_Broadside_T05", "Broadside"),
        ("Schematic:SID_Trap_Floor_AntiAir_T05", "Anti-Air Trap"),
        ("Schematic:SID_Trap_Ceiling_DropTrap_T05", "Ceiling Drop Trap"),
    ]
}

pub fn preseeded_stw_missions() -> Vec<StwMissionNode> {
    vec![
        StwMissionNode {
            mission_guid: "STW_STONEWOOD_ATLAS_01".to_string(),
            theater_id: "theater0".to_string(),
            zone_name: "Stonewood".to_string(),
            mission_name: "Fight the Storm (PL 3)".to_string(),
            recommended_power_level: 3,
            vbucks_reward: 200,
            playable: true,
        },
        StwMissionNode {
            mission_guid: "STW_PLANKERTON_RTL_01".to_string(),
            theater_id: "theater1".to_string(),
            zone_name: "Plankerton".to_string(),
            mission_name: "Ride the Lightning (PL 40)".to_string(),
            recommended_power_level: 40,
            vbucks_reward: 200,
            playable: true,
        },
        StwMissionNode {
            mission_guid: "STW_CANNY_DELIVER_01".to_string(),
            theater_id: "theater2".to_string(),
            zone_name: "Canny Valley".to_string(),
            mission_name: "Deliver the Bomb (PL 70)".to_string(),
            recommended_power_level: 70,
            vbucks_reward: 200,
            playable: true,
        },
        StwMissionNode {
            mission_guid: "STW_TWINE_MSK_140".to_string(),
            theater_id: "theater2".to_string(),
            zone_name: "Twine Peaks".to_string(),
            mission_name: "Mythic Storm King (PL 140)".to_string(),
            recommended_power_level: 140,
            vbucks_reward: 200,
            playable: true,
        },
        StwMissionNode {
            mission_guid: "STW_TWINE_CAT4_160".to_string(),
            theater_id: "theater2".to_string(),
            zone_name: "Twine Peaks".to_string(),
            mission_name: "Category 4 Fight the Storm (PL 160)".to_string(),
            recommended_power_level: 160,
            vbucks_reward: 200,
            playable: true,
        },
    ]
}

pub fn preseeded_quests() -> Vec<QuestProgress> {
    vec![
        QuestProgress {
            quest_id: "Quest_Daily_Elims_v31_40".to_string(),
            category: QuestCategory::Daily,
            title: "Eliminate Opponents (Offline Match)".to_string(),
            current: 0,
            target: 10,
            xp_reward: 15000,
            vbucks_reward: 100,
            completed: false,
        },
        QuestProgress {
            quest_id: "Quest_Weekly_AbsoluteDoom_v31_40".to_string(),
            category: QuestCategory::Weekly,
            title: "Complete Battle Royale or Reload Matches".to_string(),
            current: 0,
            target: 3,
            xp_reward: 45000,
            vbucks_reward: 250,
            completed: false,
        },
        QuestProgress {
            quest_id: "Quest_Milestone_TwinePeaks_145".to_string(),
            category: QuestCategory::Milestone,
            title: "Defend Twine Peaks Storm Shield / Missions".to_string(),
            current: 0,
            target: 5,
            xp_reward: 80000,
            vbucks_reward: 500,
            completed: false,
        },
    ]
}

pub fn build_default_vault(
    account_id: &str,
    display_name: &str,
    mode: ProgressionMode,
    starting_vbucks: i64,
    starting_tickets: u32,
) -> AccountVault {
    let now = Utc::now();
    let effective_vbucks = if mode == ProgressionMode::UnlockAll {
        starting_vbucks.max(1_000_000)
    } else {
        starting_vbucks
    };
    let effective_tickets = if mode == ProgressionMode::UnlockAll {
        starting_tickets.max(3)
    } else {
        starting_tickets
    };
    let mut profiles = BTreeMap::new();

    for profile_id in McpProfileId::all() {
        let mut items = BTreeMap::new();
        let stats = match profile_id {
            McpProfileId::Athena => {
                if mode == ProgressionMode::UnlockAll {
                    for seed in preseeded_cosmetic_catalog() {
                        let variants: Vec<VariantSelection> = seed
                            .variants
                            .iter()
                            .map(|(ch, active, owned)| VariantSelection {
                                channel: (*ch).to_string(),
                                active: (*active).to_string(),
                                owned: owned.iter().map(|s| (*s).to_string()).collect(),
                            })
                            .collect();
                        let mut attrs = seed.extra_attributes.clone();
                        if let Some(obj) = attrs.as_object_mut() {
                            obj.insert("item_seen".to_string(), json!(true));
                            obj.insert("variants".to_string(), json!(variants));
                        }
                        items.insert(
                            seed.template_id.to_string(),
                            McpItem {
                                template_id: seed.template_id.to_string(),
                                attributes: attrs,
                                quantity: 1,
                            },
                        );
                    }
                }
                let default_char = if mode == ProgressionMode::UnlockAll {
                    "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold"
                } else {
                    "AthenaCharacter:CID_001_Athena_Commando_F_Default"
                };
                items.insert(
                    "CosmeticLocker:cosmeticlocker_athena".to_string(),
                    McpItem {
                        template_id: "CosmeticLocker:cosmeticlocker_athena".to_string(),
                        attributes: json!({
                            "locker_name": "Project R Legacy Loadout",
                            "locker_slots_data": {
                                "slots": {
                                    "Character": { "items": [default_char], "activeVariants": [] },
                                    "Backpack": { "items": [""], "activeVariants": [] },
                                    "Pickaxe": { "items": ["AthenaPickaxe:DefaultPickaxe"], "activeVariants": [] },
                                    "Glider": { "items": ["AthenaGlider:DefaultGlider"], "activeVariants": [] },
                                    "SkyDiveContrail": { "items": [""], "activeVariants": [] },
                                    "Dance": { "items": ["AthenaDance:EID_Floss", "", "", "", "", ""], "activeVariants": [] },
                                    "ItemWrap": { "items": ["", "", "", "", "", "", ""], "activeVariants": [] },
                                    "MusicPack": { "items": [""], "activeVariants": [] },
                                    "LoadingScreen": { "items": [""], "activeVariants": [] }
                                }
                            },
                            "use_count": 1,
                            "banner_icon_template": "StandardBanner1",
                            "banner_color_template": "DefaultColor1"
                        }),
                        quantity: 1,
                    },
                );
                json!({
                    "attributes": {
                        "season_num": 31,
                        "season_match_boost": 120,
                        "level": if mode == ProgressionMode::UnlockAll { 1000 } else { 1 },
                        "xp": if mode == ProgressionMode::UnlockAll { 80_000_000 } else { 0 },
                        "book_level": if mode == ProgressionMode::UnlockAll { 1000 } else { 1 },
                        "book_purchased": true,
                        "battlestars": if mode == ProgressionMode::UnlockAll { 9999 } else { 0 },
                        "solid_gold_peely_level": if mode == ProgressionMode::UnlockAll { 350 } else { 0 },
                        "scratched_8ball_percent": if mode == ProgressionMode::UnlockAll { 100 } else { 0 },
                        "progression_mode": mode,
                        "favorite_character": default_char,
                        "favorite_backpack": "",
                        "favorite_pickaxe": "AthenaPickaxe:DefaultPickaxe",
                        "favorite_glider": "AthenaGlider:DefaultGlider",
                        "favorite_skydivecontrail": "",
                        "favorite_dance": ["AthenaDance:EID_Floss", "", "", "", "", ""],
                        "favorite_itemwraps": ["", "", "", "", "", "", ""],
                        "favorite_musicpack": "",
                        "favorite_loadingscreen": ""
                    }
                })
            }
            McpProfileId::CommonCore => {
                items.insert(
                    "Currency:MtxPurchased".to_string(),
                    McpItem {
                        template_id: "Currency:MtxPurchased".to_string(),
                        attributes: json!({ "platform": "Shared" }),
                        quantity: effective_vbucks,
                    },
                );
                json!({
                    "attributes": {
                        "mtx_affiliate": "PROJECT_R",
                        "current_mtx_platform": "EpicPC",
                        "allowed_to_receive_gifts": false,
                        "refund_credits": effective_tickets,
                        "undo_timeout": "2026-12-31T23:59:59Z",
                    }
                })
            }
            McpProfileId::Campaign => {
                for (tid, name) in preseeded_stw_144_schematics() {
                    items.insert(
                        tid.to_string(),
                        McpItem {
                            template_id: tid.to_string(),
                            attributes: json!({
                                "level": 60,
                                "power_level": 144,
                                "supercharged": 5,
                                "max_level_bonus": 5,
                                "display_name": name,
                                "item_seen": true,
                                "legacy_alterations": false
                            }),
                            quantity: 1,
                        },
                    );
                }
                items.insert(
                    "Token:campaignaccess".to_string(),
                    McpItem {
                        template_id: "Token:campaignaccess".to_string(),
                        attributes: json!({ "founder": true, "edition": "Ultimate" }),
                        quantity: 1,
                    },
                );
                json!({
                    "attributes": {
                        "node_costs": {},
                        "homebase_name": "Project R Command",
                        "power_level": 145,
                        "twine_peaks_unlocked": true,
                        "all_missions_playable": true,
                        "research_levels": {
                            "fortitude": 120,
                            "offense": 120,
                            "resistance": 120,
                            "tech": 120
                        }
                    }
                })
            }
            McpProfileId::Theater0 | McpProfileId::Theater1 | McpProfileId::Theater2 => {
                json!({
                    "attributes": {
                        "theater_unlocked": true,
                        "power_level": 145,
                        "missions_playable": true
                    }
                })
            }
            McpProfileId::Outpost => {
                json!({
                    "attributes": {
                        "storm_shield_level": 10,
                        "twine_peaks_ssd": 10,
                        "storage_slots": 240
                    }
                })
            }
            McpProfileId::Creative => {
                json!({
                    "attributes": {
                        "creative_dynamic_xp": true,
                        "max_island_slots": 50,
                        "offline_island_ready": true
                    }
                })
            }
        };

        profiles.insert(
            profile_id.as_str().to_string(),
            McpProfile {
                created: now,
                updated: now,
                rvn: 1,
                wipe_number: 1,
                account_id: account_id.to_string(),
                profile_id: profile_id.as_str().to_string(),
                version: "31.40".to_string(),
                items,
                stats,
                command_revision: 1,
            },
        );
    }

    let default_loadout_id = "loadout_projectr_default".to_string();
    let mut locker_v4_loadouts = BTreeMap::new();
    let mut slots = LockerV4Slots::default();
    if mode == ProgressionMode::UnlockAll {
        slots.character = Some(LockerV4SlotEntry {
            item_id: "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold".to_string(),
            template_id: "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold".to_string(),
            variants: vec![VariantSelection {
                channel: "Progressive".to_string(),
                active: "SolidGold_Level350".to_string(),
                owned: vec![
                    "Base".to_string(),
                    "Tuxedo".to_string(),
                    "GoldenTip".to_string(),
                    "SolidGold_Level350".to_string(),
                ],
            }],
            lego_style_id: Some("Juno_CID_694_AgentPeely".to_string()),
        });
    }

    locker_v4_loadouts.insert(
        default_loadout_id.clone(),
        LockerV4Loadout {
            loadout_id: default_loadout_id.clone(),
            deployment_id: "projectr_v31_40".to_string(),
            account_id: account_id.to_string(),
            name: "Project R Primary".to_string(),
            active: true,
            slots,
            updated_at: now,
        },
    );

    AccountVault {
        account_id: account_id.to_string(),
        display_name: display_name.to_string(),
        progression_mode: mode,
        vbucks: effective_vbucks,
        return_tickets: effective_tickets,
        battle_pass_level: if mode == ProgressionMode::UnlockAll {
            1000
        } else {
            1
        },
        battle_stars: if mode == ProgressionMode::UnlockAll {
            9999
        } else {
            0
        },
        xp: if mode == ProgressionMode::UnlockAll {
            80_000_000
        } else {
            0
        },
        solid_gold_peely_level: if mode == ProgressionMode::UnlockAll {
            350
        } else {
            0
        },
        scratched_8ball_percent: if mode == ProgressionMode::UnlockAll {
            100
        } else {
            0
        },
        stw_power_level: 145,
        stw_twine_peaks_unlocked: true,
        profiles,
        locker_v4_loadouts,
        active_locker_v4_id: default_loadout_id,
        purchase_history: Vec::new(),
        quests: preseeded_quests(),
        stw_missions: preseeded_stw_missions(),
        created_at: now,
        updated_at: now,
    }
}
