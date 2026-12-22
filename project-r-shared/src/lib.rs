use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRConfig {
    pub project: ProjectSection,
    pub network: NetworkSection,
    pub storage: StorageSection,
    pub launcher: LauncherSection,
    pub economy: EconomySection,
    pub shop_ai: ShopAiSection,
    pub shield: ShieldSection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSection {
    pub name: String,
    pub edition: String,
    pub build_version: String,
    pub engine_version: String,
    pub mode: String,
    pub progression_mode: ProgressionMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressionMode {
    UnlockAll,
    Progression,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkSection {
    pub bind_address: String,
    pub http_eos_port: u16,
    pub xmpp_ws_port: u16,
    pub admin_api_port: u16,
    pub gameserver_udp_port: u16,
    pub net_tick_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageSection {
    pub database_dir: String,
    pub database_file: String,
    pub pak_data_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherSection {
    pub game_executable: String,
    pub hook_dll: String,
    pub gameserver_dll: String,
    pub discord_bridge: String,
    pub backend_executable: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomySection {
    pub starting_vbucks: i64,
    pub starting_return_tickets: u32,
    pub reward_per_elim: i64,
    pub reward_per_win: i64,
    pub reward_per_stw_mission: i64,
    pub reward_per_creative_15m: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopAiSection {
    pub rotation_hours: u64,
    pub daily_slots: usize,
    pub featured_slots: usize,
    pub curated_bundle_slots: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShieldSection {
    pub enabled: bool,
    pub enforce_loopback_only: bool,
    pub verify_dll_signatures: bool,
    pub telemetry_interval_secs: u64,
}

impl Default for ProjectRConfig {
    fn default() -> Self {
        Self {
            project: ProjectSection {
                name: "Project R".to_string(),
                edition: "Chapter 5 Season 4".to_string(),
                build_version: "31.40".to_string(),
                engine_version: "UE 5.4".to_string(),
                mode: "offline_single_player".to_string(),
                progression_mode: ProgressionMode::UnlockAll,
            },
            network: NetworkSection {
                bind_address: "127.0.0.1".to_string(),
                http_eos_port: 3551,
                xmpp_ws_port: 3552,
                admin_api_port: 3553,
                gameserver_udp_port: 7777,
                net_tick_rate: 60,
            },
            storage: StorageSection {
                database_dir: "./ProjectR_Data".to_string(),
                database_file: "./ProjectR_Data/projectr_vault.redb".to_string(),
                pak_data_dir: "./ProjectR_Data".to_string(),
            },
            launcher: LauncherSection {
                game_executable: "FortniteClient-Win64-Shipping.exe".to_string(),
                hook_dll: "ProjectR_Hook.dll".to_string(),
                gameserver_dll: "ProjectR_GS.dll".to_string(),
                discord_bridge: "ProjectR-Bot.exe".to_string(),
                backend_executable: "ProjectR-Backend.exe".to_string(),
            },
            economy: EconomySection {
                starting_vbucks: 13500,
                starting_return_tickets: 3,
                reward_per_elim: 50,
                reward_per_win: 500,
                reward_per_stw_mission: 200,
                reward_per_creative_15m: 75,
            },
            shop_ai: ShopAiSection {
                rotation_hours: 24,
                daily_slots: 12,
                featured_slots: 8,
                curated_bundle_slots: 4,
            },
            shield: ShieldSection {
                enabled: true,
                enforce_loopback_only: true,
                verify_dll_signatures: true,
                telemetry_interval_secs: 15,
            },
        }
    }
}

impl ProjectRConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = toml::from_str(&raw).unwrap_or_default();
        // Enforce strict loopback isolation regardless of external edits.
        cfg.network.bind_address = "127.0.0.1".to_string();
        cfg.network.net_tick_rate = 60;
        cfg
    }

    pub fn http_addr(&self) -> String {
        format!("127.0.0.1:{}", self.network.http_eos_port)
    }

    pub fn xmpp_addr(&self) -> String {
        format!("127.0.0.1:{}", self.network.xmpp_ws_port)
    }

    pub fn admin_addr(&self) -> String {
        format!("127.0.0.1:{}", self.network.admin_api_port)
    }

    pub fn gameserver_addr(&self) -> String {
        format!("127.0.0.1:{}", self.network.gameserver_udp_port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpProfileId {
    Athena,
    CommonCore,
    Campaign,
    Theater0,
    Theater1,
    Theater2,
    Outpost,
    Creative,
}

impl McpProfileId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Athena => "athena",
            Self::CommonCore => "common_core",
            Self::Campaign => "campaign",
            Self::Theater0 => "theater0",
            Self::Theater1 => "theater1",
            Self::Theater2 => "theater2",
            Self::Outpost => "outpost",
            Self::Creative => "creative",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "athena" => Some(Self::Athena),
            "common_core" => Some(Self::CommonCore),
            "campaign" => Some(Self::Campaign),
            "theater0" => Some(Self::Theater0),
            "theater1" => Some(Self::Theater1),
            "theater2" => Some(Self::Theater2),
            "outpost" => Some(Self::Outpost),
            "creative" => Some(Self::Creative),
            _ => None,
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Athena,
            Self::CommonCore,
            Self::Campaign,
            Self::Theater0,
            Self::Theater1,
            Self::Theater2,
            Self::Outpost,
            Self::Creative,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpItem {
    pub template_id: String,
    pub attributes: serde_json::Value,
    pub quantity: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProfile {
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub rvn: u64,
    pub wipe_number: u32,
    pub account_id: String,
    pub profile_id: String,
    pub version: String,
    pub items: BTreeMap<String, McpItem>,
    pub stats: serde_json::Value,
    pub command_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProfileChange {
    pub change_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<McpItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProfileRevisionWrapper {
    pub revision: u64,
    pub profile_id: String,
    pub profile_changes_base_revision: u64,
    pub profile_changes: Vec<McpProfileChange>,
    pub profile_command_revision: u64,
    pub server_time: DateTime<Utc>,
    pub response_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResponse {
    pub profile_revision: u64,
    pub profile_id: String,
    pub profile_changes_base_revision: u64,
    pub profile_changes: Vec<McpProfileChange>,
    pub profile_command_revision: u64,
    pub server_time: DateTime<Utc>,
    pub multi_update: Vec<McpProfileRevisionWrapper>,
    pub notifications: Vec<serde_json::Value>,
    pub response_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseHistoryEntry {
    pub purchase_id: String,
    pub offer_id: String,
    pub template_ids: Vec<String>,
    pub total_mtx_paid: i64,
    pub purchased_at: DateTime<Utc>,
    pub refunded: bool,
    pub free_undo_eligible_until: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestProgress {
    pub quest_id: String,
    pub category: QuestCategory,
    pub title: String,
    pub current: u32,
    pub target: u32,
    pub xp_reward: u32,
    pub vbucks_reward: i64,
    pub completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestCategory {
    Daily,
    Weekly,
    Milestone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StwMissionNode {
    pub mission_guid: String,
    pub theater_id: String,
    pub zone_name: String,
    pub mission_name: String,
    pub recommended_power_level: u32,
    pub vbucks_reward: i64,
    pub playable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockerV4SlotEntry {
    pub item_id: String,
    pub template_id: String,
    pub variants: Vec<VariantSelection>,
    pub lego_style_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantSelection {
    pub channel: String,
    pub active: String,
    pub owned: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockerV4Slots {
    pub character: Option<LockerV4SlotEntry>,
    pub backpack: Option<LockerV4SlotEntry>,
    pub pickaxe: Option<LockerV4SlotEntry>,
    pub glider: Option<LockerV4SlotEntry>,
    pub skydive_contrail: Option<LockerV4SlotEntry>,
    pub dance: Vec<Option<LockerV4SlotEntry>>,
    pub item_wrap: Vec<Option<LockerV4SlotEntry>>,
    pub music_pack: Option<LockerV4SlotEntry>,
    pub loading_screen: Option<LockerV4SlotEntry>,
    pub vehicle_body: Option<LockerV4SlotEntry>,
    pub vehicle_wheel: Option<LockerV4SlotEntry>,
    pub vehicle_boost: Option<LockerV4SlotEntry>,
    pub instrument_guitar: Option<LockerV4SlotEntry>,
    pub instrument_bass: Option<LockerV4SlotEntry>,
    pub instrument_drums: Option<LockerV4SlotEntry>,
    pub instrument_mic: Option<LockerV4SlotEntry>,
    pub instrument_keytar: Option<LockerV4SlotEntry>,
    pub jam_tracks: Vec<Option<LockerV4SlotEntry>>,
}

impl Default for LockerV4Slots {
    fn default() -> Self {
        Self {
            character: Some(LockerV4SlotEntry {
                item_id: "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold".to_string(),
                template_id: "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold".to_string(),
                variants: vec![VariantSelection {
                    channel: "Progressive".to_string(),
                    active: "Stage4_SolidGold".to_string(),
                    owned: vec![
                        "Stage1".to_string(),
                        "Stage2".to_string(),
                        "Stage3".to_string(),
                        "Stage4_SolidGold".to_string(),
                    ],
                }],
                lego_style_id: Some("Juno_CID_690_Midas_Gold".to_string()),
            }),
            backpack: None,
            pickaxe: Some(LockerV4SlotEntry {
                item_id: "AthenaPickaxe:DefaultPickaxe".to_string(),
                template_id: "AthenaPickaxe:DefaultPickaxe".to_string(),
                variants: vec![],
                lego_style_id: None,
            }),
            glider: Some(LockerV4SlotEntry {
                item_id: "AthenaGlider:DefaultGlider".to_string(),
                template_id: "AthenaGlider:DefaultGlider".to_string(),
                variants: vec![],
                lego_style_id: None,
            }),
            skydive_contrail: None,
            dance: vec![None; 6],
            item_wrap: vec![None; 7],
            music_pack: None,
            loading_screen: None,
            vehicle_body: Some(LockerV4SlotEntry {
                item_id: "VehicleCosmetics_Body:CarBody_Octane_Classic".to_string(),
                template_id: "VehicleCosmetics_Body:CarBody_Octane_Classic".to_string(),
                variants: vec![],
                lego_style_id: None,
            }),
            vehicle_wheel: None,
            vehicle_boost: None,
            instrument_guitar: Some(LockerV4SlotEntry {
                item_id: "SparksGuitar:Sparks_Guitar_Classic".to_string(),
                template_id: "SparksGuitar:Sparks_Guitar_Classic".to_string(),
                variants: vec![],
                lego_style_id: None,
            }),
            instrument_bass: None,
            instrument_drums: None,
            instrument_mic: None,
            instrument_keytar: None,
            jam_tracks: vec![None; 8],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockerV4Loadout {
    pub loadout_id: String,
    pub deployment_id: String,
    pub account_id: String,
    pub name: String,
    pub active: bool,
    pub slots: LockerV4Slots,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountVault {
    pub account_id: String,
    pub display_name: String,
    pub progression_mode: ProgressionMode,
    pub vbucks: i64,
    pub return_tickets: u32,
    pub battle_pass_level: u32,
    pub battle_stars: u32,
    pub xp: u64,
    pub solid_gold_peely_level: u32,
    pub scratched_8ball_percent: u8,
    pub stw_power_level: u32,
    pub stw_twine_peaks_unlocked: bool,
    pub profiles: BTreeMap<String, McpProfile>,
    pub locker_v4_loadouts: BTreeMap<String, LockerV4Loadout>,
    pub active_locker_v4_id: String,
    pub purchase_history: Vec<PurchaseHistoryEntry>,
    pub quests: Vec<QuestProgress>,
    pub stw_missions: Vec<StwMissionNode>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopAiEntry {
    pub offer_id: String,
    pub dev_name: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub template_ids: Vec<String>,
    pub price_vbucks: i64,
    pub ai_affinity_score: f32,
    pub bundle: bool,
    pub lego_compatible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopAiCatalog {
    pub rotation_id: String,
    pub generated_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub curator_summary: String,
    pub featured: Vec<ShopAiEntry>,
    pub daily: Vec<ShopAiEntry>,
    pub curated_bundles: Vec<ShopAiEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseCatalogRequest {
    pub offer_id: String,
    pub currency: String,
    pub expected_total_price: i64,
    pub game_context: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefundMtxRequest {
    pub purchase_id: String,
    pub use_free_undo: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRewardRequest {
    pub account_id: Option<String>,
    pub mode: MatchRewardMode,
    pub eliminations: u32,
    pub victory_royale: bool,
    pub creative_minutes: u32,
    pub stw_mission_completed: bool,
    pub xp_earned: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchRewardMode {
    BattleRoyale,
    SaveTheWorld,
    Creative,
    PartyRoyale,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRewardResponse {
    pub account_id: String,
    pub vbucks_awarded: i64,
    pub new_vbucks_balance: i64,
    pub new_battle_pass_level: u32,
    pub new_xp: u64,
    pub breakdown: MatchRewardBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRewardBreakdown {
    pub elimination_vbucks: i64,
    pub win_vbucks: i64,
    pub stw_vbucks: i64,
    pub creative_party_vbucks: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AdminLockerCommand {
    Grant {
        account_id: Option<String>,
        template_id: String,
        quantity: Option<i64>,
        variants: Option<Vec<VariantSelection>>,
    },
    Revoke {
        account_id: Option<String>,
        template_id: String,
    },
    Pack {
        account_id: Option<String>,
        pack_id: String,
    },
    Bulk {
        account_id: Option<String>,
        template_ids: Vec<String>,
    },
    ProgressiveLevel {
        account_id: Option<String>,
        template_id: String,
        level: u32,
    },
    SetVbucks {
        account_id: Option<String>,
        amount: i64,
    },
    ResetRefundTickets {
        account_id: Option<String>,
        tickets: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminModeToggleRequest {
    pub account_id: Option<String>,
    pub progression_mode: ProgressionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShieldTelemetryEvent {
    pub event_id: String,
    pub timestamp: DateTime<Utc>,
    pub process_name: String,
    pub loopback_verified: bool,
    pub hook_integrity_ok: bool,
    pub gameserver_tick_rate: u32,
    pub status: ShieldStatus,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldStatus {
    Nominal,
    Warning,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShieldIntegrityReport {
    pub shield_version: String,
    pub offline_isolated: bool,
    pub bound_endpoints: Vec<String>,
    pub total_events: usize,
    pub last_event: Option<ShieldTelemetryEvent>,
}
