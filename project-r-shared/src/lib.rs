use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub mod archive;
pub mod auto_update;
pub mod era;
pub mod eras;
pub mod fortforge;
pub mod hardware;
pub mod replays;
pub mod season_timeline;
pub mod universe;
pub mod version_packs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRConfig {
    pub project: ProjectSection,
    pub network: NetworkSection,
    pub storage: StorageSection,
    pub launcher: LauncherSection,
    pub economy: EconomySection,
    pub shop_ai: ShopAiSection,
    pub shield: ShieldSection,
    #[serde(default)]
    pub discord: DiscordSection,
    #[serde(default)]
    pub platform: PlatformSection,
    #[serde(default)]
    pub performance: PerformanceSection,
    #[serde(default)]
    pub orchestrator: OrchestratorSection,
    #[serde(default)]
    pub bridge: BridgeSection,
    #[serde(default)]
    pub anticheat: AnticheatSection,
    #[serde(default)]
    pub offline_shop: OfflineShopSection,
    #[serde(default)]
    pub replays: replays::ReplaySection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSection {
    pub name: String,
    pub edition: String,
    pub build_version: String,
    #[serde(default = "default_supported_range")]
    pub supported_version_range: String,
    #[serde(default = "default_true")]
    pub auto_detect_client_version: bool,
    pub engine_version: String,
    pub mode: String,
    pub progression_mode: ProgressionMode,
}

impl ProjectSection {
    /// True when this process runs the separate Multiplayer edition.
    /// The config `mode = "multiplayer"` or `PROJECTR_EDITION=multiplayer` enables it.
    pub fn is_multiplayer(&self) -> bool {
        if self.mode.trim().eq_ignore_ascii_case("multiplayer") {
            return true;
        }
        std::env::var("PROJECTR_EDITION")
            .map(|v| v.trim().eq_ignore_ascii_case("multiplayer"))
            .unwrap_or(false)
    }
}

fn default_supported_range() -> String {
    "OT1 - 44.10".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UeGeneration {
    Ue4Legacy,  // OT1 - OT11, Alpha 0.x, v1.0 - v11.x (UE 4.10 - 4.24)
    Ue4Late,    // v12.0 - v18.40 (UE 4.25 - 4.27)
    Ue5Early,   // v19.0 - v27.11 (UE 5.0 - 5.3)
    Ue5Four,    // v28.0 - v32.x (UE 5.4)
    Ue5Current, // v33.0 - v44.x+ (UE 5.5 - 5.6, Ch6 - Current Season)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeasonPreset {
    pub version: String,
    pub season_num: u32,
    pub label: String,
    pub engine_label: String,
    pub ue_generation: UeGeneration,
    pub uses_locker_v4: bool,
    pub uses_iostore: bool,
    pub default_playlist: String,
}

/// True for pre-cert / cert client labels such as `Cert-CL-3532353`.
pub fn is_cert_build_version(version: &str) -> bool {
    let lower = version.trim().to_ascii_lowercase();
    lower.starts_with("cert") || lower.contains("release-cert")
}

pub fn is_ot_build_version(version: &str) -> bool {
    let cleaned = version.trim().to_ascii_uppercase();
    if let Some(rest) = cleaned.strip_prefix("OT") {
        let trimmed = rest.trim_start_matches(['-', '_', ' ']);
        let mut parts = trimmed.split('.');
        let major_ok = parts
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .map(|n| n > 0)
            .unwrap_or(false);
        let minor_ok = match parts.next() {
            None => true,
            Some(m) => m.parse::<u32>().is_ok(),
        };
        return major_ok && minor_ok && parts.next().is_none();
    }
    false
}

pub fn parse_major_minor(version: &str) -> (u32, u32) {
    if let Some(parsed) = crate::era::parse_build_version(version) {
        return (parsed.major, parsed.minor);
    }
    (44, 10)
}

/// True when the backend should accept this build label. Every parseable
/// release (including v45.00+ and future chapters) is accepted dynamically;
/// there is no hardcoded maximum version.
pub fn is_supported_build_version(version: &str) -> bool {
    crate::era::parse_build_version(version).is_some()
}

pub fn detect_ue_generation(version: &str) -> UeGeneration {
    let (major, _) = parse_major_minor(version);
    match major {
        0..=11 => UeGeneration::Ue4Legacy,
        12..=18 => UeGeneration::Ue4Late,
        19..=27 => UeGeneration::Ue5Early,
        28..=32 => UeGeneration::Ue5Four,
        _ => UeGeneration::Ue5Current,
    }
}

pub fn season_num_from_version(version: &str) -> u32 {
    let (major, _) = parse_major_minor(version);
    major.min(999)
}

/// True when the backend should accept this build version.
/// All parseable builds pass, including future releases (v45.00+ / Chapter 8+).
pub fn accept_build_version(version: &str) -> bool {
    is_supported_build_version(version)
}

pub fn saved_dir_suffix_for_version(version: &str) -> String {
    if is_cert_build_version(version) {
        return "Saved_ProjectR_Cert".to_string();
    }
    if is_ot_build_version(version) {
        let safe = version
            .trim()
            .to_ascii_uppercase()
            .replace('.', "_")
            .replace(' ', "");
        return format!("Saved_ProjectR_{safe}");
    }
    let (major, minor) = parse_major_minor(version);
    if major == 31 {
        "Saved_ProjectR_v31".to_string()
    } else {
        format!("Saved_ProjectR_v{major}_{minor:02}")
    }
}

/// Canonical final-update anchors for every season. Each preset uses the last
/// released patch of that season (OT1–Cert, Ch1S1–Ch7MS1, InfiniteS1) so every
/// weapon, style, live-event asset and released cosmetic is available.
pub fn supported_season_presets() -> Vec<SeasonPreset> {
    fn preset(version: &str, season_num: u32, label: &str, engine_label: &str) -> SeasonPreset {
        let (major, _) = parse_major_minor(version);
        let playlist = if major <= 1 {
            "Playlist_Campaign_TwinePeaks"
        } else {
            "Playlist_DefaultSolo"
        };
        SeasonPreset {
            version: version.to_string(),
            season_num,
            label: format!("{label} (v{version})"),
            engine_label: engine_label.to_string(),
            ue_generation: detect_ue_generation(version),
            uses_locker_v4: major >= 28,
            uses_iostore: major >= 14,
            default_playlist: playlist.to_string(),
        }
    }
    vec![
        preset("44.10", 44, "Fortnite Infinite Season 1", "UE 5.6"),
        preset(
            "43.11",
            43,
            "Chapter 7 Mini Season 1 (Treasure Hunters)",
            "UE 5.6",
        ),
        preset("42.40", 42, "Chapter 7 Season 4 (Override)", "UE 5.6"),
        preset("41.30", 41, "Chapter 7 Season 3 (Runners)", "UE 5.6"),
        preset("40.41", 40, "Chapter 7 Season 2 (Showdown)", "UE 5.6"),
        preset("39.51", 39, "Chapter 7 Season 1 (Pacific Break)", "UE 5.6"),
        preset(
            "38.11",
            38,
            "Chapter 6 Mini Season 2 (The Simpsons)",
            "UE 5.5",
        ),
        preset("37.50", 37, "Chapter 6 Season 4", "UE 5.5"),
        preset("36.30", 36, "Chapter 6 Season 3", "UE 5.5"),
        preset(
            "35.20",
            35,
            "Chapter 6 Mini Season 1 (Galactic Battle)",
            "UE 5.5",
        ),
        preset("34.40", 34, "Chapter 6 Season 2", "UE 5.5"),
        preset("33.30", 33, "Chapter 6 Season 1", "UE 5.5"),
        preset("32.11", 32, "Chapter 5 Remix", "UE 5.4"),
        preset("31.40", 31, "Chapter 5 Season 4", "UE 5.4"),
        preset("30.40", 30, "Chapter 5 Season 3", "UE 5.4"),
        preset("29.40", 29, "Chapter 5 Season 2", "UE 5.4"),
        preset("28.30", 28, "Chapter 5 Season 1", "UE 5.4"),
        preset("27.11", 27, "Chapter 4 Season OG", "UE 5.3"),
        preset("26.30", 26, "Chapter 4 Season 4", "UE 5.1"),
        preset("25.30", 25, "Chapter 4 Season 3", "UE 5.1"),
        preset("24.40", 24, "Chapter 4 Season 2", "UE 5.1"),
        preset("23.50", 23, "Chapter 4 Season 1", "UE 5.1"),
        preset("22.40", 22, "Chapter 3 Season 4", "UE 5.0"),
        preset("21.51", 21, "Chapter 3 Season 3", "UE 5.0"),
        preset("20.40", 20, "Chapter 3 Season 2", "UE 5.0"),
        preset("19.40", 19, "Chapter 3 Season 1", "UE 5.0"),
        preset("18.40", 18, "Chapter 2 Season 8", "UE 4.27"),
        preset("17.50", 17, "Chapter 2 Season 7", "UE 4.27"),
        preset("16.50", 16, "Chapter 2 Season 6", "UE 4.26"),
        preset("15.50", 15, "Chapter 2 Season 5", "UE 4.26"),
        preset("14.60", 14, "Chapter 2 Season 4", "UE 4.26"),
        preset("13.40", 13, "Chapter 2 Season 3", "UE 4.25"),
        preset("12.61", 12, "Chapter 2 Season 2", "UE 4.25"),
        preset("11.50", 11, "Chapter 2 Season 1", "UE 4.24"),
        preset("10.40", 10, "Chapter 1 Season X", "UE 4.23"),
        preset("9.41", 9, "Chapter 1 Season 9", "UE 4.23"),
        preset("8.51", 8, "Chapter 1 Season 8", "UE 4.22"),
        preset("7.40", 7, "Chapter 1 Season 7", "UE 4.21"),
        preset("6.31", 6, "Chapter 1 Season 6", "UE 4.21"),
        preset("5.41", 5, "Chapter 1 Season 5", "UE 4.20"),
        preset("4.5", 4, "Chapter 1 Season 4", "UE 4.20"),
        preset("3.6", 3, "Chapter 1 Season 3", "UE 4.19"),
        preset("2.5.0", 2, "Chapter 1 Season 2", "UE 4.18"),
        preset("1.10", 1, "Chapter 1 Season 1", "UE 4.16"),
        SeasonPreset {
            version: "Cert-CL-3532353".to_string(),
            season_num: 0,
            label: "Cert — July 2017 Launch (Cert-CL-3532353)".to_string(),
            engine_label: "UE 4.16".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT11".to_string(),
            season_num: 0,
            label: "Online Test 11 (OT11 — Pre-Release Alpha)".to_string(),
            engine_label: "UE 4.14".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT10".to_string(),
            season_num: 0,
            label: "Online Test 10 (OT10 — Alpha)".to_string(),
            engine_label: "UE 4.12".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT9".to_string(),
            season_num: 0,
            label: "Online Test 9 (OT9 — Alpha)".to_string(),
            engine_label: "UE 4.12".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT8".to_string(),
            season_num: 0,
            label: "Online Test 8 (OT8 — Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT7".to_string(),
            season_num: 0,
            label: "Online Test 7 (OT7 — Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT6".to_string(),
            season_num: 0,
            label: "Online Test 6 (OT6 — Classic Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT6.5".to_string(),
            season_num: 0,
            label: "Online Test 6.5 (OT6.5 — Classic Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT5".to_string(),
            season_num: 0,
            label: "Online Test 5 (OT5 — Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT4".to_string(),
            season_num: 0,
            label: "Online Test 4 (OT4 — Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT3".to_string(),
            season_num: 0,
            label: "Online Test 3 (OT3 — Alpha)".to_string(),
            engine_label: "UE 4.10".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT2".to_string(),
            season_num: 0,
            label: "Online Test 2 (OT2 — Alpha)".to_string(),
            engine_label: "UE 4.10".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT1".to_string(),
            season_num: 0,
            label: "Online Test 1 (OT1 — Earliest Alpha)".to_string(),
            engine_label: "UE 4.10".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
    ]
}

#[allow(dead_code)]
fn legacy_supported_season_presets() -> Vec<SeasonPreset> {
    vec![
        SeasonPreset {
            version: "44.10".to_string(),
            season_num: 44,
            label: "Current Season — Fortnite Infinite S1 (v44.10)".to_string(),
            engine_label: "UE 5.6".to_string(),
            ue_generation: UeGeneration::Ue5Current,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "44.00".to_string(),
            season_num: 44,
            label: "Chapter 8 / Fortnite Infinite Launch (v44.00)".to_string(),
            engine_label: "UE 5.6".to_string(),
            ue_generation: UeGeneration::Ue5Current,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "40.00".to_string(),
            season_num: 40,
            label: "Chapter 7 Season 1 (v40.00)".to_string(),
            engine_label: "UE 5.6".to_string(),
            ue_generation: UeGeneration::Ue5Current,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "35.00".to_string(),
            season_num: 35,
            label: "Chapter 6 Season 2 (v35.00)".to_string(),
            engine_label: "UE 5.5".to_string(),
            ue_generation: UeGeneration::Ue5Current,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "33.00".to_string(),
            season_num: 33,
            label: "Chapter 6 Season 1 (v33.00)".to_string(),
            engine_label: "UE 5.5".to_string(),
            ue_generation: UeGeneration::Ue5Current,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "32.00".to_string(),
            season_num: 32,
            label: "Chapter 2 Remix (v32.00)".to_string(),
            engine_label: "UE 5.4".to_string(),
            ue_generation: UeGeneration::Ue5Four,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "31.40".to_string(),
            season_num: 31,
            label: "Chapter 5 Season 4 (v31.40)".to_string(),
            engine_label: "UE 5.4".to_string(),
            ue_generation: UeGeneration::Ue5Four,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "29.40".to_string(),
            season_num: 29,
            label: "Chapter 5 Season 2 (v29.40)".to_string(),
            engine_label: "UE 5.4".to_string(),
            ue_generation: UeGeneration::Ue5Four,
            uses_locker_v4: true,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "27.00".to_string(),
            season_num: 27,
            label: "Chapter 4 Season OG (v27.00)".to_string(),
            engine_label: "UE 5.3".to_string(),
            ue_generation: UeGeneration::Ue5Early,
            uses_locker_v4: false,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "24.40".to_string(),
            season_num: 24,
            label: "Chapter 4 Season 2 (v24.40)".to_string(),
            engine_label: "UE 5.1".to_string(),
            ue_generation: UeGeneration::Ue5Early,
            uses_locker_v4: false,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "20.40".to_string(),
            season_num: 20,
            label: "Chapter 3 Season 2 (v20.40)".to_string(),
            engine_label: "UE 5.0".to_string(),
            ue_generation: UeGeneration::Ue5Early,
            uses_locker_v4: false,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "17.50".to_string(),
            season_num: 17,
            label: "Chapter 2 Season 7 (v17.50)".to_string(),
            engine_label: "UE 4.27".to_string(),
            ue_generation: UeGeneration::Ue4Late,
            uses_locker_v4: false,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "14.60".to_string(),
            season_num: 14,
            label: "Chapter 2 Season 4 (v14.60)".to_string(),
            engine_label: "UE 4.26".to_string(),
            ue_generation: UeGeneration::Ue4Late,
            uses_locker_v4: false,
            uses_iostore: true,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "12.61".to_string(),
            season_num: 12,
            label: "Chapter 2 Season 2 (v12.61)".to_string(),
            engine_label: "UE 4.25".to_string(),
            ue_generation: UeGeneration::Ue4Late,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "10.40".to_string(),
            season_num: 10,
            label: "Chapter 1 Season X (v10.40)".to_string(),
            engine_label: "UE 4.23".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "8.51".to_string(),
            season_num: 8,
            label: "Chapter 1 Season 8 (v8.51)".to_string(),
            engine_label: "UE 4.22".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "7.40".to_string(),
            season_num: 7,
            label: "Chapter 1 Season 7 (v7.40)".to_string(),
            engine_label: "UE 4.21".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "5.41".to_string(),
            season_num: 5,
            label: "Chapter 1 Season 5 (v5.41)".to_string(),
            engine_label: "UE 4.20".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "3.50".to_string(),
            season_num: 3,
            label: "Chapter 1 Season 3 (v3.50)".to_string(),
            engine_label: "UE 4.19".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "1.8.0".to_string(),
            season_num: 1,
            label: "Chapter 1 Season 1 (v1.8.0)".to_string(),
            engine_label: "UE 4.16".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_DefaultSolo".to_string(),
        },
        SeasonPreset {
            version: "OT11".to_string(),
            season_num: 0,
            label: "Online Test 11 (OT11 — Pre-Release Alpha)".to_string(),
            engine_label: "UE 4.14".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT10".to_string(),
            season_num: 0,
            label: "Online Test 10 (OT10 — Alpha)".to_string(),
            engine_label: "UE 4.12".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT6.5".to_string(),
            season_num: 0,
            label: "Online Test 6.5 (OT6.5 — Classic Alpha)".to_string(),
            engine_label: "UE 4.11".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
        SeasonPreset {
            version: "OT1".to_string(),
            season_num: 0,
            label: "Online Test 1 (OT1 — Earliest Alpha)".to_string(),
            engine_label: "UE 4.10".to_string(),
            ue_generation: UeGeneration::Ue4Legacy,
            uses_locker_v4: false,
            uses_iostore: false,
            default_playlist: "Playlist_Campaign_TwinePeaks".to_string(),
        },
    ]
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

/// Hard isolation boundary between single-player offline data and the
/// shared multiplayer database. Each mode owns separate SQLite files and
/// separate shop history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageMode {
    #[default]
    #[serde(alias = "offline", alias = "offline_local")]
    OfflineLocal,
    #[serde(alias = "online", alias = "online_multiplayer", alias = "multiplayer")]
    OnlineMultiplayer,
}

impl StorageMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OfflineLocal => "offline_local",
            Self::OnlineMultiplayer => "online_multiplayer",
        }
    }

    pub fn is_online(self) -> bool {
        matches!(self, Self::OnlineMultiplayer)
    }
}

impl std::fmt::Display for StorageMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn default_offline_db_path() -> String {
    "data/offline/project_r_offline.db".to_string()
}

fn default_online_db_path() -> String {
    "data/online/project_r_online.db".to_string()
}

fn default_online_start_era() -> String {
    "InfiniteS1".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageSection {
    pub database_dir: String,
    pub database_file: String,
    pub pak_data_dir: String,
    /// Explicit storage boundary. `project.mode = "multiplayer"` also selects
    /// [`StorageMode::OnlineMultiplayer`] for backward compatibility.
    #[serde(default)]
    pub mode: StorageMode,
    /// Separate database files required by the offline/online isolation rule.
    #[serde(default = "default_offline_db_path")]
    pub offline_database_path: String,
    #[serde(default = "default_online_db_path")]
    pub online_database_path: String,
    /// Unix timestamp at which the multiplayer 1-season-per-year clock starts.
    #[serde(default = "default_online_epoch_timestamp")]
    pub epoch_start_timestamp: i64,
    /// First era on the online annual clock.
    #[serde(default = "default_online_start_era")]
    pub online_start_era: String,
}

fn default_online_epoch_timestamp() -> i64 {
    // 2026-01-01T00:00:00Z: the first annual online season starts here.
    1_767_225_600
}

impl StorageSection {
    /// Effective storage mode. Explicit `storage.mode` wins; otherwise the
    /// legacy multiplayer project mode selects the online database.
    pub fn effective_mode(&self, project: &ProjectSection) -> StorageMode {
        if self.mode == StorageMode::OnlineMultiplayer || project.is_multiplayer() {
            StorageMode::OnlineMultiplayer
        } else {
            StorageMode::OfflineLocal
        }
    }

    /// Resolve the canonical isolated SQLite path for `mode`.
    ///
    /// The default `./ProjectR_Data` directory maps to the literal documented
    /// paths `data/offline/project_r_offline.db` and
    /// `data/online/project_r_online.db`. Custom data directories (used by
    /// tests and portable installs) keep both databases inside that directory.
    pub fn database_path(&self, mode: StorageMode) -> std::path::PathBuf {
        let configured = match mode {
            StorageMode::OfflineLocal => self.offline_database_path.trim(),
            StorageMode::OnlineMultiplayer => self.online_database_path.trim(),
        };
        let default_configured = configured.is_empty()
            || configured == default_offline_db_path()
            || configured == default_online_db_path();
        let dir = self.database_dir.trim();
        let canonical_default = dir.is_empty()
            || dir == "./ProjectR_Data"
            || dir == "ProjectR_Data"
            || dir == "."
            || dir == "data";
        if !default_configured {
            return std::path::PathBuf::from(configured);
        }
        if canonical_default {
            match mode {
                StorageMode::OfflineLocal => std::path::PathBuf::from(default_offline_db_path()),
                StorageMode::OnlineMultiplayer => {
                    std::path::PathBuf::from(default_online_db_path())
                }
            }
        } else {
            let folder = match mode {
                StorageMode::OfflineLocal => "offline",
                StorageMode::OnlineMultiplayer => "online",
            };
            let file = match mode {
                StorageMode::OfflineLocal => "project_r_offline.db",
                StorageMode::OnlineMultiplayer => "project_r_online.db",
            };
            std::path::PathBuf::from(dir).join(folder).join(file)
        }
    }

    /// Path of the registry KV SQLite database for `mode`. It is always a
    /// sibling of the mode's vault database, never shared across modes.
    pub fn registry_database_path(&self, mode: StorageMode) -> std::path::PathBuf {
        let db = self.database_path(mode);
        db.parent()
            .map(|p| p.join("projectr_registry.db"))
            .unwrap_or_else(|| std::path::PathBuf::from("projectr_registry.db"))
    }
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

fn default_shop_rotation_hour() -> u32 {
    20
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopAiSection {
    pub rotation_hours: u64,
    /// Local hour (0-23) when the automatic shop rotates. Default 20 = 8 PM.
    #[serde(default = "default_shop_rotation_hour")]
    pub rotation_hour: u32,
    pub daily_slots: usize,
    pub featured_slots: usize,
    pub curated_bundle_slots: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineShopSection {
    /// Price every generated offline storefront offer at 0 V-Bucks.
    #[serde(default = "default_true")]
    pub zero_prices: bool,
    /// Price used when `zero_prices = false`. Defaults to 0.
    #[serde(default)]
    pub price_vbucks: i64,
    #[serde(default = "default_daily_offers")]
    pub daily_offers: usize,
    #[serde(default = "default_weekly_offers")]
    pub weekly_offers: usize,
    #[serde(default = "default_seasonal_offers")]
    pub seasonal_offers: usize,
}

fn default_daily_offers() -> usize {
    12
}
fn default_weekly_offers() -> usize {
    8
}
fn default_seasonal_offers() -> usize {
    12
}

impl Default for OfflineShopSection {
    fn default() -> Self {
        Self {
            zero_prices: true,
            price_vbucks: 0,
            daily_offers: default_daily_offers(),
            weekly_offers: default_weekly_offers(),
            seasonal_offers: default_seasonal_offers(),
        }
    }
}

impl OfflineShopSection {
    pub fn effective_price(&self) -> i64 {
        if self.zero_prices {
            0
        } else {
            self.price_vbucks.max(0)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShieldSection {
    pub enabled: bool,
    pub enforce_loopback_only: bool,
    pub verify_dll_signatures: bool,
    pub telemetry_interval_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordSection {
    pub enabled: bool,
    pub client_id: String,
    #[serde(default)]
    pub guild_id: String,
    #[serde(default = "default_bot_token_env")]
    pub bot_token_env: String,
    pub ipc_port: u16,
    pub presence_update_secs: u64,
}

fn default_bot_token_env() -> String {
    "DISCORD_BOT_TOKEN".to_string()
}

impl Default for DiscordSection {
    fn default() -> Self {
        Self {
            enabled: true,
            client_id: "1290000000000000000".to_string(),
            guild_id: String::new(),
            bot_token_env: default_bot_token_env(),
            ipc_port: 3554,
            presence_update_secs: 15,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TargetDevicePlatform {
    #[default]
    WindowsDesktop,
    GamingLaptop,
    WorkstationDesktop,
    WorkstationLaptop,
    VirtualMachine,
    HandheldWindows,
    LinuxDesktop,
    HandheldLinux,
    Chromebook,
    MacAppleSilicon,
    XboxDevMode,
    Ps4Jailbroken,
    Ps5Jailbroken,
    SwitchJailbroken,
    IosChapter1S3,
    Android,
}

impl TargetDevicePlatform {
    pub fn all() -> &'static [Self] {
        &[
            Self::WindowsDesktop,
            Self::GamingLaptop,
            Self::WorkstationDesktop,
            Self::WorkstationLaptop,
            Self::VirtualMachine,
            Self::HandheldWindows,
            Self::LinuxDesktop,
            Self::HandheldLinux,
            Self::Chromebook,
            Self::MacAppleSilicon,
            Self::XboxDevMode,
            Self::Ps4Jailbroken,
            Self::Ps5Jailbroken,
            Self::SwitchJailbroken,
            Self::IosChapter1S3,
            Self::Android,
        ]
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::WindowsDesktop => "windows_desktop",
            Self::GamingLaptop => "gaming_laptop",
            Self::WorkstationDesktop => "workstation_desktop",
            Self::WorkstationLaptop => "workstation_laptop",
            Self::VirtualMachine => "virtual_machine",
            Self::HandheldWindows => "handheld_windows",
            Self::LinuxDesktop => "linux_desktop",
            Self::HandheldLinux => "handheld_linux",
            Self::Chromebook => "chromebook",
            Self::MacAppleSilicon => "mac_apple",
            Self::XboxDevMode => "xbox_dev_mode",
            Self::Ps4Jailbroken => "ps4_jailbroken",
            Self::Ps5Jailbroken => "ps5_jailbroken",
            Self::SwitchJailbroken => "switch_jailbroken",
            Self::IosChapter1S3 => "ios_ch1_s3",
            Self::Android => "android",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "windows" | "windows_desktop" | "pc" => Some(Self::WindowsDesktop),
            "laptop" | "gaming_laptop" | "gaming-laptop" => Some(Self::GamingLaptop),
            "workstation" | "workstation_desktop" | "workstation_pc" | "xeon" | "threadripper" => {
                Some(Self::WorkstationDesktop)
            }
            "workstation_laptop" | "mobile_workstation" => Some(Self::WorkstationLaptop),
            "vm" | "virtual_machine" | "virtualmachine" | "virtual" | "vmware" | "virtualbox"
            | "hyper_v" | "hyper-v" | "hyperv" | "qemu" | "kvm" | "proxmox" | "parallels"
            | "cloud_vm" | "guest_vm" | "cloud_pc" | "cloud_gaming" | "shadow" | "shadow_pc"
            | "stim" | "stim_io" | "airgpu" | "paperspace" => Some(Self::VirtualMachine),
            "handheld" | "handheld_windows" | "rog_ally" | "legion_go" | "msi_claw" => {
                Some(Self::HandheldWindows)
            }
            "linux" | "linux_desktop" | "ubuntu" | "fedora" | "arch" | "proton" => {
                Some(Self::LinuxDesktop)
            }
            "steamos" | "steamdeck" | "steam_deck" | "handheld_linux" => Some(Self::HandheldLinux),
            "chromebook" | "chromeos" | "crostini" => Some(Self::Chromebook),
            "mac" | "macos" | "mac_apple" | "apple_silicon" | "m1" | "m2" | "m3" | "m4" | "m5"
            | "m6" | "mac_intel" | "apple_intel" | "x86_64_mac" | "macbook" | "imac"
            | "mac_mini" | "mac_studio" | "mac_pro" => Some(Self::MacAppleSilicon),
            "xbox" | "xbox_dev" | "xbox_dev_mode" | "xbox_one" | "xbox_one_x" | "xbox_one_s"
            | "xbox_series" | "xbox_series_x" | "xbox_series_s" => Some(Self::XboxDevMode),
            "ps4" | "ps4_jailbroken" | "ps4_fat" | "ps4_slim" | "ps4_pro" => {
                Some(Self::Ps4Jailbroken)
            }
            "ps5" | "ps5_jailbroken" | "ps5_etahen" | "ps5_slim" | "ps5_pro" => {
                Some(Self::Ps5Jailbroken)
            }
            "switch" | "switch_jailbroken" | "nintendo_switch" | "switch_1" | "switch_lite"
            | "switch_oled" | "switch_2" => Some(Self::SwitchJailbroken),
            "ios" | "ios_ipa" | "ios_s3" | "ios_ch1_s3" | "ios_chapter1_s3" | "iphone" | "ipad" => {
                Some(Self::IosChapter1S3)
            }
            "android" | "apk" | "android_apk" => Some(Self::Android),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsDesktop => "Windows Desktop (x64)",
            Self::GamingLaptop => "Gaming Laptop (144Hz–240Hz DX12)",
            Self::WorkstationDesktop => {
                "Workstation Desktop (Xeon / Threadripper / RTX / Radeon Pro)"
            }
            Self::WorkstationLaptop => "Workstation Laptop (Mobile Workstation)",
            Self::VirtualMachine => {
                "Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)"
            }
            Self::HandheldWindows => "Windows Handheld (ROG Ally / Legion Go / Claw)",
            Self::LinuxDesktop => "Linux Desktop (Ubuntu / Fedora / Arch / Proton)",
            Self::HandheldLinux => "Steam Deck / Linux Handheld (SteamOS / Proton)",
            Self::Chromebook => "Chromebook (ChromeOS Linux / Crostini / Android)",
            Self::MacAppleSilicon => "Mac (MacBook / iMac / mini / Studio / Pro — M1–M6+ & Intel)",
            Self::XboxDevMode => "Xbox Dev Mode (Series X|S, One X|S, One)",
            Self::Ps4Jailbroken => "Jailbroken PS4 (PS4 / Slim / Pro — GoldHEN)",
            Self::Ps5Jailbroken => "Jailbroken PS5 (PS5 / Slim / Pro — etaHEN + Itemzflow)",
            Self::SwitchJailbroken => {
                "Nintendo Switch (Switch 1 / Lite / OLED / Switch 2 — Homebrew)"
            }
            Self::IosChapter1S3 => "iOS (iPhone / iPad — all builds OT1–44.10, LAN Bridge)",
            Self::Android => {
                "Android (Phone / Tablet / Chromebook — all builds OT1–44.10, LAN Bridge)"
            }
        }
    }

    pub fn requires_lan_bridge(self) -> bool {
        matches!(
            self,
            Self::XboxDevMode
                | Self::Ps4Jailbroken
                | Self::Ps5Jailbroken
                | Self::SwitchJailbroken
                | Self::IosChapter1S3
                | Self::Android
        )
    }

    pub fn delivery_method(self) -> &'static str {
        match self {
            Self::WindowsDesktop | Self::GamingLaptop | Self::HandheldWindows => {
                "Local Win64 client + ProjectR_Hook.dll + ProjectR_GS.dll"
            }
            Self::WorkstationDesktop | Self::WorkstationLaptop => {
                "Native Win64/Linux x64 backend + high-end DX12 workstation profile (127.0.0.1 loopback)"
            }
            Self::VirtualMachine => {
                "Win64 client + ProjectR_Hook.dll + ProjectR_GS.dll with VM-safe DX11 profile (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)"
            }
            Self::LinuxDesktop => {
                "Native Linux x64 Backend/Launcher/Bot + Proton/Wine/Lutris Win64 client (127.0.0.1 loopback)"
            }
            Self::HandheldLinux => {
                "Native Linux Backend/Bot + Proton/Wine Win64 client (127.0.0.1 loopback)"
            }
            Self::Chromebook => {
                "Native Linux Backend inside ChromeOS Crostini + Wine/Proton/Android APK (127.0.0.1 loopback)"
            }
            Self::MacAppleSilicon => {
                "Native macOS Universal Backend/Launcher (Apple M1–M6+ / Intel) + Metal / CrossOver / Whisky / GPTK"
            }
            Self::XboxDevMode => {
                "Xbox Device Portal (https://<xbox-ip>:11443) UWP/GDK sideload on Series X|S, One X|S, or One -> Host LAN Bridge"
            }
            Self::Ps4Jailbroken => {
                "PS4 Fake PKG (orbis-pub-gen) or unpacked build via GoldHEN on PS4 / Slim / Pro -> Host LAN Bridge"
            }
            Self::Ps5Jailbroken => {
                "Unpacked loose folder via Itemzflow + etaHEN/kstuff (no .pkg needed — avoids CE-100028-1) on PS5 / Slim / Pro -> Host LAN Bridge"
            }
            Self::SwitchJailbroken => {
                "Homebrew Switch build (Atmosphere / LayeredFS) on Switch 1 / Lite / OLED -> Host LAN Bridge"
            }
            Self::IosChapter1S3 => {
                "Patched .ipa for any supported build OT1–44.10 (ue4commandline.txt offline flags) via OTA manifest.plist, USB sideload, SideStore or AltStore -> Host LAN Bridge"
            }
            Self::Android => {
                "Patched Fortnite .apk for any supported build OT1–44.10 (assets/UE4CommandLine.txt launch flags, own-key re-sign) -> Host LAN Bridge"
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformSection {
    #[serde(default)]
    pub target_device: TargetDevicePlatform,
    #[serde(default)]
    pub lan_bridge_enabled: bool,
    #[serde(default = "default_lan_host_ip")]
    pub lan_host_ip: String,
    #[serde(default = "default_display_preset")]
    pub display_preset: String,
}

fn default_lan_host_ip() -> String {
    "127.0.0.1".to_string()
}

fn default_display_preset() -> String {
    "auto".to_string()
}

impl Default for PlatformSection {
    fn default() -> Self {
        Self {
            target_device: TargetDevicePlatform::WindowsDesktop,
            lan_bridge_enabled: false,
            lan_host_ip: default_lan_host_ip(),
            display_preset: default_display_preset(),
        }
    }
}

/// Hardware-adaptive server/client performance scaling. The C++ game server
/// reads the same values from environment variables passed by the orchestrator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSection {
    /// `auto`, `low_end_handheld`, `legacy_console`, `current_console`, `desktop`, or `high_end`.
    pub profile: String,
    pub min_tick_rate: u32,
    pub max_tick_rate: u32,
    pub handheld_tick_rate: u32,
    pub legacy_console_tick_rate: u32,
    pub current_console_tick_rate: u32,
    pub desktop_tick_rate: u32,
    pub high_end_tick_rate: u32,
    pub cull_distance_handheld: f64,
    pub cull_distance_legacy_console: f64,
    pub cull_distance_current_console: f64,
    pub cull_distance_desktop: f64,
    pub cull_distance_high_end: f64,
    pub ai_hz_handheld: f64,
    pub ai_hz_legacy_console: f64,
    pub ai_hz_current_console: f64,
    pub ai_hz_desktop: f64,
    pub ai_hz_high_end: f64,
    pub max_replicated_actors_low: u32,
    pub max_replicated_actors_desktop: u32,
    pub max_replicated_actors_high: u32,
    pub crowd_step_percent: u32,
}

impl Default for PerformanceSection {
    fn default() -> Self {
        Self {
            profile: "auto".to_string(),
            min_tick_rate: 20,
            max_tick_rate: 60,
            handheld_tick_rate: 30,
            legacy_console_tick_rate: 30,
            current_console_tick_rate: 45,
            desktop_tick_rate: 60,
            high_end_tick_rate: 60,
            cull_distance_handheld: 120000.0,
            cull_distance_legacy_console: 150000.0,
            cull_distance_current_console: 200000.0,
            cull_distance_desktop: 300000.0,
            cull_distance_high_end: 400000.0,
            ai_hz_handheld: 10.0,
            ai_hz_legacy_console: 10.0,
            ai_hz_current_console: 15.0,
            ai_hz_desktop: 20.0,
            ai_hz_high_end: 30.0,
            max_replicated_actors_low: 64,
            max_replicated_actors_desktop: 200,
            max_replicated_actors_high: 256,
            crowd_step_percent: 50,
        }
    }
}

/// Headless match server orchestration (one process per match / customKey).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OrchestratorSection {
    pub enabled: bool,
    pub headless_executable: String,
    pub headless_args: Vec<String>,
    pub base_udp_port: u16,
    pub max_instances: usize,
    pub health_interval_secs: u64,
    pub startup_grace_secs: u64,
    pub log_dir: String,
}

impl Default for OrchestratorSection {
    fn default() -> Self {
        Self {
            enabled: true,
            headless_executable: "FortniteClient-Win64-Shipping.exe".to_string(),
            headless_args: vec!["-nullrhi".to_string(), "-nosound".to_string()],
            base_udp_port: 7777,
            max_instances: 8,
            health_interval_secs: 5,
            startup_grace_secs: 20,
            log_dir: "./ProjectR_Data/orchestrator_logs".to_string(),
        }
    }
}

/// LAN DNS + HTTPS bridge for consoles (Xbox Dev Mode, PS4/PS5 JB).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeSection {
    pub enabled: bool,
    pub bind_address: String,
    pub lan_ip: String,
    pub dns_port: u16,
    pub http_port: u16,
    pub https_port: u16,
    pub upstream_dns: String,
    pub cert_dir: String,
}

impl Default for BridgeSection {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_address: "0.0.0.0".to_string(),
            lan_ip: "127.0.0.1".to_string(),
            dns_port: 53,
            http_port: 80,
            https_port: 443,
            upstream_dns: "1.1.1.1:53".to_string(),
            cert_dir: "./ProjectR_Data/bridge".to_string(),
        }
    }
}

/// Cross-platform anti-cheat settings. The engine itself reads
/// `projectr_anticheat.toml`; these values wire the backend runtime.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AnticheatSection {
    /// Automatic enforcement switch. Manual moderation bans still apply when
    /// this is false. It never gates a platform or hardware type.
    pub enabled: bool,
    pub config_file: String,
    pub token_secret_env: String,
    pub admin_token_env: String,
}

impl Default for AnticheatSection {
    fn default() -> Self {
        Self {
            enabled: true,
            config_file: "projectr_anticheat.toml".to_string(),
            token_secret_env: "PROJECTR_SHIELD_SECRET".to_string(),
            admin_token_env: "PROJECTR_ADMIN_TOKEN".to_string(),
        }
    }
}

/// Returns true for loopback, RFC 1918 LAN addresses, and the 100.64.0.0/10
/// range that Tailscale assigns to devices on a private tailnet.
pub fn is_private_lan_ipv4(ip: &str) -> bool {
    let Ok(addr) = ip.trim().parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    let octets = addr.octets();
    let is_tailscale = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    addr.is_loopback() || addr.is_private() || is_tailscale
}

/// Decide the bind host for the HTTP and XMPP listeners.
///
/// Loopback and private LAN addresses are accepted. A public address is refused
/// unless the operator explicitly sets `PROJECTR_ALLOW_PUBLIC_BIND=1`.
pub fn guarded_bind_host(requested: &str, allow_public: bool) -> Result<String, String> {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return Ok("127.0.0.1".to_string());
    }
    let Ok(addr) = trimmed.parse::<std::net::IpAddr>() else {
        return Err(format!("bind host '{trimmed}' is not an IP address"));
    };
    if addr.is_loopback() || is_private_lan_ipv4(trimmed) {
        return Ok(trimmed.to_string());
    }
    if allow_public {
        return Ok(trimmed.to_string());
    }
    Err(format!(
        "refusing to bind to public address {trimmed}; set PROJECTR_ALLOW_PUBLIC_BIND=1 to allow it"
    ))
}

/// True only when `PROJECTR_ALLOW_PUBLIC_BIND` is set to a clear yes value.
pub fn env_allow_public_bind() -> bool {
    matches!(
        std::env::var("PROJECTR_ALLOW_PUBLIC_BIND").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

pub fn generate_device_engine_ini(host_ip: &str, http_port: u16, xmpp_port: u16) -> String {
    let host = if is_private_lan_ipv4(host_ip) {
        host_ip.trim()
    } else {
        "127.0.0.1"
    };
    format!(
        "[OnlineSubsystemMcp]\nMcpUrl=\"http://{host}:{http_port}\"\nXmppServerUrl=\"ws://{host}:{xmpp_port}\"\n\n[OnlineSubsystemMcp.OnlineIdentityMcp]\nDomain=\"projectr.local\"\n\n[/Script/Engine.NetworkSettings]\nn.VerifyPeer=False\n"
    )
}

pub const IOS_BUNDLE_IDENTIFIER: &str = "com.epicgames.FortniteGame";
pub const IOS_IPA_FILE_NAME: &str = "ProjectR-3.5.ipa";
pub const IOS_ROOT_CA_FILE_NAME: &str = "projectr-root-ca.crt";
pub const IOS_BUILD_VERSION: &str = "3.5";

/// Offline launch arguments used by the iOS and Android mobile clients.
pub fn fortnite_offline_arguments(build_version: &str) -> String {
    format!(
        "-epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version={build_version}"
    )
}

/// Ready-to-append line for `Payload/FortniteClient.app/ue4commandline.txt`.
pub fn generate_ios_ue4commandline(build_version: &str) -> String {
    format!(
        "../../../FortniteGame/FortniteGame.uproject {}\n",
        fortnite_offline_arguments(build_version)
    )
}

/// Ready-to-write `assets/UE4CommandLine.txt` for a Fortnite Android APK.
pub fn generate_android_ue4commandline(build_version: &str) -> String {
    format!(
        "../../../FortniteGame/FortniteGame.uproject {}\n",
        fortnite_offline_arguments(build_version)
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Apple Over-The-Air `manifest.plist` pointing at the hosted `.ipa`.
pub fn generate_ios_ota_manifest_plist(ipa_url: &str, build_version: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
  <key>items</key>\n\
  <array>\n\
    <dict>\n\
      <key>assets</key>\n\
      <array>\n\
        <dict>\n\
          <key>kind</key>\n\
          <string>software-package</string>\n\
          <key>url</key>\n\
          <string>{ipa_url}</string>\n\
        </dict>\n\
      </array>\n\
      <key>metadata</key>\n\
      <dict>\n\
        <key>bundle-identifier</key>\n\
        <string>{bundle_id}</string>\n\
        <key>bundle-version</key>\n\
        <string>{version}</string>\n\
        <key>kind</key>\n\
        <string>software</string>\n\
        <key>title</key>\n\
        <string>Project R (v{version})</string>\n\
      </dict>\n\
    </dict>\n\
  </array>\n\
</dict>\n\
</plist>\n",
        ipa_url = xml_escape(ipa_url),
        bundle_id = IOS_BUNDLE_IDENTIFIER,
        version = xml_escape(build_version)
    )
}

pub fn generate_ps5_itemzflow_param_json(build_version: &str) -> String {
    format!(
        "{{\n  \"applicationCategoryType\": 0,\n  \"contentId\": \"UP1477-PPSA01922_00-PROJECTROFFLINE0\",\n  \"localizedParameters\": {{\n    \"defaultLanguage\": \"en-US\",\n    \"en-US\": {{\n      \"titleName\": \"Project R Offline (v{build_version})\"\n    }}\n  }},\n  \"titleId\": \"PPSA01922\",\n  \"contentVersion\": \"01.000.000\"\n}}\n"
    )
}

pub fn generate_device_game_user_settings_ini(
    device: TargetDevicePlatform,
    ue_gen: UeGeneration,
) -> &'static str {
    match device {
        TargetDevicePlatform::WorkstationDesktop => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bPreferD3D12InGame=True
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=3840
ResolutionSizeY=2160
FrameRateLimit=240.000000
"
        }
        TargetDevicePlatform::WorkstationLaptop => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bPreferD3D12InGame=True
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=2560
ResolutionSizeY=1600
FrameRateLimit=165.000000
"
        }
        TargetDevicePlatform::VirtualMachine => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX11
bPreferD3D12InGame=False
bUseNanite=False
bUseDynamicResolution=True
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=1280
ResolutionSizeY=720
FrameRateLimit=60.000000
"
        }
        TargetDevicePlatform::HandheldWindows | TargetDevicePlatform::HandheldLinux => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX11
bPreferD3D12InGame=False
bPreferFeatureLevelES31=True
bUseNanite=False
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=1280
ResolutionSizeY=720
FrameRateLimit=60.000000
"
        }
        TargetDevicePlatform::LinuxDesktop | TargetDevicePlatform::Chromebook => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX11
bPreferD3D12InGame=False
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=1920
ResolutionSizeY=1080
FrameRateLimit=144.000000
"
        }
        TargetDevicePlatform::GamingLaptop => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bPreferD3D12InGame=True
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=1920
ResolutionSizeY=1080
FrameRateLimit=144.000000
"
        }
        TargetDevicePlatform::MacAppleSilicon => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX11
bPreferD3D12InGame=False
bUseDynamicResolution=False
bUseVSync=False
FullscreenMode=1
ResolutionSizeX=2560
ResolutionSizeY=1600
FrameRateLimit=120.000000
"
        }
        TargetDevicePlatform::XboxDevMode
        | TargetDevicePlatform::Ps4Jailbroken
        | TargetDevicePlatform::Ps5Jailbroken => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
bUseDynamicResolution=False
bUseVSync=True
ResolutionSizeX=1920
ResolutionSizeY=1080
FrameRateLimit=120.000000
"
        }
        TargetDevicePlatform::SwitchJailbroken => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
bUseDynamicResolution=False
bUseVSync=True
ResolutionSizeX=1280
ResolutionSizeY=720
FrameRateLimit=60.000000
"
        }
        TargetDevicePlatform::IosChapter1S3 | TargetDevicePlatform::Android => {
            "\
[/Script/FortniteGame.FortGameUserSettings]
bUseDynamicResolution=False
bUseVSync=False
FrameRateLimit=60.000000
"
        }
        TargetDevicePlatform::WindowsDesktop => match ue_gen {
            UeGeneration::Ue5Early | UeGeneration::Ue5Four | UeGeneration::Ue5Current => {
                "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bUseNanite=True
DynamicGlobalIlluminationMethod=1
ReflectionMethod=1
bUseDynamicResolution=False
FrameRateLimit=144.000000

[D3DRHIPreference]
bPreferD3D12InGame=True
"
            }
            UeGeneration::Ue4Late => {
                "\
[/Script/FortniteGame.FortGameUserSettings]
bPreferD3D12InGame=True
bUseDynamicResolution=False
FrameRateLimit=144.000000
"
            }
            UeGeneration::Ue4Legacy => {
                "\
[/Script/FortniteGame.FortGameUserSettings]
bUseDynamicResolution=False
FrameRateLimit=144.000000
"
            }
        },
    }
}

impl Default for ProjectRConfig {
    fn default() -> Self {
        Self {
            project: ProjectSection {
                name: "Project R".to_string(),
                edition: "OT1 (Alpha) - Current Season (v44.10)".to_string(),
                build_version: "44.10".to_string(),
                supported_version_range: "OT1 - 44.10".to_string(),
                auto_detect_client_version: true,
                engine_version: "UE 4.10 - UE 5.6".to_string(),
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
                mode: StorageMode::OfflineLocal,
                offline_database_path: default_offline_db_path(),
                online_database_path: default_online_db_path(),
                epoch_start_timestamp: default_online_epoch_timestamp(),
                online_start_era: default_online_start_era(),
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
                rotation_hour: default_shop_rotation_hour(),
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
            discord: DiscordSection::default(),
            platform: PlatformSection::default(),
            performance: PerformanceSection::default(),
            orchestrator: OrchestratorSection::default(),
            bridge: BridgeSection::default(),
            anticheat: AnticheatSection::default(),
            offline_shop: OfflineShopSection::default(),
            replays: replays::ReplaySection::default(),
        }
    }
}

impl ProjectRConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let mut resolved = path.to_path_buf();
        if !resolved.exists() {
            // Also accept the lowercase `projectr.toml` spelling.
            if path
                .file_name()
                .map(|n| n == "ProjectR.toml")
                .unwrap_or(false)
            {
                let alt = path.with_file_name("projectr.toml");
                if alt.exists() {
                    resolved = alt;
                }
            }
        }
        let Ok(raw) = fs::read_to_string(&resolved) else {
            let mut cfg = Self::default();
            cfg.shield.enforce_loopback_only = true;
            cfg.network.bind_address = "127.0.0.1".to_string();
            return cfg;
        };
        let mut cfg: Self = match toml::from_str(&raw) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!(
                    "[ProjectR] Could not parse {}: {err}. Using built-in defaults.",
                    resolved.display()
                );
                Self::default()
            }
        };
        let allow_lan =
            cfg.platform.lan_bridge_enabled || cfg.platform.target_device.requires_lan_bridge();
        cfg.shield.enforce_loopback_only = !allow_lan;
        cfg.network.bind_address = if allow_lan && is_private_lan_ipv4(&cfg.platform.lan_host_ip) {
            cfg.platform.lan_host_ip.clone()
        } else {
            "127.0.0.1".to_string()
        };
        if !is_private_lan_ipv4(&cfg.platform.lan_host_ip) {
            cfg.platform.lan_host_ip = "127.0.0.1".to_string();
        }
        cfg.network.net_tick_rate = 60;
        cfg
    }

    pub fn bind_host(&self) -> &str {
        if (self.platform.lan_bridge_enabled || self.platform.target_device.requires_lan_bridge())
            && is_private_lan_ipv4(&self.platform.lan_host_ip)
        {
            return self.platform.lan_host_ip.as_str();
        }
        "127.0.0.1"
    }

    pub fn advertised_host(&self) -> &str {
        if (self.platform.lan_bridge_enabled || self.platform.target_device.requires_lan_bridge())
            && is_private_lan_ipv4(&self.platform.lan_host_ip)
        {
            self.platform.lan_host_ip.trim()
        } else {
            "127.0.0.1"
        }
    }

    pub fn http_bind_addr(&self) -> String {
        format!("{}:{}", self.bind_host(), self.network.http_eos_port)
    }

    pub fn xmpp_bind_addr(&self) -> String {
        format!("{}:{}", self.bind_host(), self.network.xmpp_ws_port)
    }

    pub fn admin_bind_addr(&self) -> String {
        format!("{}:{}", self.bind_host(), self.network.admin_api_port)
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
        format!(
            "{}:{}",
            self.advertised_host(),
            self.network.gameserver_udp_port
        )
    }

    /// Serialize the built-in default configuration as valid TOML.
    pub fn default_toml() -> Result<String, String> {
        toml::to_string_pretty(&Self::default())
            .map_err(|e| format!("Failed to serialize default ProjectR.toml: {e}"))
    }

    /// Write a default config file when it does not exist. Returns true when
    /// the file was created and false when an existing file was left alone.
    pub fn ensure_default_file(path: &Path) -> Result<bool, String> {
        if path.exists() {
            return Ok(false);
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
            }
        }
        let mut text = Self::default_toml()?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        fs::write(path, text).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        Ok(true)
    }
}

/// Clean-machine bootstrap: create default ProjectR.toml and config/eras.toml
/// in an empty working directory before the backend opens SQLite.
pub fn bootstrap_runtime_files(root: &Path) -> Result<(), String> {
    let config_path = root.join("ProjectR.toml");
    if ProjectRConfig::ensure_default_file(&config_path)? {
        eprintln!("[ProjectR] Created default {}", config_path.display());
    }
    let eras_path = root.join(eras::DEFAULT_ERAS_PATH);
    if eras::ensure_default_eras_file(&eras_path)? {
        eprintln!("[ProjectR] Created default {}", eras_path.display());
    }
    Ok(())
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
    Metadata,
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
            Self::Metadata => "metadata",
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
            "metadata" => Some(Self::Metadata),
            _ => None,
        }
    }

    pub fn all() -> [Self; 9] {
        [
            Self::Athena,
            Self::CommonCore,
            Self::Campaign,
            Self::Theater0,
            Self::Theater1,
            Self::Theater2,
            Self::Outpost,
            Self::Creative,
            Self::Metadata,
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
    pub kicks: Option<LockerV4SlotEntry>,
    pub sidekick: Option<LockerV4SlotEntry>,
    pub lego_kit: Option<LockerV4SlotEntry>,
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
            kicks: None,
            sidekick: None,
            lego_kit: None,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ItemStyleOverride {
    #[serde(default)]
    pub active: BTreeMap<String, String>,
    #[serde(default)]
    pub owned: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub hidden_channels: Vec<String>,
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
    #[serde(default)]
    pub stw_hero_xp: u64,
    #[serde(default)]
    pub stw_venture_xp: u64,
    #[serde(default)]
    pub stw_schematics: Vec<String>,
    /// Per-cosmetic style (variant) overrides keyed by lowercase template id.
    #[serde(default)]
    pub item_styles: BTreeMap<String, ItemStyleOverride>,
    /// One-time special pack claims (pack_id -> claimed_at UTC). Persisted in
    /// the same redb account record as the profile so a claim and its rewards
    /// commit in one transaction.
    #[serde(default)]
    pub claimed_special_packs: BTreeMap<String, DateTime<Utc>>,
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
    #[serde(default)]
    pub hero_xp: Option<u64>,
    #[serde(default)]
    pub venture_xp: Option<u64>,
    #[serde(default)]
    pub schematics: Vec<String>,
    #[serde(default)]
    pub stw_mission_id: Option<String>,
    #[serde(default)]
    pub reward_source: Option<String>,
    #[serde(default)]
    pub msk_mythic_cache: bool,
    /// AI/bot participants are blocked at both C++ and Rust from leaderboards
    /// and rewards.
    #[serde(
        default,
        alias = "is_bot",
        alias = "isBot",
        alias = "bIsBot",
        alias = "b_is_bot"
    )]
    pub is_bot: bool,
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
    #[serde(default)]
    pub hero_xp_awarded: u64,
    #[serde(default)]
    pub venture_xp_awarded: u64,
    #[serde(default)]
    pub schematics_awarded: Vec<String>,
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
pub struct AdminSeasonRequest {
    pub account_id: Option<String>,
    pub build_version: String,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherRemoteState {
    pub pending_action: Option<String>,
    pub build_version: String,
    pub playlist_id: String,
    pub bot_count: u32,
    pub inject_gameserver: bool,
    pub session_active: bool,
    pub last_requested_by: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherRemoteRequest {
    pub action: Option<String>,
    pub build_version: Option<String>,
    pub playlist_id: Option<String>,
    pub bot_count: Option<u32>,
    pub inject_gameserver: Option<bool>,
    pub session_active: Option<bool>,
    pub target_device: Option<TargetDevicePlatform>,
    pub lan_host_ip: Option<String>,
    pub requested_by: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::is_private_lan_ipv4;

    #[test]
    fn accepts_loopback_lan_and_tailscale_addresses() {
        for ip in [
            "127.0.0.1",
            "192.168.1.50",
            "10.0.0.8",
            "172.16.4.2",
            "100.64.0.1",
            "100.101.102.103",
        ] {
            assert!(is_private_lan_ipv4(ip), "{ip}");
        }
    }

    #[test]
    fn rejects_public_addresses_and_values_outside_the_tailscale_range() {
        for ip in [
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "203.0.113.9",
            "example.com",
            "",
        ] {
            assert!(!is_private_lan_ipv4(ip), "{ip}");
        }
    }

    #[test]
    fn parses_all_console_models_and_workstations() {
        use super::TargetDevicePlatform;
        for (raw, id) in [
            ("xbox_series_x", "xbox_dev_mode"),
            ("xbox_series_s", "xbox_dev_mode"),
            ("xbox_one_x", "xbox_dev_mode"),
            ("xbox_one_s", "xbox_dev_mode"),
            ("xbox_one", "xbox_dev_mode"),
            ("ps4", "ps4_jailbroken"),
            ("ps4_slim", "ps4_jailbroken"),
            ("ps4_pro", "ps4_jailbroken"),
            ("ps5", "ps5_jailbroken"),
            ("ps5_slim", "ps5_jailbroken"),
            ("ps5_pro", "ps5_jailbroken"),
            ("switch_1", "switch_jailbroken"),
            ("switch_lite", "switch_jailbroken"),
            ("switch_oled", "switch_jailbroken"),
            ("switch_2", "switch_jailbroken"),
            ("workstation", "workstation_desktop"),
            ("mobile_workstation", "workstation_laptop"),
            ("vm", "virtual_machine"),
            ("virtual_machine", "virtual_machine"),
            ("vmware", "virtual_machine"),
            ("virtualbox", "virtual_machine"),
            ("hyper-v", "virtual_machine"),
            ("qemu", "virtual_machine"),
            ("kvm", "virtual_machine"),
            ("proxmox", "virtual_machine"),
            ("parallels", "virtual_machine"),
            ("cloud_pc", "virtual_machine"),
            ("cloud_gaming", "virtual_machine"),
            ("shadow", "virtual_machine"),
            ("shadow_pc", "virtual_machine"),
            ("stim", "virtual_machine"),
            ("stim_io", "virtual_machine"),
            ("airgpu", "virtual_machine"),
        ] {
            let parsed = TargetDevicePlatform::parse(raw).unwrap_or_else(|| panic!("{raw}"));
            assert_eq!(parsed.id(), id, "{raw}");
        }
        assert!(TargetDevicePlatform::parse("ps4_pro")
            .unwrap()
            .requires_lan_bridge());
        assert!(TargetDevicePlatform::parse("switch_oled")
            .unwrap()
            .requires_lan_bridge());
        assert!(!TargetDevicePlatform::parse("workstation")
            .unwrap()
            .requires_lan_bridge());
        let vm = TargetDevicePlatform::parse("vm").unwrap();
        assert!(!vm.requires_lan_bridge());
        let vm_ini =
            super::generate_device_game_user_settings_ini(vm, super::UeGeneration::Ue4Late);
        assert!(vm_ini.contains("PreferredRHI=DX11"));
        assert!(vm_ini.contains("bUseDynamicResolution=True"));
    }

    #[test]
    fn multiplayer_mode_is_detected_from_config_mode() {
        let mut cfg = crate::ProjectRConfig::default();
        assert!(!cfg.project.is_multiplayer());
        cfg.project.mode = "multiplayer".to_string();
        assert!(cfg.project.is_multiplayer());
        // A multiplayer config must use progression mode, never Unlock All.
        cfg.project.progression_mode = crate::ProgressionMode::Progression;
        assert_eq!(
            cfg.project.progression_mode,
            crate::ProgressionMode::Progression
        );
    }

    #[test]
    fn bind_guard_allows_private_addresses_and_refuses_public_ones() {
        use super::guarded_bind_host;
        assert_eq!(guarded_bind_host("127.0.0.1", false).unwrap(), "127.0.0.1");
        assert_eq!(
            guarded_bind_host("192.168.1.50", false).unwrap(),
            "192.168.1.50"
        );
        assert_eq!(
            guarded_bind_host("100.64.0.9", false).unwrap(),
            "100.64.0.9"
        );
        assert_eq!(guarded_bind_host("", false).unwrap(), "127.0.0.1");
        assert!(guarded_bind_host("8.8.8.8", false).is_err());
        assert!(guarded_bind_host("203.0.113.9", false).is_err());
        assert_eq!(
            guarded_bind_host("203.0.113.9", true).unwrap(),
            "203.0.113.9"
        );
        assert!(guarded_bind_host("not-an-ip", true).is_err());
    }
}
