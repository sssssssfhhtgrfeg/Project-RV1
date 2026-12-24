//! Cross-build Fortnite universe data shared by the backend, bot, and portal.
//!
//! The catalog lists every mode family Project R knows how to configure.
//! Runtime discovery (Unreal reflection in the game server) reports the real
//! playlist / playset / weapon / AI assets that exist in the mounted build.
//! The backend merges both sources so every mode in the build is selectable.

use serde::{Deserialize, Serialize};

/// Rules the C++ game server applies to a match for a given playlist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRules {
    pub allow_building: bool,
    pub overshield_max: f64,
    pub overshield_regen_delay: f64,
    pub respawn_enabled: bool,
    pub respawn_timer_secs: f64,
    pub disable_respawn_late: bool,
    pub storm_speed_multiplier: f64,
    pub team_size: u8,
    pub max_teams: u16,
    #[serde(default = "default_max_players")]
    pub max_players: u32,
    #[serde(
        rename = "lobbyCountdownSeconds",
        default = "default_lobby_countdown_seconds"
    )]
    pub lobby_countdown_secs: f64,
    pub elimination_goal: Option<u32>,
    pub classic_loot: bool,
    pub loot_pool: String,
    #[serde(default)]
    pub min_weapon_tier: Option<u8>,
    #[serde(default)]
    pub max_weapon_tier: Option<u8>,
    #[serde(default)]
    pub allowed_weapon_categories: Vec<String>,
    pub auto_swap_on_elim: bool,
    pub rising_lava: bool,
    pub sky_rings: bool,
    pub jewel_safes: bool,
    pub impostor_roles: bool,
    pub ranked_points: bool,
    pub social_hub: bool,
    pub creative: bool,
    pub stw: bool,
    pub metaverse_kind: Option<String>,
    pub bot_fill_cap: u8,
    pub starting_weapon: Option<String>,
    pub voice_radius_units: Option<u32>,
    #[serde(default = "default_starting_health")]
    pub starting_health: f64,
    #[serde(default)]
    pub starting_shield: f64,
    #[serde(default = "default_gravity_scale")]
    pub gravity_scale: f64,
    #[serde(default)]
    pub starting_weapons: Vec<String>,
    #[serde(default)]
    pub glider_redeploy: bool,
    #[serde(default)]
    pub instant_loadout_respawn: bool,
    #[serde(default)]
    pub inventory_retention_on_respawn: bool,
    #[serde(default = "default_multiplier")]
    pub harvest_multiplier: f64,
    #[serde(default = "default_multiplier")]
    pub loot_spawn_multiplier: f64,
    #[serde(default = "default_multiplier")]
    pub weapon_damage_multiplier: f64,
    #[serde(default)]
    pub bot_grenades: bool,
    #[serde(default)]
    pub custom_match_settings: bool,
    pub notes: Vec<String>,
}

fn default_max_players() -> u32 {
    100
}

fn default_lobby_countdown_seconds() -> f64 {
    35.0
}

fn default_starting_health() -> f64 {
    100.0
}

fn default_gravity_scale() -> f64 {
    1.0
}

fn default_multiplier() -> f64 {
    1.0
}

impl PlaylistRules {
    fn base() -> Self {
        Self {
            allow_building: true,
            overshield_max: 0.0,
            overshield_regen_delay: 0.0,
            respawn_enabled: false,
            respawn_timer_secs: 0.0,
            disable_respawn_late: false,
            storm_speed_multiplier: 1.0,
            team_size: 1,
            max_teams: 100,
            max_players: 100,
            lobby_countdown_secs: 35.0,
            elimination_goal: None,
            classic_loot: false,
            loot_pool: "br_standard".to_string(),
            min_weapon_tier: None,
            max_weapon_tier: None,
            allowed_weapon_categories: Vec::new(),
            auto_swap_on_elim: false,
            rising_lava: false,
            sky_rings: false,
            jewel_safes: false,
            impostor_roles: false,
            ranked_points: false,
            social_hub: false,
            creative: false,
            stw: false,
            metaverse_kind: None,
            bot_fill_cap: 99,
            starting_weapon: None,
            voice_radius_units: None,
            starting_health: 100.0,
            starting_shield: 0.0,
            gravity_scale: 1.0,
            starting_weapons: Vec::new(),
            glider_redeploy: false,
            instant_loadout_respawn: false,
            inventory_retention_on_respawn: false,
            harvest_multiplier: 1.0,
            loot_spawn_multiplier: 1.0,
            weapon_damage_multiplier: 1.0,
            bot_grenades: false,
            custom_match_settings: false,
            notes: Vec::new(),
        }
    }

    /// Default ruleset for a mode family (see [`classify_playlist_id`]).
    pub fn for_family(family: &str) -> Self {
        let mut r = Self::base();
        match family {
            "battle_royale" => {}
            "ranked" => {
                r.ranked_points = true;
                r.notes
                    .push("Arena / Ranked Hype points persist in redb.".to_string());
            }
            "og" => {
                r.classic_loot = true;
                r.loot_pool = "og_classic".to_string();
                r.storm_speed_multiplier = 0.85;
                r.notes
                    .push("Classic Chapter 1/2 loot pools and movement.".to_string());
            }
            "zero_build" => {
                r.allow_building = false;
                r.overshield_max = 50.0;
                r.overshield_regen_delay = 5.0;
                r.loot_pool = "br_standard_no_build".to_string();
                r.notes
                    .push("Building disabled; 50 point Overshield regenerates.".to_string());
            }
            "reload" => {
                r.respawn_enabled = true;
                r.respawn_timer_secs = 10.0;
                r.disable_respawn_late = true;
                r.storm_speed_multiplier = 1.35;
                r.loot_pool = "reload_small_map".to_string();
                r.notes
                    .push("Team-wipe reboot timers; faster storm; short downed timer.".to_string());
            }
            "blitz" => {
                r.max_teams = 100;
                r.team_size = 1;
                r.max_players = 100;
                r.lobby_countdown_secs = 35.0;
                r.bot_fill_cap = 99;
                r.storm_speed_multiplier = 1.9;
                r.respawn_timer_secs = 0.0;
                r.starting_weapon = Some("WID_Assault_Auto_Athena_SR".to_string());
                r.harvest_multiplier = 1.5;
                r.loot_spawn_multiplier = 2.0;
                r.loot_pool = "blitz_fast".to_string();
                r.notes.push(
                    "100 players, fast circles, boosted loot and harvesting, starting weapon, full shield spawn.".to_string(),
                );
            }
            "large_team" => {
                r.respawn_enabled = true;
                r.respawn_timer_secs = 5.0;
                r.max_teams = 2;
                r.team_size = 50;
                r.max_players = 100;
                r.lobby_countdown_secs = 35.0;
                r.bot_fill_cap = 99;
                r.glider_redeploy = true;
                r.loot_pool = "large_team".to_string();
            }
            "respawn_rumble" => {
                r.respawn_enabled = true;
                r.respawn_timer_secs = 3.0;
                r.max_teams = 2;
                r.team_size = 50;
                r.max_players = 100;
                r.lobby_countdown_secs = 35.0;
                r.bot_fill_cap = 99;
                r.elimination_goal = Some(30);
                r.glider_redeploy = true;
                r.instant_loadout_respawn = true;
                r.inventory_retention_on_respawn = true;
                r.starting_weapons = vec![
                    "WID_Shotgun_Pump_Athena_Uncommon".to_string(),
                    "WID_Assault_Auto_Athena_Uncommon".to_string(),
                    "WID_Sniper_BoltAction_Scope_Athena_Uncommon".to_string(),
                ];
                r.loot_pool = "respawn_rumble_loadout".to_string();
                r.notes.push("Instant loadout respawns with inventory retention and elimination siphon; first to the score limit wins.".to_string());
            }
            "boxfights" => {
                r.max_teams = 8;
                r.max_players = 8;
                r.lobby_countdown_secs = 0.0;
                r.loot_pool = "boxfight_competitive".to_string();
                r.notes.push(
                    "Round-based 1v1 to 4v4 boxfights with preset loadouts and build resets."
                        .to_string(),
                );
            }
            "delulu" => {
                r.max_teams = 10;
                r.max_players = 10;
                r.lobby_countdown_secs = 0.0;
                r.voice_radius_units = Some(2500);
                r.loot_pool = "delulu".to_string();
                r.notes.push(
                    "Proximity chat within 2500 units; truce and betrayal team swaps.".to_string(),
                );
            }
            "pve_boss" => {
                r.respawn_enabled = true;
                r.respawn_timer_secs = 8.0;
                r.team_size = 4;
                r.max_teams = 4;
                r.max_players = 16;
                r.lobby_countdown_secs = 0.0;
                r.loot_pool = "ltm_pve_boss".to_string();
            }
            "specialty" => {
                r.max_players = 100;
                r.lobby_countdown_secs = 35.0;
                r.bot_fill_cap = 99;
                r.loot_pool = "ltm_specialty".to_string();
            }
            "impostors" => {
                r.max_teams = 10;
                r.max_players = 10;
                r.lobby_countdown_secs = 0.0;
                r.impostor_roles = true;
                r.loot_pool = "impostors".to_string();
                r.notes.push("Agent and Impostor roles, tasks, sabotage cooldowns, and voting meetings on The Bridge.".to_string());
            }
            "creative" => {
                r.creative = true;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 3.0;
                r.max_teams = 16;
                r.max_players = 16;
                r.lobby_countdown_secs = 0.0;
                r.bot_fill_cap = 0;
                r.loot_pool = "creative".to_string();
            }
            "party_royale" => {
                r.social_hub = true;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 2.0;
                r.max_teams = 16;
                r.max_players = 16;
                r.lobby_countdown_secs = 0.0;
                r.bot_fill_cap = 0;
                r.loot_pool = "party_royale".to_string();
                r.weapon_damage_multiplier = 0.0;
            }
            "stw" => {
                r.stw = true;
                r.team_size = 4;
                r.max_teams = 1;
                r.max_players = 4;
                r.lobby_countdown_secs = 0.0;
                r.bot_fill_cap = 0;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 10.0;
                r.loot_pool = "stw".to_string();
            }
            "ballistic" => {
                r.metaverse_kind = Some("ballistic".to_string());
                r.team_size = 5;
                r.max_teams = 2;
                r.max_players = 10;
                r.lobby_countdown_secs = 0.0;
                r.loot_pool = "ballistic_economy".to_string();
                r.notes.push("Round-based 5v5 economy, first-person viewmodels, Rift Point plant and defuse.".to_string());
            }
            "lego_odyssey" => {
                r.metaverse_kind = Some("lego_odyssey".to_string());
                r.team_size = 8;
                r.max_teams = 4;
                r.max_players = 32;
                r.lobby_countdown_secs = 0.0;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 5.0;
                r.loot_pool = "lego_survival".to_string();
            }
            "lego_brick_life" => {
                r.metaverse_kind = Some("lego_brick_life".to_string());
                r.team_size = 8;
                r.max_teams = 4;
                r.max_players = 32;
                r.lobby_countdown_secs = 0.0;
                r.social_hub = true;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 3.0;
                r.loot_pool = "lego_brick_life".to_string();
            }
            "festival" => {
                r.metaverse_kind = Some("festival".to_string());
                r.team_size = 4;
                r.max_teams = 4;
                r.max_players = 16;
                r.lobby_countdown_secs = 0.0;
                r.loot_pool = "festival".to_string();
            }
            "rocket_racing" => {
                r.metaverse_kind = Some("rocket_racing".to_string());
                r.max_teams = 12;
                r.max_players = 12;
                r.lobby_countdown_secs = 0.0;
                r.respawn_enabled = true;
                r.respawn_timer_secs = 3.0;
                r.loot_pool = "rocket_racing".to_string();
            }
            _ => {}
        }
        r
    }
}

/// A playlist entry in the merged selector (curated catalog + runtime discovery).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistDefinition {
    pub playlist_id: String,
    pub display_name: String,
    pub chapter: String,
    pub era: String,
    pub family: String,
    pub match_patterns: Vec<String>,
    pub source: String,
    pub rules: PlaylistRules,
}

/// Client asset scan reported by the C++ game server (`playlist_registry.cpp`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredRegistry {
    #[serde(default)]
    pub build_version: String,
    #[serde(default)]
    pub scanned_at: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub playlists: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub playsets: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub weapons: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub ai_definitions: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub tandem_npcs: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub zone_themes: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub ai_classes: Vec<DiscoveredAsset>,
    #[serde(default)]
    pub hooks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredAsset {
    pub id: String,
    #[serde(default)]
    pub class_name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

impl DiscoveredAsset {
    pub fn simple(id: impl Into<String>, class_name: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            path: format!("/Game/ProjectR/{id}.{id}"),
            id,
            class_name: class_name.into(),
            display_name: None,
        }
    }
}

/// Playlist selector response served by the backend.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCatalog {
    pub active_build_version: String,
    pub era: String,
    pub discovered_count: usize,
    pub curated_count: usize,
    pub playlists: Vec<PlaylistDefinition>,
}

/// Client-era buckets used by Discovery and Creative endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientEra {
    /// Chapter 1 and Chapter 2 builds (v1.x - v18.40): legacy Creative portals.
    LegacyCreative,
    /// Chapter 3 and Chapter 4 builds (v19.00 - v26.30): Discovery v1 surfaces.
    DiscoveryV1,
    /// Chapter 5 builds (v27.00 - v32.x): Discovery v2 surfaces.
    DiscoveryV2,
    /// Chapter 6, Chapter 7, and later builds (v33.00+): modern links and surfaces.
    ModernLinks,
}

impl ClientEra {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LegacyCreative => "legacy_creative",
            Self::DiscoveryV1 => "discovery_v1",
            Self::DiscoveryV2 => "discovery_v2",
            Self::ModernLinks => "modern_links",
        }
    }
}

/// Pick the Discovery / Creative surface shape for a build version.
pub fn detect_client_era(version: &str) -> ClientEra {
    let (major, _) = crate::parse_major_minor(version);
    match major {
        0..=18 => ClientEra::LegacyCreative,
        19..=26 => ClientEra::DiscoveryV1,
        27..=32 => ClientEra::DiscoveryV2,
        _ => ClientEra::ModernLinks,
    }
}

/// Classify any playlist ID (curated or discovered) into a mode family.
pub fn classify_playlist_id(raw_id: &str) -> Option<&'static str> {
    let id = raw_id
        .trim()
        .trim_start_matches("Default__")
        .to_ascii_lowercase();
    if id.is_empty() {
        return None;
    }

    let has = |needle: &str| id.contains(needle);

    // Save the World first: "Campaign_StormKing" must not hit the BR Storm King LTM.
    if has("campaign")
        || has("outpost")
        || has("theater")
        || has("stw")
        || has("stormking_campaign")
    {
        return Some("stw");
    }
    // Metaverse modes.
    if has("feral") || has("ballistic") {
        return Some("ballistic");
    }
    if has("brickblife")
        || has("bricklife")
        || has("brick_life")
        || has("juno_brick")
        || has("junobrick")
    {
        return Some("lego_brick_life");
    }
    if has("juno") || has("lego") {
        return Some("lego_odyssey");
    }
    if has("pilgrim") || has("fmclub") || has("festival") {
        return Some("festival");
    }
    if has("delmar") {
        return Some("rocket_racing");
    }
    // Creative / sandbox.
    if has("battlelab")
        || has("battle_lab")
        || has("playground")
        || has("creative")
        || has("pid_playset")
    {
        return Some("creative");
    }
    // Social.
    if has("papaya") || has("legendslanding") || has("legends_landing") || has("partyroyale") {
        return Some("party_royale");
    }
    if has("impostors") {
        return Some("impostors");
    }
    if has("delulu") {
        return Some("delulu");
    }
    if has("boxfight") {
        return Some("boxfights");
    }
    if has("respawnrumble") || has("respawn_rumble") {
        return Some("respawn_rumble");
    }
    if has("figment") || has("og_") || has("fortniteog") {
        return Some("og");
    }
    // Reload before Zero Build so Reload Zero Build stays in the Reload family.
    if has("blastberry")
        || has("reload_")
        || has("reloadsolo")
        || has("reloadduo")
        || has("reloadsquad")
    {
        return Some("reload");
    }
    if has("nobuild") {
        return Some("zero_build");
    }
    if has("blitz") {
        return Some("blitz");
    }
    if has("showdown")
        || has("arena")
        || has("ranked")
        || has("lategame")
        || has("late_game")
        || has("bluecheese")
    {
        return Some("ranked");
    }
    if has("teamrumble")
        || has("50v50")
        || has("teamsof20")
        || has("foodfight")
        || has("discodomination")
        || has("respawn_24")
        || has("respawn_solo")
        || has("respawn_duo")
        || has("respawn_squad")
    {
        return Some("large_team");
    }
    if has("horderush")
        || has("stormking")
        || has("fortnitemares")
        || has("shadows")
        || has("daybreak")
    {
        return Some("pve_boss");
    }
    if has("airroyale")
        || has("floorislava")
        || has("arsenal")
        || has("oneshot")
        || has("one_shot")
        || has("low_solo")
        || has("solidgold")
        || has("solid_gold")
        || has("unvaulted")
        || has("closeencounters")
        || has("snipershootout")
        || has("sniper_shootout")
        || has("sniper_solo")
        || has("sniper_duo")
        || has("sniper_squad")
        || has("getaway")
        || has("ltm")
    {
        return Some("specialty");
    }
    if has("defaultsolo")
        || has("defaultduo")
        || has("defaulttrio")
        || has("defaultsquad")
        || has("defaulttrios")
        || has("playlist_trios")
        || has("playlist_default")
    {
        return Some("battle_royale");
    }
    None
}

fn make_entry(
    id: &str,
    name: &str,
    chapter: &str,
    era: &str,
    family: &str,
    patterns: &[&str],
) -> PlaylistDefinition {
    let mut rules = PlaylistRules::for_family(family);
    let lower = id.to_ascii_lowercase();
    // Per-playlist tweaks for historical / modern LTMs and specific playlists.
    let mut tune = |f: &dyn Fn(&mut PlaylistRules)| f(&mut rules);
    if lower.contains("blastberry_squads") || lower.contains("blastberry_solo") {
        tune(&|r| r.respawn_timer_secs = 10.0);
    }
    if lower.contains("figment") {
        tune(&|r| {
            r.classic_loot = true;
            r.loot_pool = "og_classic".to_string();
            r.storm_speed_multiplier = 0.85;
        });
    }
    if lower.contains("floorislava") {
        tune(&|r| {
            r.rising_lava = true;
            r.notes.push(
                "Rising lava Z-plane damage tick with passive material regeneration.".to_string(),
            );
        });
    }
    if lower.contains("airroyale") {
        tune(&|r| {
            r.sky_rings = true;
            r.respawn_enabled = true;
            r.respawn_timer_secs = 5.0;
            r.starting_weapon = Some("WID_Assault_Auto_Athena_SR".to_string());
            r.notes
                .push("X-4 Stormwing spawns, sky rings, and multi-life respawns.".to_string());
        });
    }
    if lower.contains("arsenal") {
        tune(&|r| {
            r.auto_swap_on_elim = true;
            r.notes.push(
                "Weapon tier drops on every elimination down to the final pickaxe kill."
                    .to_string(),
            );
        });
    }
    if lower.contains("getaway") {
        tune(&|r| {
            r.jewel_safes = true;
            r.notes
                .push("Jewel safes, SupplyDrop_Llama_Jewel, and Escape Vans.".to_string());
        });
    }
    if lower.contains("impostors") {
        tune(&|r| r.impostor_roles = true);
    }
    if lower.contains("solidgold") {
        tune(&|r| r.loot_pool = "solid_gold".to_string());
    }
    if lower.contains("oneshot") {
        tune(&|r| r.loot_pool = "one_shot".to_string());
    }
    if lower.contains("snipershootout") {
        tune(&|r| r.loot_pool = "sniper_only".to_string());
    }
    if lower.contains("closeencounters") {
        tune(&|r| r.loot_pool = "close_encounters".to_string());
    }
    if lower.contains("unvaulted") {
        tune(&|r| r.loot_pool = "unvaulted".to_string());
    }
    if lower.contains("foodfight") {
        tune(&|r| {
            r.team_size = 8;
            r.elimination_goal = Some(150);
            r.notes
                .push("Central barrier wall and mascot objectives.".to_string());
        });
    }
    if lower.contains("discodomination") {
        tune(&|r| {
            r.team_size = 8;
            r.notes.push("Dance floor capture points.".to_string());
        });
    }
    if lower.contains("teamrumble") || lower.contains("respawn_24") {
        tune(&|r| {
            r.team_size = 20;
            r.elimination_goal = Some(100);
            r.glider_redeploy = true;
            r.instant_loadout_respawn = true;
            r.inventory_retention_on_respawn = true;
            r.starting_weapons = vec![
                "WID_Shotgun_Pump_Athena_Uncommon".to_string(),
                "WID_Assault_Auto_Athena_Uncommon".to_string(),
                "WID_Sniper_BoltAction_Scope_Athena_Uncommon".to_string(),
            ];
        });
    }
    if lower.contains("battlelab") {
        tune(&|r| {
            r.custom_match_settings = true;
            r.bot_grenades = true;
        });
    }
    if lower.contains("50v50") || lower.contains("teamsof20") {
        tune(&|r| r.elimination_goal = None);
    }
    if lower.contains("horderush")
        || lower.contains("stormking")
        || lower.contains("fortnitemares")
        || lower.contains("daybreak")
    {
        tune(&|r| {
            r.respawn_enabled = true;
            r.respawn_timer_secs = 8.0;
            r.team_size = 4;
        });
    }
    if lower.contains("respawnrumble") {
        tune(&|r| {
            r.elimination_goal = Some(30);
            r.respawn_timer_secs = 3.0;
            r.glider_redeploy = true;
            r.instant_loadout_respawn = true;
            r.inventory_retention_on_respawn = true;
            r.starting_weapons = vec![
                "WID_Shotgun_Pump_Athena_Uncommon".to_string(),
                "WID_Assault_Auto_Athena_Uncommon".to_string(),
                "WID_Sniper_BoltAction_Scope_Athena_Uncommon".to_string(),
            ];
        });
    }
    if lower.contains("arenasboxfights") {
        tune(&|r| {
            r.notes.clear();
            r.notes.push("1v1 to 4v4 enclosed boxfight rounds, preset loadouts, resettable builds, round-win tracking.".to_string());
        });
    }
    if lower.contains("delulu") {
        tune(&|r| r.voice_radius_units = Some(2500));
    }
    if lower.contains("feral") {
        tune(&|r| {
            r.team_size = 5;
            r.max_teams = 2;
        });
    }
    if lower.contains("delmar") {
        tune(&|r| {
            r.team_size = 1;
            r.max_teams = 12;
            r.respawn_enabled = true;
        });
    }
    if lower.contains("brick") {
        tune(&|r| r.metaverse_kind = Some("lego_brick_life".to_string()));
    } else if lower.contains("juno") {
        tune(&|r| r.metaverse_kind = Some("lego_odyssey".to_string()));
    }
    if lower.contains("pilgrim") || lower.contains("fmclub") {
        tune(&|r| r.metaverse_kind = Some("festival".to_string()));
    }
    if lower.contains("campaign_ston") {
        tune(&|r| {
            r.notes
                .push("Stonewood campaign, Storm Shield Defense 1-10.".to_string())
        });
    } else if lower.contains("campaign_plank") {
        tune(&|r| {
            r.notes
                .push("Plankerton campaign, Storm Shield Defense 1-10.".to_string())
        });
    } else if lower.contains("campaign_canny") {
        tune(&|r| {
            r.notes
                .push("Canny Valley campaign, Storm Shield Defense 1-10.".to_string())
        });
    } else if lower.contains("campaign_twine") {
        tune(&|r| {
            r.notes
                .push("Twine Peaks campaign, Storm Shield Defense 1-10.".to_string())
        });
    } else if lower.contains("campaign_stormking") {
        tune(&|r| {
            r.notes
                .push("Mythic Storm King: crystal break, horn phases, Mythic drops.".to_string());
            r.team_size = 4;
        });
    } else if lower.contains("campaign_dungeons") {
        tune(&|r| {
            r.notes
                .push("STW Dungeons: keys, urns, monoliths, mini-bosses.".to_string())
        });
    } else if lower.contains("campaign_frostnite") {
        tune(&|r| {
            r.notes
                .push("Frostnite survival waves with build and resource limits.".to_string())
        });
    } else if lower.contains("campaign_ventures") {
        tune(&|r| {
            r.notes
                .push("Ventures seasonal progression, modifiers, and Superchargers.".to_string())
        });
    }
    if lower.contains("showdown")
        || lower.contains("lategame")
        || lower.contains("late_game")
        || lower.contains("bluecheese")
    {
        tune(&|r| r.ranked_points = true);
    }

    // Normalize BR / LTM population, lobby countdown, bot backfill and loot overrides.
    let br_ltm = matches!(
        family,
        "battle_royale"
            | "ranked"
            | "og"
            | "zero_build"
            | "reload"
            | "blitz"
            | "large_team"
            | "respawn_rumble"
            | "specialty"
    );
    if br_ltm {
        tune(&|r| {
            r.max_players = 100;
            r.lobby_countdown_secs = 35.0;
            r.bot_fill_cap = 99;
        });
        let big_team = family == "large_team"
            || family == "respawn_rumble"
            || lower.contains("50v50")
            || lower.contains("50s")
            || lower.contains("teamrumble")
            || lower.contains("respawn_24")
            || lower.contains("teamsof20")
            || lower.contains("foodfight")
            || lower.contains("discodomination");
        if lower.contains("teamsof20") {
            tune(&|r| {
                r.max_teams = 5;
                r.team_size = 20;
                r.max_players = 100;
                r.respawn_enabled = true;
                r.glider_redeploy = true;
            });
        } else if big_team {
            tune(&|r| {
                r.max_teams = 2;
                r.team_size = 50;
                r.max_players = 100;
                r.respawn_enabled = true;
                r.glider_redeploy = true;
            });
        } else if lower.contains("duo") {
            tune(&|r| {
                r.team_size = 2;
                r.max_teams = 50;
                r.max_players = 100;
            });
        } else if lower.contains("trio") {
            tune(&|r| {
                r.team_size = 3;
                r.max_teams = 33;
                r.max_players = 100;
            });
        } else if lower.contains("squad") {
            tune(&|r| {
                r.team_size = 4;
                r.max_teams = 25;
                r.max_players = 100;
            });
        } else if lower.contains("solo") {
            tune(&|r| {
                r.team_size = 1;
                r.max_teams = 100;
                r.max_players = 100;
            });
        } else if lower.contains("getaway") {
            tune(&|r| {
                r.team_size = 4;
                r.max_teams = 25;
                r.max_players = 100;
            });
        }
        // Loot pool overrides apply last so family defaults cannot restore them.
        if lower.contains("solidgold") || lower.contains("solid_gold") {
            tune(&|r| {
                r.loot_pool = "solid_gold".to_string();
                r.min_weapon_tier = Some(5);
                r.max_weapon_tier = Some(5);
                r.notes
                    .push("Solid Gold: Legendary-only loot pool.".to_string());
            });
        } else if lower.contains("sniper") {
            tune(&|r| {
                r.loot_pool = "sniper_only".to_string();
                r.allowed_weapon_categories = vec!["sniper".to_string()];
                r.starting_weapon = Some("WID_Sniper_BoltAction_Scope_Athena_Rare".to_string());
                r.notes
                    .push("Sniper Shootout: snipers-only loot pool.".to_string());
            });
        } else if lower.contains("oneshot")
            || lower.contains("one_shot")
            || lower.contains("low_solo")
        {
            tune(&|r| {
                r.loot_pool = "one_shot".to_string();
                r.allowed_weapon_categories = vec!["sniper".to_string(), "impulse".to_string()];
                r.starting_weapon = Some("WID_Sniper_BoltAction_Scope_Athena_Rare".to_string());
                r.starting_weapons = vec![
                    "WID_Sniper_BoltAction_Scope_Athena_Rare".to_string(),
                    "WID_Athena_ShockGrenade".to_string(),
                ];
                r.starting_health = 50.0;
                r.starting_shield = 0.0;
                r.gravity_scale = 0.5;
                r.notes.push(
                    "One Shot: low gravity, 50 HP, snipers and impulse items only.".to_string(),
                );
            });
        }
    }
    if lower.contains("blastberry") && lower.contains("nobuild") {
        tune(&|r| {
            r.allow_building = false;
            r.overshield_max = 50.0;
            r.overshield_regen_delay = 5.0;
        });
    }
    if lower.contains("figment") && lower.contains("nobuild") {
        tune(&|r| {
            r.allow_building = false;
            r.overshield_max = 50.0;
            r.overshield_regen_delay = 5.0;
        });
    }

    PlaylistDefinition {
        playlist_id: id.to_string(),
        display_name: name.to_string(),
        chapter: chapter.to_string(),
        era: era.to_string(),
        family: family.to_string(),
        match_patterns: patterns.iter().map(|p| (*p).to_string()).collect(),
        source: "catalog".to_string(),
        rules,
    }
}

/// Curated catalog covering every mode and LTM family from OT/Chapter 1 to Chapter 7.
pub fn curated_playlist_catalog() -> Vec<PlaylistDefinition> {
    let c1_c7 = "Chapter 1 - Chapter 7";
    let era_all = "OT1 - v44.10";
    vec![
        // ---------- Core Battle Royale / Ranked / Arena ----------
        make_entry(
            "Playlist_DefaultSolo",
            "Battle Royale (Solo)",
            c1_c7,
            era_all,
            "battle_royale",
            &["DefaultSolo"],
        ),
        make_entry(
            "Playlist_DefaultDuo",
            "Battle Royale (Duo)",
            c1_c7,
            era_all,
            "battle_royale",
            &["DefaultDuo"],
        ),
        make_entry(
            "Playlist_DefaultTrio",
            "Battle Royale (Trio)",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "battle_royale",
            &["DefaultTrio"],
        ),
        make_entry(
            "Playlist_DefaultTrios",
            "Battle Royale (Trios)",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "battle_royale",
            &["DefaultTrios", "DefaultTrio"],
        ),
        make_entry(
            "Playlist_Trios",
            "Battle Royale (Trios)",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "battle_royale",
            &["Playlist_Trios"],
        ),
        make_entry(
            "Playlist_DefaultSquad",
            "Battle Royale (Squad)",
            c1_c7,
            era_all,
            "battle_royale",
            &["DefaultSquad"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_Solo",
            "Ranked / Arena (Solo)",
            "Chapter 1 - Chapter 4",
            "v8.00 - v26.30",
            "ranked",
            &["ShowdownAlt_Solo"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_Duo",
            "Ranked / Arena (Duo)",
            "Chapter 1 - Chapter 4",
            "v8.00 - v26.30",
            "ranked",
            &["ShowdownAlt_Duo"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_Trio",
            "Ranked / Arena (Trio)",
            "Chapter 4",
            "v23.00 - v26.30",
            "ranked",
            &["ShowdownAlt_Trio"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_Squad",
            "Ranked / Arena (Squad)",
            "Chapter 1 - Chapter 4",
            "v8.00 - v26.30",
            "ranked",
            &["ShowdownAlt_Squad"],
        ),
        make_entry(
            "Playlist_LateGame",
            "Lategame",
            "Chapter 2 - Chapter 4",
            "v18.00 - v26.30",
            "ranked",
            &["LateGame"],
        ),
        make_entry(
            "Playlist_LateGame_Solo",
            "Lategame (Solo)",
            "Chapter 2 - Chapter 4",
            "v18.00 - v26.30",
            "ranked",
            &["LateGame_Solo"],
        ),
        make_entry(
            "Playlist_LateGame_Trios",
            "Lategame (Trios)",
            "Chapter 2 - Chapter 4",
            "v18.00 - v26.30",
            "ranked",
            &["LateGame_Trios"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_BlueCheese_Regular_Solo",
            "Late Game Arena (Solo)",
            "Chapter 2 - Chapter 4",
            "v18.00 - v26.30",
            "ranked",
            &["ShowdownAlt_BlueCheese_Regular_Solo"],
        ),
        make_entry(
            "Playlist_ShowdownAlt_BlueCheese_Regular_Trios",
            "Late Game Arena (Trios)",
            "Chapter 2 - Chapter 4",
            "v18.00 - v26.30",
            "ranked",
            &["ShowdownAlt_BlueCheese_Regular_Trios"],
        ),
        // ---------- Fortnite OG ----------
        make_entry(
            "Playlist_Figment_Default",
            "Fortnite OG",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["Figment_Default"],
        ),
        make_entry(
            "Playlist_Figment_DefaultSolo",
            "Fortnite OG (Solo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["Figment_DefaultSolo", "Figment"],
        ),
        make_entry(
            "Playlist_Figment_DefaultDuo",
            "Fortnite OG (Duo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["Figment_DefaultDuo"],
        ),
        make_entry(
            "Playlist_Figment_DefaultTrio",
            "Fortnite OG (Trio)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["Figment_DefaultTrio"],
        ),
        make_entry(
            "Playlist_Figment_DefaultSquad",
            "Fortnite OG (Squad)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["Figment_DefaultSquad"],
        ),
        make_entry(
            "Playlist_FigmentSolo",
            "Fortnite OG (Solo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentSolo"],
        ),
        make_entry(
            "Playlist_FigmentDuo",
            "Fortnite OG (Duo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentDuo"],
        ),
        make_entry(
            "Playlist_FigmentTrio",
            "Fortnite OG (Trio)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentTrio"],
        ),
        make_entry(
            "Playlist_FigmentSquad",
            "Fortnite OG (Squad)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentSquad"],
        ),
        make_entry(
            "Playlist_FigmentNoBuildSolo",
            "Fortnite OG Zero Build (Solo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentNoBuildSolo"],
        ),
        make_entry(
            "Playlist_FigmentNoBuildDuo",
            "Fortnite OG Zero Build (Duo)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentNoBuildDuo"],
        ),
        make_entry(
            "Playlist_FigmentNoBuildTrio",
            "Fortnite OG Zero Build (Trio)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentNoBuildTrio"],
        ),
        make_entry(
            "Playlist_FigmentNoBuildSquad",
            "Fortnite OG Zero Build (Squad)",
            "Chapter 1 / 2 OG",
            "v26.30+ Ch6 - Ch7",
            "og",
            &["FigmentNoBuildSquad"],
        ),
        // ---------- Zero Build ----------
        make_entry(
            "Playlist_NoBuildBR_Solo",
            "Zero Build (Solo)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildBR_Solo"],
        ),
        make_entry(
            "Playlist_NoBuildBR_Duo",
            "Zero Build (Duo)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildBR_Duo"],
        ),
        make_entry(
            "Playlist_NoBuildBR_Trio",
            "Zero Build (Trio)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildBR_Trio"],
        ),
        make_entry(
            "Playlist_NoBuildBR_Squad",
            "Zero Build (Squad)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildBR_Squad"],
        ),
        make_entry(
            "Playlist_NoBuildSolo",
            "Zero Build (Solo)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildSolo"],
        ),
        make_entry(
            "Playlist_NoBuildDuo",
            "Zero Build (Duo)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildDuo"],
        ),
        make_entry(
            "Playlist_NoBuildTrio",
            "Zero Build (Trio)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildTrio"],
        ),
        make_entry(
            "Playlist_NoBuildSquad",
            "Zero Build (Squad)",
            "Chapter 3 - Chapter 7",
            "v20.00 - v44.10",
            "zero_build",
            &["NoBuildSquad"],
        ),
        // ---------- Reload & Blitz ----------
        make_entry(
            "Playlist_BlastBerry_Solo",
            "Reload (Solo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerry_Solo"],
        ),
        make_entry(
            "Playlist_BlastBerry_Duo",
            "Reload (Duo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerry_Duo"],
        ),
        make_entry(
            "Playlist_BlastBerry_Squads",
            "Reload (Squads)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerry_Squads", "BlastBerry"],
        ),
        make_entry(
            "Playlist_BlastBerry_Trio",
            "Reload (Trio)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerry_Trio"],
        ),
        make_entry(
            "Playlist_BlastBerrySolo",
            "Reload (Solo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerrySolo"],
        ),
        make_entry(
            "Playlist_BlastBerryDuo",
            "Reload (Duo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryDuo"],
        ),
        make_entry(
            "Playlist_BlastBerryTrio",
            "Reload (Trio)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryTrio"],
        ),
        make_entry(
            "Playlist_BlastBerrySquad",
            "Reload (Squads)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerrySquad"],
        ),
        make_entry(
            "Playlist_BlastBerryNoBuildSolo",
            "Reload Zero Build (Solo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryNoBuildSolo"],
        ),
        make_entry(
            "Playlist_BlastBerryNoBuildDuo",
            "Reload Zero Build (Duo)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryNoBuildDuo"],
        ),
        make_entry(
            "Playlist_BlastBerryNoBuildTrio",
            "Reload Zero Build (Trio)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryNoBuildTrio"],
        ),
        make_entry(
            "Playlist_BlastBerryNoBuildSquad",
            "Reload Zero Build (Squad)",
            "Chapter 5 - Chapter 7",
            "v30.20 - v44.10",
            "reload",
            &["BlastBerryNoBuildSquad"],
        ),
        make_entry(
            "Playlist_Blitz_Default",
            "Blitz Royale",
            "Chapter 6 - Chapter 7",
            "v36.00 - v44.10",
            "blitz",
            &["Blitz"],
        ),
        make_entry(
            "Playlist_Blitz_Solo",
            "Blitz Royale (Solo)",
            "Chapter 6 - Chapter 7",
            "v36.00 - v44.10",
            "blitz",
            &["Blitz_Solo"],
        ),
        make_entry(
            "Playlist_Blitz_Duos",
            "Blitz Royale (Duos)",
            "Chapter 6 - Chapter 7",
            "v36.00 - v44.10",
            "blitz",
            &["Blitz_Duos"],
        ),
        make_entry(
            "Playlist_Blitz_Squad",
            "Blitz Royale (Squad)",
            "Chapter 6 - Chapter 7",
            "v36.00 - v44.10",
            "blitz",
            &["Blitz_Squad"],
        ),
        // ---------- Competitive & social ----------
        make_entry(
            "Playlist_RespawnRumble",
            "Respawn Rumble",
            "Chapter 6 - Chapter 7",
            "v35.00 - v44.10",
            "respawn_rumble",
            &["RespawnRumble"],
        ),
        make_entry(
            "Playlist_ArenasBoxfights",
            "Arenas Boxfights",
            "Chapter 6 - Chapter 7",
            "v36.00 - v44.10",
            "boxfights",
            &["ArenasBoxfights", "Boxfights"],
        ),
        make_entry(
            "Playlist_Delulu",
            "Delulu Mode",
            "Chapter 7",
            "v41.00 - v44.10",
            "delulu",
            &["Delulu"],
        ),
        make_entry(
            "Playlist_Papaya",
            "Party Royale",
            "Chapter 2 - Chapter 7",
            "v12.50 - v44.10",
            "party_royale",
            &["Papaya"],
        ),
        make_entry(
            "Playlist_PartyRoyale",
            "Party Royale",
            "Chapter 2 - Chapter 7",
            "v12.50 - v44.10",
            "party_royale",
            &["PartyRoyale"],
        ),
        make_entry(
            "Playlist_LegendsLanding",
            "Legends Landing",
            "Chapter 7",
            "v42.00 - v44.10",
            "party_royale",
            &["LegendsLanding", "Legends_Landing"],
        ),
        // ---------- Creative ----------
        make_entry(
            "Playlist_PlaygroundV2",
            "Playground / Creative",
            "Chapter 1 - Chapter 7",
            era_all,
            "creative",
            &["PlaygroundV2", "Playground", "Creative"],
        ),
        make_entry(
            "Playlist_BattleLab",
            "Battle Lab",
            "Chapter 2 - Chapter 4",
            "v11.00 - v26.30",
            "creative",
            &["BattleLab"],
        ),
        make_entry(
            "Playlist_CreativeHub",
            "Creative Hub",
            "Chapter 2 - Chapter 7",
            era_all,
            "creative",
            &["CreativeHub"],
        ),
        make_entry(
            "Playlist_Creative",
            "Creative",
            "Chapter 1 - Chapter 7",
            era_all,
            "creative",
            &["Creative"],
        ),
        make_entry(
            "Playlist_Creative_PlayOnly",
            "Creative Hub (Play Only)",
            "Chapter 1 - Chapter 7",
            era_all,
            "creative",
            &["Creative_PlayOnly"],
        ),
        make_entry(
            "Playlist_Creative_Play_V2",
            "Creative Matchmaking",
            "Chapter 4 - Chapter 7",
            "v25.00 - v44.10",
            "creative",
            &["Creative_Play_V2"],
        ),
        // ---------- Large-team & respawn LTMs ----------
        make_entry(
            "Playlist_TeamRumble",
            "Team Rumble",
            "Chapter 1 - Chapter 4",
            "v7.30 - v26.30",
            "large_team",
            &["TeamRumble"],
        ),
        make_entry(
            "Playlist_50v50",
            "50v50",
            "Chapter 1 - Chapter 2",
            "v1.60 - v18.40",
            "large_team",
            &["50v50"],
        ),
        make_entry(
            "Playlist_Respawn_24",
            "Team Rumble",
            "Chapter 1 - Chapter 7",
            era_all,
            "large_team",
            &["Respawn_24"],
        ),
        make_entry(
            "Playlist_TeamsOf20",
            "Teams of 20",
            "Chapter 2",
            "v11.00 - v18.40",
            "large_team",
            &["TeamsOf20"],
        ),
        make_entry(
            "Playlist_FoodFight",
            "Food Fight",
            "Chapter 2",
            "v11.00 - v18.40",
            "large_team",
            &["FoodFight"],
        ),
        make_entry(
            "Playlist_DiscoDomination",
            "Disco Domination",
            "Chapter 2",
            "v11.00 - v18.40",
            "large_team",
            &["DiscoDomination"],
        ),
        // ---------- PvE & boss LTMs ----------
        make_entry(
            "Playlist_HordeRush",
            "Horde Rush",
            "Chapter 1 - Chapter 7",
            "v9.00+ Ch1 - Ch7",
            "pve_boss",
            &["HordeRush"],
        ),
        make_entry(
            "Playlist_StormKing",
            "The Storm King",
            "Chapter 5 - Chapter 7",
            "v27.00 - v44.10",
            "pve_boss",
            &["StormKing"],
        ),
        make_entry(
            "Playlist_Fortnitemares_Shadows",
            "Fortnitemares: Shadows",
            "Chapter 6 - Chapter 7",
            "v35.00 - v44.10",
            "pve_boss",
            &["Fortnitemares", "Shadows"],
        ),
        make_entry(
            "Playlist_Daybreak",
            "Daybreak",
            "Chapter 7",
            "v42.00 - v44.10",
            "pve_boss",
            &["Daybreak"],
        ),
        // ---------- Vehicle & specialty LTMs ----------
        make_entry(
            "Playlist_AirRoyale",
            "Air Royale",
            "Chapter 1",
            "v8.00 - v10.40",
            "specialty",
            &["AirRoyale"],
        ),
        make_entry(
            "Playlist_FloorIsLava",
            "Floor is Lava",
            "Chapter 1 - Chapter 2",
            "v5.00 - v18.40",
            "specialty",
            &["FloorIsLava"],
        ),
        make_entry(
            "Playlist_Arsenal",
            "Arsenal",
            "Chapter 1 - Chapter 3",
            "v9.00 - v22.40",
            "specialty",
            &["Arsenal"],
        ),
        make_entry(
            "Playlist_OneShot",
            "One Shot",
            "Chapter 1 - Chapter 3",
            "v6.00 - v22.40",
            "specialty",
            &["OneShot"],
        ),
        make_entry(
            "Playlist_Low_Solo",
            "One Shot (Solo)",
            "Chapter 1 - Chapter 2",
            "v6.00 - v18.40",
            "specialty",
            &["Low_Solo"],
        ),
        make_entry(
            "Playlist_SolidGold",
            "Solid Gold",
            "Chapter 1 - Chapter 3",
            "v5.00 - v22.40",
            "specialty",
            &["SolidGold"],
        ),
        make_entry(
            "Playlist_SolidGold_Solo",
            "Solid Gold (Solo)",
            "Chapter 1 - Chapter 7",
            era_all,
            "specialty",
            &["SolidGold_Solo"],
        ),
        make_entry(
            "Playlist_SolidGold_Duos",
            "Solid Gold (Duos)",
            "Chapter 1 - Chapter 7",
            era_all,
            "specialty",
            &["SolidGold_Duos"],
        ),
        make_entry(
            "Playlist_SolidGold_Trios",
            "Solid Gold (Trios)",
            "Chapter 1 - Chapter 7",
            era_all,
            "specialty",
            &["SolidGold_Trios"],
        ),
        make_entry(
            "Playlist_SolidGold_Squads",
            "Solid Gold (Squads)",
            "Chapter 1 - Chapter 7",
            era_all,
            "specialty",
            &["SolidGold_Squads"],
        ),
        make_entry(
            "Playlist_SolidGold_50s",
            "Solid Gold 50v50",
            "Chapter 1 - Chapter 7",
            era_all,
            "specialty",
            &["SolidGold_50s"],
        ),
        make_entry(
            "Playlist_Unvaulted",
            "Unvaulted",
            "Chapter 1 - Chapter 3",
            "v6.00 - v22.40",
            "specialty",
            &["Unvaulted"],
        ),
        make_entry(
            "Playlist_CloseEncounters",
            "Close Encounters",
            "Chapter 1 - Chapter 2",
            "v5.00 - v18.40",
            "specialty",
            &["CloseEncounters"],
        ),
        make_entry(
            "Playlist_SniperShootout",
            "Sniper Shootout",
            "Chapter 1 - Chapter 3",
            "v3.00 - v22.40",
            "specialty",
            &["SniperShootout"],
        ),
        make_entry(
            "Playlist_Sniper_Solo",
            "Sniper Shootout (Solo)",
            "Chapter 1 - Chapter 3",
            "v3.00 - v22.40",
            "specialty",
            &["Sniper_Solo"],
        ),
        make_entry(
            "Playlist_Sniper_Duos",
            "Sniper Shootout (Duos)",
            "Chapter 1 - Chapter 3",
            "v3.00 - v22.40",
            "specialty",
            &["Sniper_Duos"],
        ),
        make_entry(
            "Playlist_Sniper_Squads",
            "Sniper Shootout (Squads)",
            "Chapter 1 - Chapter 3",
            "v3.00 - v22.40",
            "specialty",
            &["Sniper_Squads"],
        ),
        make_entry(
            "Playlist_Getaway",
            "The Getaway",
            "Chapter 1",
            "v6.00 - v10.40",
            "specialty",
            &["Getaway"],
        ),
        make_entry(
            "Playlist_Impostors",
            "Impostors",
            "Chapter 2 - Chapter 3",
            "v17.40 - v22.40",
            "impostors",
            &["Impostors"],
        ),
        // ---------- Save the World ----------
        make_entry(
            "Playlist_Campaign_Stonewood",
            "Save the World - Stonewood",
            "Chapter 1 - Chapter 7",
            era_all,
            "stw",
            &["Campaign_Stonewood"],
        ),
        make_entry(
            "Playlist_Campaign_Plankerton",
            "Save the World - Plankerton",
            "Chapter 1 - Chapter 7",
            era_all,
            "stw",
            &["Campaign_Plankerton"],
        ),
        make_entry(
            "Playlist_Campaign_CannyValley",
            "Save the World - Canny Valley",
            "Chapter 1 - Chapter 7",
            era_all,
            "stw",
            &["Campaign_CannyValley"],
        ),
        make_entry(
            "Playlist_Campaign_TwinePeaks",
            "Save the World - Twine Peaks",
            "Chapter 1 - Chapter 7",
            era_all,
            "stw",
            &["Campaign_TwinePeaks", "Campaign_Twine"],
        ),
        make_entry(
            "Playlist_Campaign_StormKing",
            "Save the World - Mythic Storm King",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "stw",
            &["Campaign_StormKing"],
        ),
        make_entry(
            "Playlist_Campaign_Dungeons",
            "Save the World - Dungeons",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "stw",
            &["Campaign_Dungeons", "Dungeons"],
        ),
        make_entry(
            "Playlist_Campaign_Frostnite",
            "Save the World - Frostnite",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "stw",
            &["Campaign_Frostnite", "Frostnite"],
        ),
        make_entry(
            "Playlist_Campaign_Ventures",
            "Save the World - Ventures",
            "Chapter 2 - Chapter 7",
            "v11.00 - v44.10",
            "stw",
            &["Campaign_Ventures", "Ventures"],
        ),
        // ---------- Metaverse & first-person modes ----------
        make_entry(
            "Playlist_Feral_Default",
            "Ballistic (5v5)",
            "Chapter 6 - Chapter 7",
            "v33.00 - v40.10",
            "ballistic",
            &["Feral", "Ballistic"],
        ),
        make_entry(
            "Playlist_Juno_Odyssey",
            "LEGO Fortnite Odyssey",
            "Chapter 5 - Chapter 7",
            "v28.00 - v44.10",
            "lego_odyssey",
            &["Juno_Odyssey", "JunoOdyssey", "Juno"],
        ),
        make_entry(
            "Playlist_Juno_BrickLife",
            "LEGO Fortnite Brick Life",
            "Chapter 6 - Chapter 7",
            "v33.00 - v44.10",
            "lego_brick_life",
            &["BrickLife", "Brick_Life"],
        ),
        make_entry(
            "Playlist_PilgrimQuickplay",
            "Fortnite Festival - Main Stage",
            "Chapter 5 - Chapter 7",
            "v28.00 - v44.10",
            "festival",
            &["PilgrimQuickplay", "Pilgrim"],
        ),
        make_entry(
            "Playlist_FMClubIsland",
            "Fortnite Festival - Jam Stage",
            "Chapter 5 - Chapter 7",
            "v28.00 - v44.10",
            "festival",
            &["FMClubIsland", "FMClub"],
        ),
        make_entry(
            "Playlist_DelMar_Default",
            "Rocket Racing",
            "Chapter 5 - Chapter 7",
            "v28.00 - v44.10",
            "rocket_racing",
            &["DelMar"],
        ),
    ]
}

/// All locker loadout slots supported by the modern (4-pass) locker.
pub const LOCKER_SLOTS: &[&str] = &[
    "Character",
    "Backpack",
    "Pickaxe",
    "Glider",
    "SkyDiveContrail",
    "Dance",
    "ItemWrap",
    "MusicPack",
    "LoadingScreen",
    "Kicks",
    "Sidekick",
    "JamTrack",
    "Instrument",
    "Vehicle",
    "LEGOKit",
];

/// The four simultaneous progression passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassKind {
    Battle,
    Og,
    Music,
    Lego,
}

impl PassKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Battle => "battle",
            Self::Og => "og",
            Self::Music => "music",
            Self::Lego => "lego",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Battle => "Battle Pass",
            Self::Og => "OG Pass",
            Self::Music => "Music Pass",
            Self::Lego => "LEGO Pass",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "battle" | "battle_pass" | "battlepass" => Some(Self::Battle),
            "og" | "og_pass" | "ogpass" => Some(Self::Og),
            "music" | "music_pass" | "musicpass" => Some(Self::Music),
            "lego" | "lego_pass" | "legopass" => Some(Self::Lego),
            _ => None,
        }
    }

    pub fn all() -> [Self; 4] {
        [Self::Battle, Self::Og, Self::Music, Self::Lego]
    }
}

/// Combine curated catalog entries with runtime-discovered assets.
pub fn merge_playlist_catalog(discovered: &DiscoveredRegistry) -> Vec<PlaylistDefinition> {
    let mut out = curated_playlist_catalog();
    let mut seen: std::collections::HashSet<String> = out
        .iter()
        .map(|p| p.playlist_id.to_ascii_lowercase())
        .collect();
    let mut discovered_ids: Vec<String> = discovered
        .playlists
        .iter()
        .map(|a| a.id.trim().trim_start_matches("Default__").to_string())
        .filter(|id| !id.is_empty())
        .collect();
    discovered_ids.sort();
    discovered_ids.dedup();

    for id in discovered_ids {
        let key = id.to_ascii_lowercase();
        let family = classify_playlist_id(&id);
        if let Some(existing) = out
            .iter_mut()
            .find(|p| p.playlist_id.to_ascii_lowercase() == key)
        {
            existing.source = "catalog+discovered".to_string();
            seen.insert(key);
            continue;
        }
        if !seen.insert(key) {
            continue;
        }
        let display = discovered
            .playlists
            .iter()
            .find(|a| {
                a.id.trim()
                    .trim_start_matches("Default__")
                    .eq_ignore_ascii_case(&id)
            })
            .and_then(|a| a.display_name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| id.trim_start_matches("Playlist_").replace(['_', '-'], " "));
        let rules = PlaylistRules::for_family(family.unwrap_or("battle_royale"));
        out.push(PlaylistDefinition {
            playlist_id: id,
            display_name: display,
            chapter: "Mounted build (discovered)".to_string(),
            era: if discovered.build_version.is_empty() {
                "Runtime discovery".to_string()
            } else {
                format!("Runtime discovery (v{})", discovered.build_version)
            },
            family: family.unwrap_or("battle_royale").to_string(),
            match_patterns: Vec::new(),
            source: "discovered".to_string(),
            rules,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_core_and_ltm_playlists() {
        assert_eq!(
            classify_playlist_id("Playlist_DefaultSolo"),
            Some("battle_royale")
        );
        assert_eq!(
            classify_playlist_id("Playlist_NoBuildBR_Squad"),
            Some("zero_build")
        );
        assert_eq!(
            classify_playlist_id("Default__Playlist_Figment_Default"),
            Some("og")
        );
        assert_eq!(
            classify_playlist_id("Playlist_BlastBerry_Solo"),
            Some("reload")
        );
        assert_eq!(
            classify_playlist_id("Playlist_Blitz_Default"),
            Some("blitz")
        );
        assert_eq!(
            classify_playlist_id("Playlist_ShowdownAlt_Solo"),
            Some("ranked")
        );
        assert_eq!(
            classify_playlist_id("Playlist_PlaygroundV2"),
            Some("creative")
        );
        assert_eq!(
            classify_playlist_id("Playlist_Campaign_StormKing"),
            Some("stw")
        );
        assert_eq!(
            classify_playlist_id("Playlist_Juno_BrickLife"),
            Some("lego_brick_life")
        );
        assert_eq!(
            classify_playlist_id("Playlist_FMClubIsland"),
            Some("festival")
        );
        assert_eq!(
            classify_playlist_id("Playlist_DelMar_Default"),
            Some("rocket_racing")
        );
        assert_eq!(
            classify_playlist_id("Playlist_Feral_Default"),
            Some("ballistic")
        );
        assert_eq!(classify_playlist_id("Playlist_Delulu"), Some("delulu"));
        assert_eq!(classify_playlist_id("Playlist_BattleLab"), Some("creative"));
        assert_eq!(
            classify_playlist_id("Playlist_CreativeHub"),
            Some("creative")
        );
        assert_eq!(classify_playlist_id("Playlist_LateGame"), Some("ranked"));
        assert_eq!(
            classify_playlist_id("Playlist_Sniper_Solo"),
            Some("specialty")
        );
        assert_eq!(
            classify_playlist_id("Playlist_BlastBerryNoBuildSolo"),
            Some("reload")
        );
    }

    #[test]
    fn zero_build_rules_match_design() {
        let r = PlaylistRules::for_family("zero_build");
        assert!(!r.allow_building);
        assert_eq!(r.overshield_max, 50.0);
        assert!(PlaylistRules::for_family("reload").respawn_enabled);
        assert_eq!(PlaylistRules::for_family("blitz").max_teams, 100);
        assert_eq!(PlaylistRules::for_family("blitz").max_players, 100);
        assert_eq!(
            PlaylistRules::for_family("blitz").lobby_countdown_secs,
            35.0
        );
        let big = PlaylistRules::for_family("large_team");
        assert_eq!(big.max_players, 100);
        assert_eq!(big.max_teams, 2);
        assert_eq!(big.team_size, 50);
    }

    #[test]
    fn playlist_catalog_registers_standard_modes_and_ltm_rules() {
        let catalog = curated_playlist_catalog();
        let required = [
            "Playlist_DefaultSolo",
            "Playlist_DefaultDuo",
            "Playlist_DefaultTrio",
            "Playlist_DefaultSquad",
            "Playlist_NoBuildBR_Solo",
            "Playlist_NoBuildBR_Duo",
            "Playlist_NoBuildBR_Trio",
            "Playlist_NoBuildBR_Squad",
            "Playlist_BlastBerry_Solo",
            "Playlist_BlastBerry_Duo",
            "Playlist_BlastBerry_Squads",
            "Playlist_Figment_Default",
            "Playlist_FigmentSolo",
            "Playlist_Papaya",
            "Playlist_BattleLab",
            "Playlist_CreativeHub",
            "Playlist_SolidGold",
            "Playlist_SniperShootout",
            "Playlist_OneShot",
            "Playlist_Blitz_Default",
            "Playlist_50v50",
            "Playlist_TeamRumble",
            "Playlist_LateGame",
        ];
        for id in required {
            assert!(
                catalog.iter().any(|p| p.playlist_id == id),
                "missing playlist {id}"
            );
        }
        let br_ltm_families = [
            "battle_royale",
            "ranked",
            "og",
            "zero_build",
            "reload",
            "blitz",
            "large_team",
            "respawn_rumble",
            "specialty",
        ];
        for p in catalog
            .iter()
            .filter(|p| br_ltm_families.contains(&p.family.as_str()))
        {
            assert_eq!(
                p.rules.max_players, 100,
                "max players for {}",
                p.playlist_id
            );
            assert_eq!(
                p.rules.lobby_countdown_secs, 35.0,
                "countdown for {}",
                p.playlist_id
            );
            assert_eq!(p.rules.bot_fill_cap, 99, "bot fill for {}", p.playlist_id);
        }
        for id in [
            "Playlist_50v50",
            "Playlist_TeamRumble",
            "Playlist_Respawn_24",
        ] {
            let p = catalog.iter().find(|p| p.playlist_id == id).unwrap();
            assert_eq!(p.rules.max_players, 100);
            assert_eq!(p.rules.max_teams, 2);
            assert_eq!(p.rules.team_size, 50);
            assert!(p.rules.respawn_enabled);
        }
        let solid_gold = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_SolidGold")
            .unwrap();
        assert_eq!(solid_gold.rules.loot_pool, "solid_gold");
        assert_eq!(solid_gold.rules.min_weapon_tier, Some(5));
        assert_eq!(solid_gold.rules.max_weapon_tier, Some(5));
        let sniper = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_SniperShootout")
            .unwrap();
        assert_eq!(sniper.rules.loot_pool, "sniper_only");
        assert_eq!(sniper.rules.allowed_weapon_categories, vec!["sniper"]);
        let sniper_solo = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_Sniper_Solo")
            .unwrap();
        assert_eq!(sniper_solo.rules.loot_pool, "sniper_only");
        assert_eq!(sniper_solo.rules.max_players, 100);
        let oneshot = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_OneShot")
            .unwrap();
        assert_eq!(oneshot.rules.starting_health, 50.0);
        assert_eq!(oneshot.rules.gravity_scale, 0.5);
        assert!(oneshot
            .rules
            .allowed_weapon_categories
            .contains(&"impulse".to_string()));
        assert!(oneshot.rules.starting_weapons.len() >= 2);
        for id in [
            "Playlist_TeamRumble",
            "Playlist_Respawn_24",
            "Playlist_RespawnRumble",
        ] {
            let p = catalog.iter().find(|p| p.playlist_id == id).unwrap();
            assert!(p.rules.respawn_enabled, "respawn for {id}");
            assert!(p.rules.glider_redeploy, "glider for {id}");
            assert!(p.rules.instant_loadout_respawn, "instant loadout for {id}");
            assert!(
                p.rules.inventory_retention_on_respawn,
                "inventory retention for {id}"
            );
            assert!(p.rules.elimination_goal.is_some(), "goal for {id}");
            assert!(!p.rules.starting_weapons.is_empty(), "loadout for {id}");
        }
        let blitz = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_Blitz_Default")
            .unwrap();
        assert!(blitz.rules.storm_speed_multiplier > 1.0);
        assert_eq!(blitz.rules.harvest_multiplier, 1.5);
        assert_eq!(blitz.rules.loot_spawn_multiplier, 2.0);
        let teams20 = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_TeamsOf20")
            .unwrap();
        assert_eq!(teams20.rules.max_teams, 5);
        assert_eq!(teams20.rules.team_size, 20);
        assert_eq!(teams20.rules.max_players, 100);
        let party = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_PartyRoyale")
            .unwrap();
        assert_eq!(party.rules.weapon_damage_multiplier, 0.0);
        let battlelab = catalog
            .iter()
            .find(|p| p.playlist_id == "Playlist_BattleLab")
            .unwrap();
        assert!(battlelab.rules.custom_match_settings);
        assert!(battlelab.rules.bot_grenades);
    }

    #[test]
    fn merge_adds_discovered_playlists_without_duplicates() {
        let discovered = DiscoveredRegistry {
            build_version: "40.10".to_string(),
            playlists: vec![
                DiscoveredAsset::simple("Playlist_DefaultSolo", "FortPlaylistAthena"),
                DiscoveredAsset::simple("Playlist_Custom_SecretMode", "FortPlaylistAthena"),
            ],
            ..Default::default()
        };
        let merged = merge_playlist_catalog(&discovered);
        let catalog_count = curated_playlist_catalog().len();
        assert_eq!(merged.len(), catalog_count + 1);
        assert!(merged
            .iter()
            .any(|p| p.playlist_id == "Playlist_Custom_SecretMode"));
        let solo = merged
            .iter()
            .find(|p| p.playlist_id == "Playlist_DefaultSolo")
            .unwrap();
        assert_eq!(solo.source, "catalog+discovered");
    }

    #[test]
    fn era_detection_follows_chapters() {
        assert_eq!(detect_client_era("8.51"), ClientEra::LegacyCreative);
        assert_eq!(detect_client_era("19.00"), ClientEra::DiscoveryV1);
        assert_eq!(detect_client_era("27.00"), ClientEra::DiscoveryV2);
        assert_eq!(detect_client_era("40.10"), ClientEra::ModernLinks);
    }
}
