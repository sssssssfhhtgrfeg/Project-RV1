use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum LockerMode {
    CleanAll,
    EverythingRaw,
    Progression,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CosmeticAsset {
    pub template_id: String,
    pub backend_type: String,
    pub icon_path: String,
    pub variants: Vec<VariantChannel>,
    pub is_unreleased: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantChannel {
    pub channel: String,
    pub active: String,
    pub owned: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockerLoadout {
    pub character: String,
    pub backpack: String,
    pub pickaxe: String,
    pub glider: String,
    pub contrail: String,
    pub dances: [String; 6],
    pub item_wraps: [String; 7],
    pub music_pack: String,
    pub loading_screen: String,
    pub shoes: String,
    pub jam_tracks: [String; 4],
    pub banner_icon: String,
    pub banner_color: String,
}

impl Default for LockerLoadout {
    fn default() -> Self {
        Self {
            character: "AthenaCharacter:CID_028_Athena_Commando_F".into(),
            backpack: "".into(),
            pickaxe: "AthenaPickaxe:DefaultPickaxe".into(),
            glider: "AthenaGlider:DefaultGlider".into(),
            contrail: "".into(),
            dances: [
                "AthenaDance:EID_DanceMoves".into(),
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                "".into(),
            ],
            item_wraps: Default::default(),
            music_pack: "".into(),
            loading_screen: "".into(),
            shoes: "".into(),
            jam_tracks: Default::default(),
            banner_icon: "StandardBanner1".into(),
            banner_color: "DefaultColor1".into(),
        }
    }
}

fn exclusion_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(^|_|:)(TBD|NPC_|CID_NPC|CID_VIP|Default|Test_|Dev_|Boss_|Henchman_|Bot_|Placeholder|Random)"
        )
        .expect("valid cosmetic filter regex")
    })
}

pub fn is_clean_cosmetic(asset: &CosmeticAsset) -> bool {
    if asset.is_unreleased {
        return false;
    }
    !exclusion_regex().is_match(&asset.template_id)
}

pub fn map_pak_icon_path(template_id: &str) -> String {
    let raw_id = template_id.split(':').nth(1).unwrap_or(template_id);
    if template_id.starts_with("AthenaCharacter:") {
        format!("/Game/UI/Foundation/Textures/Icons/Heroes/Athena/Soldier/T-Soldier-HID-{raw_id}-L.T-Soldier-HID-{raw_id}-L")
    } else if template_id.starts_with("AthenaPickaxe:") {
        format!("/Game/UI/Foundation/Textures/Icons/Weapons/Items/T-Icon-Pickaxes-{raw_id}-L.T-Icon-Pickaxes-{raw_id}-L")
    } else if template_id.starts_with("AthenaGlider:") {
        format!("/Game/UI/Foundation/Textures/Icons/Wraps/T-Icon_Glider-{raw_id}-L.T-Icon_Glider-{raw_id}-L")
    } else if template_id.starts_with("AthenaShoe:") {
        format!("/Game/UI/Foundation/Textures/Icons/Shoes/T-Icon-Shoes-{raw_id}-L.T-Icon-Shoes-{raw_id}-L")
    } else if template_id.starts_with("SparksSong:") {
        format!(
            "/Game/UI/Foundation/Textures/Icons/Sparks/T-Icon-Jam-{raw_id}-L.T-Icon-Jam-{raw_id}-L"
        )
    } else {
        format!("/Game/UI/Foundation/Textures/Icons/Cosmetics/T-Icon-{raw_id}-L.T-Icon-{raw_id}-L")
    }
}

pub fn build_athena_profile(
    account_id: &str,
    rvn: i64,
    mode: &LockerMode,
    catalog: &[CosmeticAsset],
    owned_ids: &[String],
    loadout: &LockerLoadout,
    banners: &[(String, String)],
) -> Value {
    let mut items = serde_json::Map::new();

    for asset in catalog {
        let include = match mode {
            LockerMode::EverythingRaw => true,
            LockerMode::CleanAll => is_clean_cosmetic(asset),
            LockerMode::Progression => owned_ids.contains(&asset.template_id),
        };
        if !include {
            continue;
        }

        let variant_json: Vec<Value> = asset
            .variants
            .iter()
            .map(|v| {
                json!({
                    "channel": v.channel,
                    "active": v.active,
                    "owned": v.owned
                })
            })
            .collect();

        items.insert(
            asset.template_id.clone(),
            json!({
                "templateId": asset.template_id,
                "attributes": {
                    "max_level_bonus": 0,
                    "level": 1,
                    "item_seen": true,
                    "xp": 0,
                    "variants": variant_json,
                    "favorite": false,
                    "icon_preview": if asset.icon_path.is_empty() {
                        map_pak_icon_path(&asset.template_id)
                    } else {
                        asset.icon_path.clone()
                    }
                },
                "quantity": 1
            }),
        );
    }

    for (banner_guid, template_id) in banners {
        items.insert(
            banner_guid.clone(),
            json!({
                "templateId": template_id,
                "attributes": {
                    "item_seen": true
                },
                "quantity": 1
            }),
        );
    }

    items.insert(
        "sandbox_loadout".into(),
        json!({
            "templateId": "CosmeticLocker:cosmeticlocker_athena",
            "attributes": {
                "locker_slots_data": {
                    "slots": {
                        "Character": { "items": [loadout.character], "activeVariants": [] },
                        "Backpack": { "items": [loadout.backpack], "activeVariants": [] },
                        "Pickaxe": { "items": [loadout.pickaxe], "activeVariants": [] },
                        "Glider": { "items": [loadout.glider], "activeVariants": [] },
                        "SkyDiveContrail": { "items": [loadout.contrail], "activeVariants": [] },
                        "Dance": { "items": loadout.dances },
                        "ItemWrap": { "items": loadout.item_wraps },
                        "MusicPack": { "items": [loadout.music_pack] },
                        "LoadingScreen": { "items": [loadout.loading_screen] },
                        "Shoes": { "items": [loadout.shoes] },
                        "JamTrack": { "items": loadout.jam_tracks }
                    }
                },
                "use_count": 1,
                "banner_icon_template": loadout.banner_icon,
                "banner_color_template": loadout.banner_color,
                "locker_name": "Project R Main",
                "item_seen": true,
                "favorite": false
            },
            "quantity": 1
        }),
    );

    json!({
        "profileRevision": rvn,
        "profileId": "athena",
        "profileChangesBaseRevision": rvn,
        "profileChanges": [{
            "changeType": "fullProfileUpdate",
            "profile": {
                "_id": format!("athena_{account_id}"),
                "created": "2024-01-01T00:00:00.000Z",
                "updated": chrono::Utc::now().to_rfc3339(),
                "rvn": rvn,
                "wipeNumber": 1,
                "accountId": account_id,
                "profileId": "athena",
                "version": "project_rv1_unified",
                "items": items,
                "stats": {
                    "attributes": {
                        "season_match_boost": 120,
                        "loadouts": ["sandbox_loadout"],
                        "active_loadout_index": 0,
                        "last_applied_loadout": "sandbox_loadout",
                        "favorite_character": loadout.character,
                        "favorite_backpack": loadout.backpack,
                        "favorite_pickaxe": loadout.pickaxe,
                        "favorite_glider": loadout.glider,
                        "favorite_skydivecontrail": loadout.contrail,
                        "favorite_dance": loadout.dances,
                        "favorite_itemwraps": loadout.item_wraps,
                        "favorite_musicpack": loadout.music_pack,
                        "favorite_loadingscreen": loadout.loading_screen,
                        "favorite_shoes": loadout.shoes,
                        "banner_icon": loadout.banner_icon,
                        "banner_color": loadout.banner_color,
                        "book_purchased": true,
                        "book_level": 100,
                        "level": 100,
                        "accountLevel": 500
                    }
                },
                "commandRevision": rvn
            }
        }],
        "profileCommandRevision": rvn,
        "serverTime": chrono::Utc::now().to_rfc3339(),
        "responseVersion": 1
    })
}
