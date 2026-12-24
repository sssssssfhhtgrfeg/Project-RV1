//! Cross-platform server-authoritative anti-cheat engine.
//!
//! The engine never blocks a platform, OS, hardware type, virtual machine or
//! translation layer. It only flags actual cheat signals: loaded/injected cheat
//! modules from `blocked_names`, impossible gameplay values, and forged or
//! invalid session tokens. Unknown platform, handheld, hypervisor and
//! translation-layer modules are ignored or exempted, never scored.

use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

type HmacSha256 = Hmac<Sha256>;

/// Embedded default configuration; the live file is `projectr_anticheat.toml`.
pub const DEFAULT_ANTICHEAT_TOML: &str = include_str!("../../projectr_anticheat.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    WindowsPc,
    WindowsHandheld,
    Linux,
    MacAppleSilicon,
    VirtualMachine,
    XboxOne,
    XboxSeries,
    Ps4,
    Ps5,
    Ios,
    Android,
    Other,
}

impl Platform {
    pub fn id(self) -> &'static str {
        match self {
            Self::WindowsPc => "windows_pc",
            Self::WindowsHandheld => "windows_handheld",
            Self::Linux => "linux_steam_deck",
            Self::MacAppleSilicon => "mac_apple_silicon",
            Self::VirtualMachine => "virtual_machine",
            Self::XboxOne => "xbox_one",
            Self::XboxSeries => "xbox_series",
            Self::Ps4 => "ps4",
            Self::Ps5 => "ps5",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Other => "other",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::WindowsPc => "Windows PC",
            Self::WindowsHandheld => "Windows Handheld",
            Self::Linux => "Linux / Steam Deck",
            Self::MacAppleSilicon => "Mac (Apple Silicon / Intel)",
            Self::VirtualMachine => "Virtual Machine",
            Self::XboxOne => "Xbox One",
            Self::XboxSeries => "Xbox Series X|S",
            Self::Ps4 => "PlayStation 4",
            Self::Ps5 => "PlayStation 5",
            Self::Ios => "iOS (iPhone / iPad)",
            Self::Android => "Android",
            Self::Other => "Unknown",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::WindowsPc => "windows",
            Self::WindowsHandheld => "handheld",
            Self::Linux => "linux",
            Self::MacAppleSilicon => "apple",
            Self::VirtualMachine => "vm",
            Self::XboxOne | Self::XboxSeries => "xbox",
            Self::Ps4 | Self::Ps5 => "playstation",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Other => "unknown",
        }
    }

    pub fn is_console(self) -> bool {
        matches!(
            self,
            Self::XboxOne | Self::XboxSeries | Self::Ps4 | Self::Ps5
        )
    }

    /// iOS and Android clients connect over the private LAN bridge. They never
    /// report a Windows PE module list.
    pub fn is_mobile(self) -> bool {
        matches!(self, Self::Ios | Self::Android)
    }

    /// Consoles and mobile clients use heartbeat mode: no module list is
    /// expected, but signed tokens and server-side checks still apply.
    pub fn is_heartbeat_only(self) -> bool {
        self.is_console() || self.is_mobile()
    }

    /// Linux/Wine/Proton, macOS/CrossOver/GPTK/Rosetta and virtual machines
    /// can have frame-time spikes. They use spike normalization instead of
    /// strict raw delta-time checks. This is an allowance, never a restriction.
    pub fn is_translation_layer(self) -> bool {
        matches!(
            self,
            Self::Linux | Self::MacAppleSilicon | Self::VirtualMachine
        )
    }

    /// `pc` uses module inspection; `console` (consoles and mobile) uses
    /// server-side heartbeat checks without a module list.
    pub fn trust_mode(self) -> &'static str {
        if self.is_heartbeat_only() {
            "console"
        } else {
            "pc"
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        if let Some(id) = s.strip_prefix("platform:") {
            return Self::from_id(id);
        }
        match s.as_str() {
            "windows"
            | "windows_pc"
            | "win64"
            | "pc"
            | "windows_desktop"
            | "gaming_laptop"
            | "workstation_desktop"
            | "workstation_laptop" => Some(Self::WindowsPc),
            "windows_handheld" | "handheld_windows" | "handheld" | "rog_ally" | "legion_go"
            | "msi_claw" => Some(Self::WindowsHandheld),
            "linux" | "linux_steam_deck" | "steam_deck" | "steamdeck" | "handheld_linux"
            | "linux_desktop" | "proton" | "wine" => Some(Self::Linux),
            "mac_apple_silicon" | "macos" | "mac" | "apple_silicon" | "m1" | "m2" | "m3" | "m4"
            | "m5" | "m6" | "mac_intel" | "apple_intel" | "x86_64_mac" | "crossover" | "gptk" => {
                Some(Self::MacAppleSilicon)
            }
            "virtual_machine" | "vm" | "vmware" | "virtualbox" | "vbox" | "hyper-v" | "hyperv"
            | "qemu" | "kvm" | "proxmox" | "parallels" | "cloud_vm" => Some(Self::VirtualMachine),
            "xbox_one" | "xboxone" | "xbox" | "durango" => Some(Self::XboxOne),
            "xbox_series" | "xbox_series_x" | "xbox_series_s" | "xboxseries" | "scarlett"
            | "xbox_dev_mode" => Some(Self::XboxSeries),
            "ps4" | "ps4_jailbroken" | "orbis" | "playstation4" => Some(Self::Ps4),
            "ps5" | "ps5_jailbroken" | "prospero" | "playstation5" => Some(Self::Ps5),
            "ios" | "ios_ipa" | "ios_s3" | "ios_ch1_s3" | "ios_chapter1_s3" | "iphone" | "ipad" => {
                Some(Self::Ios)
            }
            "android" | "android_apk" | "apk" => Some(Self::Android),
            "other" | "" => None,
            _ => None,
        }
    }

    /// Detect the platform from an explicit header hint first, then User-Agent.
    /// Xbox is checked before PlayStation and generic "Xbox"; PlayStation before
    /// "Linux" so `libhttp`/`Orbis` proxies are not mistaken for desktop Linux.
    pub fn detect(user_agent: &str, hint: Option<&str>) -> Self {
        if let Some(h) = hint {
            if let Some(p) = Self::from_id(h) {
                return p;
            }
        }
        let ua = user_agent.to_ascii_lowercase();
        if ua.is_empty() {
            return Self::Other;
        }
        let has = |needle: &str| ua.contains(needle);
        if has("prospero") || has("playstation 5") || has("playstation5") || has("ps5") {
            return Self::Ps5;
        }
        if has("orbis") || has("playstation 4") || has("playstation4") || has("ps4") {
            return Self::Ps4;
        }
        if has("xbox series") || has("xboxseries") || has("scarlett") || has("xbox_dev_mode") {
            return Self::XboxSeries;
        }
        if has("xbox one")
            || has("xboxone")
            || has("durango")
            || has("xbox")
            || has("uwp")
            || has("gdk")
        {
            return Self::XboxOne;
        }
        if has("playstation") || has("libhttp") {
            return Self::Ps4;
        }
        if has("iphone") || has("ipad") || has("ipod") || has("ios/") || has("cpu os") {
            return Self::Ios;
        }
        if has("android") {
            return Self::Android;
        }
        // Do not match a bare "apple": Chrome/Edge/Electron/WebView2 UAs on
        // Windows and Linux contain "AppleWebKit".
        if has("crossover")
            || has("cxoffice")
            || has("gptk")
            || has("rosetta")
            || has("macintosh")
            || has("mac os")
            || has("macos")
            || has("apple silicon")
        {
            return Self::MacAppleSilicon;
        }
        if has("steam deck")
            || has("steamdeck")
            || has("steamos")
            || has("linux")
            || has("x11")
            || has("wine")
            || has("proton")
        {
            return Self::Linux;
        }
        if has("rog ally") || has("legion go") || has("msi claw") || has("handheld") {
            return Self::WindowsHandheld;
        }
        if has("windows") || has("win64") || has("win32") {
            return Self::WindowsPc;
        }
        Self::Other
    }
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnticheatConfig {
    /// Automatic anti-cheat enforcement switch. Manual moderation bans are
    /// separate and still apply. `PROJECTR_ANTICHEAT_ENABLED=0` overrides this.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub token_ttl_secs: u64,
    pub scoring: ScoringConfig,
    pub exemptions: ExemptionConfig,
    pub movement: MovementConfig,
    pub combat: CombatConfig,
    pub network: NetworkConfig,
    pub build_rules: BuildRulesConfig,
    pub console: ConsoleConfig,
}

impl Default for AnticheatConfig {
    fn default() -> Self {
        toml::from_str(DEFAULT_ANTICHEAT_TOML).expect("embedded projectr_anticheat.toml is valid")
    }
}

impl AnticheatConfig {
    pub fn load_or_default(path: &std::path::Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => match toml::from_str::<AnticheatConfig>(&raw) {
                Ok(mut cfg) => {
                    // Older config files have no vm_libs list. Fill it from the
                    // embedded defaults so VM/hypervisor layers stay recognized.
                    if cfg.exemptions.vm_libs.is_empty() {
                        cfg.exemptions.vm_libs = Self::default().exemptions.vm_libs;
                    }
                    cfg
                }
                Err(err) => {
                    tracing::warn!(
                        "[ProjectR-Shield] Invalid {}: {err}. Using embedded defaults.",
                        path.display()
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// True when automatic anti-cheat checks are enabled in config and not
    /// disabled by `PROJECTR_ANTICHEAT_ENABLED=0/false/off/no`.
    pub fn effective_enabled(&self) -> bool {
        match std::env::var("PROJECTR_ANTICHEAT_ENABLED") {
            Ok(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "" => self.enabled,
                "0" | "false" | "off" | "no" => false,
                _ => true,
            },
            Err(_) => self.enabled,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoringConfig {
    pub kick_threshold: i32,
    pub ban_threshold: i32,
    pub decay_per_minute: i32,
    pub max_score: i32,
}

impl Default for ScoringConfig {
    fn default() -> Self {
        Self {
            kick_threshold: 100,
            ban_threshold: 170,
            decay_per_minute: 6,
            max_score: 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ExemptionConfig {
    pub linux_libs: Vec<String>,
    pub macos_libs: Vec<String>,
    pub vm_libs: Vec<String>,
    pub windows_overlays: Vec<String>,
    pub windows_trusted: Vec<String>,
    pub blocked_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MovementConfig {
    pub max_horizontal_speed: f64,
    pub max_vertical_speed: f64,
    pub max_step_distance: f64,
    pub teleport_grace_ms: u64,
    pub vehicle_speed_multiplier: f64,
    pub skydive_speed_multiplier: f64,
    pub grapple_speed_multiplier: f64,
    pub rail_speed_multiplier: f64,
    pub slack_units: f64,
    pub translation_layer_speed_allowance: f64,
}

impl Default for MovementConfig {
    fn default() -> Self {
        Self {
            max_horizontal_speed: 2600.0,
            max_vertical_speed: 4200.0,
            max_step_distance: 12000.0,
            teleport_grace_ms: 2000,
            vehicle_speed_multiplier: 3.5,
            skydive_speed_multiplier: 3.0,
            grapple_speed_multiplier: 1.6,
            rail_speed_multiplier: 2.2,
            slack_units: 350.0,
            translation_layer_speed_allowance: 1.08,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CombatConfig {
    pub min_fire_interval_ms: f64,
    pub max_damage_per_hit: f64,
    pub max_eliminations_per_minute: u32,
    pub max_headshot_ratio: f64,
    pub min_shots_for_ratio: u32,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            min_fire_interval_ms: 33.0,
            max_damage_per_hit: 600.0,
            max_eliminations_per_minute: 30,
            max_headshot_ratio: 0.95,
            min_shots_for_ratio: 20,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub max_packets_per_second: u32,
    pub max_bytes_per_second: u64,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            max_packets_per_second: 260,
            max_bytes_per_second: 180_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildRulesConfig {
    pub max_builds_per_second: u32,
    pub max_edits_per_second: u32,
    pub max_inventory_mutations_per_minute: u32,
}

impl Default for BuildRulesConfig {
    fn default() -> Self {
        Self {
            max_builds_per_second: 14,
            max_edits_per_second: 12,
            max_inventory_mutations_per_minute: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConsoleConfig {
    pub xbox_user_agents: Vec<String>,
    pub playstation_user_agents: Vec<String>,
    pub require_signed_token: bool,
    pub allow_module_reports: bool,
    pub packet_rate_multiplier: f64,
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            xbox_user_agents: vec!["xbox".into(), "uwp".into(), "gdk".into()],
            playstation_user_agents: vec![
                "playstation".into(),
                "ps4".into(),
                "ps5".into(),
                "orbis".into(),
                "prospero".into(),
            ],
            require_signed_token: true,
            allow_module_reports: false,
            packet_rate_multiplier: 1.15,
        }
    }
}

impl ConsoleConfig {
    /// True when the User-Agent is a UWP/GDK console or Orbis/Prospero agent.
    pub fn matches_user_agent(&self, ua: &str) -> bool {
        let lower = ua.to_ascii_lowercase();
        self.xbox_user_agents
            .iter()
            .chain(self.playstation_user_agents.iter())
            .any(|needle| !needle.is_empty() && lower.contains(&needle.to_ascii_lowercase()))
    }
}

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModuleInfo {
    pub name: String,
    pub path: String,
    pub sha256: String,
    pub signed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MovementSample {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// `vehicle`, `skydiving`, `grappling`, `zipline`, `grindrail`, `launched`,
    /// `teleporting`, `rebooting`, `rift`, `spectating`, `respawn`, `frame_spike`.
    pub flags: Vec<String>,
    /// Client reported delta since previous sample, in milliseconds.
    pub dt_ms: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CombatSample {
    pub shots_fired: u32,
    pub min_shot_interval_ms: f64,
    pub max_damage_hit: f64,
    pub eliminations_last_minute: u32,
    pub headshots: u32,
    pub hits: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NetworkSample {
    pub packets_sent_per_second: u32,
    pub bytes_sent_per_second: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InventorySample {
    pub mutations_last_minute: u32,
    pub builds_last_second: u32,
    pub edits_last_second: u32,
    pub hash_mismatch: bool,
    pub desync_count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HeartbeatReport {
    /// Platform id or raw User-Agent. Explicit ids (`ps5`, `macos`, ...) win.
    pub platform: String,
    pub account_id: String,
    pub session_token: String,
    pub build_version: String,
    /// Playlist or game mode, used only for context in admin views.
    pub mode: String,
    /// Recent client frame deltas in milliseconds (oldest to newest).
    pub frame_samples_ms: Vec<f64>,
    pub movement: Option<MovementSample>,
    pub combat: Option<CombatSample>,
    pub network: Option<NetworkSample>,
    pub inventory: Option<InventorySample>,
    pub modules: Vec<ModuleInfo>,
    /// `client`, `console`, or `server`.
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Flag {
    pub code: String,
    pub weight: i32,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub allowed: bool,
    /// `allow`, `kick`, `ban`, or `reject` (bad/expired/replayed token).
    pub action: String,
    pub suspicion: i32,
    pub delta: i32,
    pub flags: Vec<Flag>,
    pub exemptions: Vec<String>,
    pub flagged_modules: Vec<String>,
    /// `pc` (module inspection + heartbeat) or `console` (server heartbeat only).
    pub mode: String,
    pub platform: String,
    pub platform_icon: String,
    pub normalized_dt_ms: f64,
    pub spike_count: u32,
    pub token_ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedToken {
    pub token: String,
    pub expires_at_unix: i64,
    pub platform: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenClaims {
    pub v: u8,
    pub a: String,
    pub p: String,
    pub i: i64,
    pub e: i64,
    pub n: String,
    pub m: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanEntry {
    pub account_id: String,
    pub reason: String,
    pub banned_at_unix: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuspicionView {
    pub account_id: String,
    pub platform: String,
    pub platform_icon: String,
    pub score: i32,
    pub action: String,
    pub last_flags: Vec<String>,
    pub updated_at_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DtAnalysis {
    pub median_ms: f64,
    pub raw_total_ms: f64,
    pub normalized_total_ms: f64,
    pub spike_count: u32,
    pub spike_ratio: f64,
    pub samples: u32,
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct LastMove {
    pos: [f64; 3],
    at_unix_ms: i64,
    grace_until_unix_ms: i64,
}

#[derive(Debug, Clone)]
struct PlayerState {
    score: i32,
    updated_at_ms: i64,
    platform: Platform,
    action: String,
    last_flags: Vec<String>,
    last_move: Option<LastMove>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            score: 0,
            updated_at_ms: 0,
            platform: Platform::Other,
            action: "allow".to_string(),
            last_flags: Vec::new(),
            last_move: None,
        }
    }
}

pub struct ShieldEngine {
    config: AnticheatConfig,
    token_secret: Vec<u8>,
    players: Mutex<HashMap<String, PlayerState>>,
    nonces: Mutex<HashMap<String, i64>>,
    bans: Mutex<HashMap<String, BanEntry>>,
}

impl ShieldEngine {
    pub fn new(config: AnticheatConfig, token_secret: impl AsRef<[u8]>) -> Self {
        Self {
            config,
            token_secret: token_secret.as_ref().to_vec(),
            players: Mutex::new(HashMap::new()),
            nonces: Mutex::new(HashMap::new()),
            bans: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> &AnticheatConfig {
        &self.config
    }

    // ----- Session tokens (HMAC-SHA256) -----

    pub fn issue_token(&self, account_id: &str, platform: Platform, now_unix: i64) -> IssuedToken {
        let exp = now_unix + self.config.token_ttl_secs as i64;
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = format!(
            "{:016x}",
            fnv1a64(format!("{account_id}:{now_unix}:{exp}:{seq}").as_bytes())
        );
        let claims = TokenClaims {
            v: 1,
            a: account_id.to_string(),
            p: platform.id().to_string(),
            i: now_unix,
            e: exp,
            n: nonce,
            m: platform.trust_mode().to_string(),
        };
        let payload_json = serde_json::to_vec(&claims).unwrap_or_default();
        let payload_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload_json);
        let sig = self.sign(payload_b64.as_bytes());
        IssuedToken {
            token: format!("{payload_b64}.{}", hex::encode(sig)),
            expires_at_unix: exp,
            platform: platform.id().to_string(),
            mode: platform.trust_mode().to_string(),
        }
    }

    fn sign(&self, data: &[u8]) -> Vec<u8> {
        let mut mac =
            HmacSha256::new_from_slice(&self.token_secret).expect("HMAC accepts any key size");
        mac.update(data);
        mac.finalize().into_bytes().to_vec()
    }

    pub fn verify_token(
        &self,
        token: &str,
        account_id: &str,
        platform: Platform,
        now_unix: i64,
        check_replay: bool,
    ) -> Result<TokenClaims, String> {
        let (payload_b64, sig_hex) = token
            .trim()
            .split_once('.')
            .ok_or_else(|| "Malformed session token.".to_string())?;
        let sig = hex::decode(sig_hex).map_err(|_| "Malformed token signature.".to_string())?;
        let expected = self.sign(payload_b64.as_bytes());
        if sig.len() != expected.len() || !constant_time_eq(&sig, &expected) {
            return Err("Session token signature mismatch.".to_string());
        }
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| "Malformed token payload.".to_string())?;
        let claims: TokenClaims =
            serde_json::from_slice(&payload).map_err(|_| "Malformed token claims.".to_string())?;
        if claims.v != 1 {
            return Err("Unsupported token version.".to_string());
        }
        if claims.e <= now_unix {
            return Err("Session token expired.".to_string());
        }
        if claims.i > now_unix + 60 {
            return Err("Session token issued in the future.".to_string());
        }
        if !claims.a.eq_ignore_ascii_case(account_id) {
            return Err("Session token belongs to another account.".to_string());
        }
        if claims.p != platform.id() {
            return Err(format!(
                "Session token platform {} does not match detected platform {}.",
                claims.p,
                platform.id()
            ));
        }
        if platform.is_heartbeat_only() && claims.m != "console" {
            return Err("Consoles and mobile clients need a heartbeat-mode token.".to_string());
        }
        if check_replay {
            let mut nonces = self.nonces.lock().unwrap();
            nonces.retain(|_, exp| *exp > now_unix);
            if nonces.contains_key(&claims.n) {
                return Err("Session token replayed.".to_string());
            }
            nonces.insert(claims.n.clone(), claims.e);
        }
        Ok(claims)
    }

    // ----- Bans -----

    pub fn ban(&self, account_id: &str, reason: &str) {
        self.bans.lock().unwrap().insert(
            account_id.to_ascii_lowercase(),
            BanEntry {
                account_id: account_id.to_string(),
                reason: reason.to_string(),
                banned_at_unix: chrono::Utc::now().timestamp(),
            },
        );
    }

    pub fn unban(&self, account_id: &str) {
        self.bans
            .lock()
            .unwrap()
            .remove(&account_id.to_ascii_lowercase());
    }

    pub fn is_banned(&self, account_id: &str) -> bool {
        self.bans
            .lock()
            .unwrap()
            .contains_key(&account_id.to_ascii_lowercase())
    }

    pub fn bans(&self) -> Vec<BanEntry> {
        self.bans.lock().unwrap().values().cloned().collect()
    }

    pub fn reset_suspicion(&self, account_id: &str) {
        self.players.lock().unwrap().remove(account_id);
    }

    pub fn suspicion_snapshot(&self) -> Vec<SuspicionView> {
        let players = self.players.lock().unwrap();
        let mut out: Vec<SuspicionView> = players
            .iter()
            .map(|(account, st)| SuspicionView {
                account_id: account.clone(),
                platform: st.platform.id().to_string(),
                platform_icon: st.platform.icon().to_string(),
                score: st.score,
                action: st.action.clone(),
                last_flags: st.last_flags.clone(),
                updated_at_unix_ms: st.updated_at_ms,
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.account_id.cmp(&b.account_id))
        });
        out
    }

    // ----- Heartbeat evaluation -----

    pub fn evaluate(&self, report: &HeartbeatReport, now_unix_ms: i64) -> Verdict {
        let platform = Platform::detect(
            &report.platform,
            Platform::from_id(&report.platform).map(|_| report.platform.as_str()),
        );
        let now_unix = now_unix_ms / 1000;
        let mut flags: Vec<Flag> = Vec::new();
        let mut exemptions: Vec<String> = Vec::new();
        let mut flagged_modules: Vec<String> = Vec::new();

        let dt = analyze_frame_times(&report.frame_samples_ms, platform.is_translation_layer());

        if let Some(ban) = self
            .bans
            .lock()
            .unwrap()
            .get(&report.account_id.to_ascii_lowercase())
            .cloned()
        {
            return Verdict {
                allowed: false,
                action: "ban".to_string(),
                suspicion: self.config.scoring.max_score,
                delta: 0,
                flags: vec![Flag {
                    code: "banned".to_string(),
                    weight: 0,
                    detail: format!("Account is banned: {}", ban.reason),
                }],
                exemptions,
                flagged_modules,
                mode: platform.trust_mode().to_string(),
                platform: platform.id().to_string(),
                platform_icon: platform.icon().to_string(),
                normalized_dt_ms: dt.normalized_total_ms,
                spike_count: dt.spike_count,
                token_ok: false,
                message: "Account is banned.".to_string(),
            };
        }

        // Automatic enforcement can be disabled in config. Manual moderation
        // bans above still apply. Platform/hardware never triggers this branch.
        if !self.config.effective_enabled() {
            return Verdict {
                allowed: true,
                action: "allow".to_string(),
                suspicion: 0,
                delta: 0,
                flags: Vec::new(),
                exemptions,
                flagged_modules,
                mode: platform.trust_mode().to_string(),
                platform: platform.id().to_string(),
                platform_icon: platform.icon().to_string(),
                normalized_dt_ms: dt.normalized_total_ms,
                spike_count: dt.spike_count,
                token_ok: true,
                message: "Automatic anti-cheat is disabled.".to_string(),
            };
        }

        // 1. Signed session token.
        // Session tokens are long-lived for the session TTL and reused by
        // heartbeats, so replay deduplication is only enforced by explicit
        // verify_token(..., check_replay = true) callers (login/join).
        let token_result = if report.session_token.trim().is_empty() {
            Err("Missing session token.".to_string())
        } else {
            self.verify_token(
                &report.session_token,
                &report.account_id,
                platform,
                now_unix,
                false,
            )
        };
        let token_ok = token_result.is_ok();
        if !token_ok {
            // Reject before any module/heartbeat checks, scoring, last_move or
            // other state mutation. An unauthenticated caller must not be able
            // to add suspicion to an account by naming a blocked module.
            let why = token_result.err().unwrap_or_default();
            let suspicion = self
                .players
                .lock()
                .unwrap()
                .get(&report.account_id)
                .map(|s| s.score)
                .unwrap_or(0);
            return Verdict {
                allowed: false,
                action: "reject".to_string(),
                suspicion,
                delta: 0,
                flags: vec![Flag {
                    code: "invalid_session_token".to_string(),
                    weight: 0,
                    detail: why.clone(),
                }],
                exemptions: Vec::new(),
                flagged_modules: Vec::new(),
                mode: platform.trust_mode().to_string(),
                platform: platform.id().to_string(),
                platform_icon: platform.icon().to_string(),
                normalized_dt_ms: dt.normalized_total_ms,
                spike_count: dt.spike_count,
                token_ok: false,
                message: why,
            };
        }

        // 2. Module inspection runs on every platform. Only names in
        // `blocked_names` can flag; unknown or platform/VM modules never do.
        self.evaluate_modules(
            platform,
            &report.modules,
            &mut flags,
            &mut exemptions,
            &mut flagged_modules,
        );

        // 3. Common server-side heartbeat checks (PC + console).
        let ignored_translation = platform.is_translation_layer();
        self.evaluate_heartbeat_checks(report, platform, &dt, now_unix_ms, &mut flags);

        // 4. Score + action.
        let mut players = self.players.lock().unwrap();
        let state = players.entry(report.account_id.clone()).or_default();
        // Decay since the previous heartbeat.
        if state.updated_at_ms > 0 && now_unix_ms > state.updated_at_ms {
            let minutes = (now_unix_ms - state.updated_at_ms) as f64 / 60_000.0;
            let decay = (minutes * f64::from(self.config.scoring.decay_per_minute)).floor() as i32;
            state.score = (state.score - decay).max(0);
        }
        let delta: i32 = flags.iter().map(|f| f.weight).sum();
        state.score = (state.score + delta).clamp(0, self.config.scoring.max_score);
        state.updated_at_ms = now_unix_ms;
        state.platform = platform;
        state.last_flags = flags.iter().map(|f| f.code.clone()).collect();
        let (allowed, action, message) = if state.score >= self.config.scoring.ban_threshold {
            (
                false,
                "ban".to_string(),
                "Suspicion score reached the ban threshold.".to_string(),
            )
        } else if state.score >= self.config.scoring.kick_threshold {
            (
                false,
                "kick".to_string(),
                "Suspicion score reached the kick threshold.".to_string(),
            )
        } else {
            let mode = if platform.is_mobile() {
                "Mobile heartbeat check passed."
            } else if platform.is_console() {
                "Console heartbeat check passed."
            } else {
                "Heartbeat accepted."
            };
            (true, "allow".to_string(), mode.to_string())
        };
        state.action = action.clone();

        let _ = ignored_translation;
        Verdict {
            allowed,
            action,
            suspicion: state.score,
            delta,
            flags,
            exemptions,
            flagged_modules,
            mode: platform.trust_mode().to_string(),
            platform: platform.id().to_string(),
            platform_icon: platform.icon().to_string(),
            normalized_dt_ms: dt.normalized_total_ms,
            spike_count: dt.spike_count,
            token_ok,
            message,
        }
    }

    fn evaluate_modules(
        &self,
        _platform: Platform,
        modules: &[ModuleInfo],
        flags: &mut Vec<Flag>,
        exemptions: &mut Vec<String>,
        flagged: &mut Vec<String>,
    ) {
        let ex = &self.config.exemptions;
        for m in modules {
            let name = m.name.to_ascii_lowercase();
            let path = m.path.to_ascii_lowercase();
            let hay = format!("{name} {path}");
            if ex.blocked_names.iter().any(|b| {
                let needle = b.trim().to_ascii_lowercase();
                !needle.is_empty() && hay.contains(&needle)
            }) {
                flagged.push(m.name.clone());
                flags.push(Flag {
                    code: "blocked_module".to_string(),
                    weight: 200,
                    detail: format!("Blocked cheat/debugger module: {}", m.name),
                });
                continue;
            }
            // Layers shipped by an OS, translation layer, handheld or virtual
            // machine are exempt. Everything else is unknown, not a cheat:
            // unknown modules must never flag or block a platform or device.
            let is_platform_layer = ex
                .linux_libs
                .iter()
                .chain(ex.macos_libs.iter())
                .chain(ex.vm_libs.iter())
                .chain(ex.windows_overlays.iter())
                .chain(ex.windows_trusted.iter())
                .any(|w| {
                    let needle = w.trim().to_ascii_lowercase();
                    !needle.is_empty() && hay.contains(&needle)
                });
            if is_platform_layer {
                exemptions.push(m.name.clone());
            }
        }
    }

    fn evaluate_heartbeat_checks(
        &self,
        report: &HeartbeatReport,
        platform: Platform,
        dt: &DtAnalysis,
        now_unix_ms: i64,
        flags: &mut Vec<Flag>,
    ) {
        // --- Movement / physics ---
        if let Some(mv) = &report.movement {
            let lower_flags: HashSet<String> =
                mv.flags.iter().map(|f| f.to_ascii_lowercase()).collect();
            let safe_flag = [
                "spectating",
                "teleporting",
                "rebooting",
                "rift",
                "respawn",
                "loading",
            ]
            .iter()
            .any(|f| lower_flags.contains(*f));
            let mut players = self.players.lock().unwrap();
            let state = players.entry(report.account_id.clone()).or_default();
            let prev = state.last_move.clone();
            if !safe_flag {
                if let Some(prev) = &prev {
                    let elapsed_ms = (now_unix_ms - prev.at_unix_ms).max(1) as f64;
                    let dt_s = (elapsed_ms / 1000.0).max(0.02);
                    let dx = mv.pos[0] - prev.pos[0];
                    let dy = mv.pos[1] - prev.pos[1];
                    let dz = mv.pos[2] - prev.pos[2];
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    let vertical = dz.abs();

                    let mut mult = 1.0_f64;
                    if lower_flags.contains("vehicle") {
                        mult = mult.max(self.config.movement.vehicle_speed_multiplier);
                    }
                    if lower_flags.contains("skydiving") {
                        mult = mult.max(self.config.movement.skydive_speed_multiplier);
                    }
                    if lower_flags.contains("grappling") {
                        mult = mult.max(self.config.movement.grapple_speed_multiplier);
                    }
                    if lower_flags.contains("zipline") || lower_flags.contains("grindrail") {
                        mult = mult.max(self.config.movement.rail_speed_multiplier);
                    }
                    if lower_flags.contains("launched") {
                        mult = mult.max(2.0);
                    }
                    let mut speed_limit = self.config.movement.max_horizontal_speed * mult;

                    // Translation layers (Wine/Proton/DXVK and CrossOver/GPTK/Rosetta):
                    // frame spikes inflate raw dt. They never count as speedhack time and
                    // instead grant distance allowance for the spike fraction only.
                    let mut spike_allowance = 0.0_f64;
                    if platform.is_translation_layer() {
                        speed_limit *= self.config.movement.translation_layer_speed_allowance;
                        let mut extra_s =
                            ((dt.raw_total_ms - dt.normalized_total_ms) / 1000.0).max(0.0);
                        spike_allowance = extra_s * speed_limit * 1.5;
                        if lower_flags.contains("frame_spike") && extra_s < 0.05 {
                            extra_s = 0.05;
                            spike_allowance = extra_s * speed_limit * 1.5;
                        }
                    } else if dt.samples >= 8 && dt.median_ms > 0.0 && dt.spike_count == 0 {
                        // Client simulated time running ahead of server time.
                        if dt.raw_total_ms > elapsed_ms * 1.45 + 250.0 {
                            flags.push(Flag {
                                code: "time_desync".to_string(),
                                weight: 45,
                                detail: format!(
                                    "Client frame time {:.0} ms exceeds server interval {:.0} ms.",
                                    dt.raw_total_ms, elapsed_ms
                                ),
                            });
                        }
                    }

                    let grace_active = now_unix_ms < prev.grace_until_unix_ms
                        || lower_flags.contains("frame_spike");
                    let slack = self.config.movement.slack_units
                        + spike_allowance
                        + if grace_active { 1500.0 } else { 0.0 };
                    let allowed = speed_limit * dt_s + slack;
                    if grace_active
                        && prev.grace_until_unix_ms == 0
                        && platform.is_translation_layer()
                    {
                        // First spike on this connection: start a short grace window.
                        if let Some(st) = state.last_move.as_mut() {
                            st.grace_until_unix_ms =
                                now_unix_ms + self.config.movement.teleport_grace_ms as i64;
                        }
                    }
                    if dist > allowed && dist > 1.0 {
                        let ratio = dist / allowed.max(1.0);
                        let spike_covered = dist
                            <= speed_limit * dt_s
                                + spike_allowance * 2.0
                                + self.config.movement.slack_units * 2.0;
                        if spike_covered && platform.is_translation_layer() {
                            // Explained by translation-layer frame spikes; no flag.
                        } else if dist > self.config.movement.max_step_distance
                            && !(platform.is_translation_layer()
                                && spike_allowance + self.config.movement.slack_units
                                    >= dist - self.config.movement.max_step_distance)
                        {
                            flags.push(Flag {
                                code: "teleport".to_string(),
                                weight: 85,
                                detail: format!(
                                    "Movement step {:.0} units exceeds teleport threshold.",
                                    dist
                                ),
                            });
                            if let Some(st) = state.last_move.as_mut() {
                                st.grace_until_unix_ms =
                                    now_unix_ms + self.config.movement.teleport_grace_ms as i64;
                            }
                        } else {
                            flags.push(Flag {
                                code: "movement_speed".to_string(),
                                weight: if ratio > 2.0 { 60 } else { 40 },
                                detail: format!(
                                    "Movement speed {:.0} u/s above limit {:.0} u/s (x{:.2}).",
                                    dist / dt_s,
                                    speed_limit,
                                    ratio
                                ),
                            });
                        }
                    }

                    let vertical_limit = self.config.movement.max_vertical_speed * mult;
                    let vertical_allowed = vertical_limit * dt_s + slack;
                    let vertical_exempt = lower_flags.contains("launched")
                        || lower_flags.contains("skydiving")
                        || lower_flags.contains("grappling")
                        || lower_flags.contains("vehicle");
                    if !vertical_exempt && vertical > vertical_allowed && vertical > 1.0 {
                        flags.push(Flag {
                            code: "vertical_launch".to_string(),
                            weight: 40,
                            detail: format!("Vertical step {:.0} units above limit.", vertical),
                        });
                    }
                }
            }
            let position_valid = mv.pos.iter().all(|c| c.is_finite() && c.abs() <= 600_000.0);
            if !position_valid {
                flags.push(Flag {
                    code: "world_bounds".to_string(),
                    weight: 70,
                    detail: "Player position is outside valid world bounds.".to_string(),
                });
            }
            let st = players.entry(report.account_id.clone()).or_default();
            // Only a finite in-bounds position becomes the next baseline. A NaN
            // or Inf sample must never poison later movement comparisons.
            if position_valid {
                let grace = st
                    .last_move
                    .as_ref()
                    .map(|p| p.grace_until_unix_ms)
                    .unwrap_or(0);
                let grace = if safe_flag {
                    now_unix_ms + self.config.movement.teleport_grace_ms as i64
                } else {
                    grace
                };
                st.last_move = Some(LastMove {
                    pos: mv.pos,
                    at_unix_ms: now_unix_ms,
                    grace_until_unix_ms: grace,
                });
            }
        }

        // --- Combat traces ---
        if let Some(c) = &report.combat {
            let cc = &self.config.combat;
            if c.shots_fired >= 4
                && c.min_shot_interval_ms > 0.0
                && c.min_shot_interval_ms < cc.min_fire_interval_ms
            {
                flags.push(Flag {
                    code: "fire_rate".to_string(),
                    weight: 45,
                    detail: format!(
                        "Minimum shot interval {:.1} ms is below the {:.0} ms limit.",
                        c.min_shot_interval_ms, cc.min_fire_interval_ms
                    ),
                });
            }
            if c.max_damage_hit > cc.max_damage_per_hit {
                flags.push(Flag {
                    code: "damage_cap".to_string(),
                    weight: 60,
                    detail: format!(
                        "Single hit damage {:.0} exceeds the {:.0} cap.",
                        c.max_damage_hit, cc.max_damage_per_hit
                    ),
                });
            }
            if c.eliminations_last_minute > cc.max_eliminations_per_minute {
                flags.push(Flag {
                    code: "elimination_rate".to_string(),
                    weight: 50,
                    detail: format!(
                        "{} eliminations in one minute exceeds the limit.",
                        c.eliminations_last_minute
                    ),
                });
            }
            if c.hits >= cc.min_shots_for_ratio && c.hits > 0 {
                let ratio = f64::from(c.headshots) / f64::from(c.hits);
                if ratio > cc.max_headshot_ratio {
                    flags.push(Flag {
                        code: "headshot_ratio".to_string(),
                        weight: 35,
                        detail: format!(
                            "Headshot ratio {:.0}% is above the {:.0}% limit.",
                            ratio * 100.0,
                            cc.max_headshot_ratio * 100.0
                        ),
                    });
                }
            }
        }

        // --- Network packet rates ---
        if let Some(n) = &report.network {
            let mult = if platform.is_heartbeat_only() {
                self.config.console.packet_rate_multiplier
            } else {
                1.0
            };
            let pps_limit =
                (f64::from(self.config.network.max_packets_per_second) * mult).round() as u32;
            let bps_limit = (self.config.network.max_bytes_per_second as f64 * mult).round() as u64;
            if n.packets_sent_per_second > pps_limit {
                flags.push(Flag {
                    code: "packet_flood".to_string(),
                    weight: 55,
                    detail: format!(
                        "{} packets/s above the {} packets/s limit.",
                        n.packets_sent_per_second, pps_limit
                    ),
                });
            }
            if n.bytes_sent_per_second > bps_limit {
                flags.push(Flag {
                    code: "bandwidth_flood".to_string(),
                    weight: 40,
                    detail: format!(
                        "{} bytes/s above the {} bytes/s limit.",
                        n.bytes_sent_per_second, bps_limit
                    ),
                });
            }
        }

        // --- Inventory and build limits ---
        if let Some(inv) = &report.inventory {
            let bc = &self.config.build_rules;
            if inv.mutations_last_minute > bc.max_inventory_mutations_per_minute {
                flags.push(Flag {
                    code: "inventory_mutation".to_string(),
                    weight: 40,
                    detail: format!(
                        "{} inventory changes in one minute exceeds the limit.",
                        inv.mutations_last_minute
                    ),
                });
            }
            if inv.builds_last_second > bc.max_builds_per_second {
                flags.push(Flag {
                    code: "build_rate".to_string(),
                    weight: 45,
                    detail: format!(
                        "{} builds/s above the {} builds/s limit.",
                        inv.builds_last_second, bc.max_builds_per_second
                    ),
                });
            }
            if inv.edits_last_second > bc.max_edits_per_second {
                flags.push(Flag {
                    code: "edit_rate".to_string(),
                    weight: 35,
                    detail: format!(
                        "{} edits/s above the {} edits/s limit.",
                        inv.edits_last_second, bc.max_edits_per_second
                    ),
                });
            }
            if inv.hash_mismatch {
                flags.push(Flag {
                    code: "inventory_desync".to_string(),
                    weight: 60,
                    detail: "Client inventory hash does not match the server vault.".to_string(),
                });
            }
            if inv.desync_count > 3 {
                flags.push(Flag {
                    code: "inventory_desync_repeat".to_string(),
                    weight: 40,
                    detail: format!("{} inventory desync events reported.", inv.desync_count),
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Normalize frame deltas. On translation layers (Wine/Proton/DXVK/gamescope,
/// CrossOver/GPTK/Rosetta) frame spikes are clamped to a generous cap so
/// clock jitter never becomes speedhack evidence.
pub fn analyze_frame_times(samples: &[f64], is_translation: bool) -> DtAnalysis {
    let clean: Vec<f64> = samples
        .iter()
        .copied()
        .filter(|s| s.is_finite() && *s > 0.0)
        .collect();
    if clean.is_empty() {
        return DtAnalysis {
            median_ms: 0.0,
            raw_total_ms: 0.0,
            normalized_total_ms: 0.0,
            spike_count: 0,
            spike_ratio: 1.0,
            samples: 0,
        };
    }
    let mut sorted = clean.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = sorted[sorted.len() / 2];
    let cap = if is_translation {
        median * 5.0 + 60.0
    } else {
        median * 3.0 + 25.0
    }
    .max(16.0);
    let raw_total: f64 = clean.iter().sum();
    let clamped: f64 = clean.iter().map(|s| s.min(cap)).sum();
    let spike_count = clean.iter().filter(|s| **s > cap).count() as u32;
    DtAnalysis {
        median_ms: median,
        raw_total_ms: raw_total,
        normalized_total_ms: clamped,
        spike_count,
        spike_ratio: if raw_total > 0.0 {
            clamped / raw_total
        } else {
            1.0
        },
        samples: clean.len() as u32,
    }
}

/// True when a module name or path is an exempted translation/capture layer.
pub fn is_translation_layer_whitelisted(
    platform: Platform,
    name_or_path: &str,
    cfg: &AnticheatConfig,
) -> bool {
    let hay = name_or_path.to_ascii_lowercase();
    let list = match platform {
        Platform::Linux => &cfg.exemptions.linux_libs,
        Platform::MacAppleSilicon => &cfg.exemptions.macos_libs,
        Platform::WindowsPc | Platform::WindowsHandheld => &cfg.exemptions.windows_overlays,
        _ => return false,
    };
    list.iter()
        .any(|w| !w.is_empty() && hay.contains(&w.to_ascii_lowercase()))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn fnv1a64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> ShieldEngine {
        ShieldEngine::new(AnticheatConfig::default(), b"unit-test-secret")
    }

    fn token(e: &ShieldEngine, account: &str, platform: Platform) -> String {
        let now = 1_800_000_000;
        e.issue_token(account, platform, now).token
    }

    fn base_report(account: &str, platform: Platform, tok: &str) -> HeartbeatReport {
        HeartbeatReport {
            platform: platform.id().to_string(),
            account_id: account.to_string(),
            session_token: tok.to_string(),
            source: "console".to_string(),
            ..Default::default()
        }
    }

    const NOW_MS: i64 = 1_800_000_000_000 + 5_000;

    #[test]
    fn embedded_config_has_all_platform_lists() {
        let cfg = AnticheatConfig::default();
        for needle in ["winegstreamer", "dxvk", "vkd3d-proton", "gamescope"] {
            assert!(
                cfg.exemptions.linux_libs.iter().any(|x| x == needle),
                "missing {needle}"
            );
        }
        for needle in ["libmoltenvk", "d3dmetal", "wine64-preloader"] {
            assert!(
                cfg.exemptions.macos_libs.iter().any(|x| x == needle),
                "missing {needle}"
            );
        }
        for needle in [
            "vmware",
            "virtualbox",
            "hyper-v",
            "qemu",
            "kvm",
            "parallels",
        ] {
            assert!(
                cfg.exemptions.vm_libs.iter().any(|x| x == needle),
                "missing {needle}"
            );
        }
        assert!(cfg.enabled);
    }

    #[test]
    fn token_roundtrip_and_failures() {
        let e = engine();
        let now = 1_800_000_000;
        let issued = e.issue_token("acc1", Platform::WindowsPc, now);
        assert_eq!(issued.mode, "pc");
        let claims = e
            .verify_token(&issued.token, "acc1", Platform::WindowsPc, now + 1, true)
            .unwrap();
        assert_eq!(claims.a, "acc1");
        assert_eq!(claims.p, "windows_pc");
        // Replay rejected.
        assert!(e
            .verify_token(&issued.token, "acc1", Platform::WindowsPc, now + 2, true)
            .is_err());
        // Tampered token rejected.
        let tampered = format!("{}x", issued.token);
        assert!(e
            .verify_token(&tampered, "acc1", Platform::WindowsPc, now + 2, false)
            .is_err());
        // Expired token rejected.
        assert!(e
            .verify_token(
                &issued.token,
                "acc1",
                Platform::WindowsPc,
                now + 9999,
                false
            )
            .is_err());
        // Wrong platform rejected.
        assert!(e
            .verify_token(&issued.token, "acc1", Platform::Linux, now + 3, false)
            .is_err());
        // Wrong account rejected.
        assert!(e
            .verify_token(&issued.token, "acc2", Platform::WindowsPc, now + 4, false)
            .is_err());
    }

    #[test]
    fn platform_detection_covers_all_targets() {
        assert_eq!(
            Platform::detect("Fortnite/++Fortnite+Release-44.10 Windows/10.0.26100", None),
            Platform::WindowsPc
        );
        assert_eq!(
            Platform::detect("ROG Ally RC71L Handheld Windows", None),
            Platform::WindowsHandheld
        );
        assert_eq!(
            Platform::detect("Mozilla/5.0 (X11; Linux x86_64) Steam Deck", None),
            Platform::Linux
        );
        assert_eq!(
            Platform::detect("Fortnite Macintosh CrossOver/24 Rosetta", None),
            Platform::MacAppleSilicon
        );
        assert_eq!(
            Platform::detect("Xbox Series X UWP GDK", None),
            Platform::XboxSeries
        );
        assert_eq!(Platform::detect("Xbox One UWP", None), Platform::XboxOne);
        assert_eq!(
            Platform::detect("PlayStation 5 libhttp/1.1 Prospero", None),
            Platform::Ps5
        );
        assert_eq!(
            Platform::detect("PlayStation 4 Orbis libhttp", None),
            Platform::Ps4
        );
        assert_eq!(Platform::detect("Fortnite/++Fortnite+Release-44.10 (iPhone; CPU iPhone OS 17_5 like Mac OS X) CFNetwork/1496", None), Platform::Ios);
        assert_eq!(
            Platform::detect(
                "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Build/AP2A)",
                None
            ),
            Platform::Android
        );
        assert_eq!(Platform::from_id("ios_ch1_s3"), Some(Platform::Ios));
        assert_eq!(Platform::from_id("android"), Some(Platform::Android));
        assert_eq!(Platform::Ios.trust_mode(), "console");
        assert_eq!(Platform::Android.trust_mode(), "console");
        assert_eq!(
            Platform::detect("anything", Some("mac_apple_silicon")),
            Platform::MacAppleSilicon
        );
        assert_eq!(
            Platform::from_id("virtual_machine"),
            Some(Platform::VirtualMachine)
        );
        assert_eq!(Platform::from_id("vmware"), Some(Platform::VirtualMachine));
        assert_eq!(Platform::from_id("qemu"), Some(Platform::VirtualMachine));
        assert_eq!(
            Platform::from_id("parallels"),
            Some(Platform::VirtualMachine)
        );
        assert_eq!(Platform::from_id("linux_desktop"), Some(Platform::Linux));
        assert_eq!(Platform::from_id("handheld_linux"), Some(Platform::Linux));
        assert_eq!(
            Platform::from_id("gaming_laptop"),
            Some(Platform::WindowsPc)
        );
        assert_eq!(Platform::VirtualMachine.trust_mode(), "pc");
        assert!(Platform::VirtualMachine.is_translation_layer());
        let cfg = AnticheatConfig::default();
        assert!(cfg.console.matches_user_agent("Xbox Series X GDK/2601"));
        assert!(cfg.console.matches_user_agent("PS5 libhttp/1.1"));
        assert!(!cfg.console.matches_user_agent("Windows/10.0 Fortnite"));
    }

    #[test]
    fn linux_wine_dxvk_gamescope_modules_are_whitelisted() {
        let e = engine();
        let tok = token(&e, "linux1", Platform::Linux);
        let mut report = base_report("linux1", Platform::Linux, &tok);
        report.modules = vec![
            ModuleInfo {
                name: "winegstreamer.so".into(),
                path: "/usr/lib/winegstreamer.so".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "dxvk_d3d11.dll".into(),
                path: "/home/deck/.steam/.../dxvk/d3d11.dll".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "libvkd3d-proton.so".into(),
                path: "/usr/lib/libvkd3d-proton.so".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "gamescope".into(),
                path: "/usr/bin/gamescope".into(),
                ..Default::default()
            },
        ];
        let v = e.evaluate(&report, NOW_MS);
        assert!(v.allowed, "expected allow, got {:?}", v.flags);
        assert_eq!(v.action, "allow");
        assert!(v.flags.is_empty());
        assert_eq!(v.exemptions.len(), 4);
        assert_eq!(v.mode, "pc");
    }

    #[test]
    fn mac_crossover_gptk_modules_are_whitelisted_and_spikes_do_not_flag() {
        let e = engine();
        let tok = token(&e, "mac1", Platform::MacAppleSilicon);
        let mut report = base_report("mac1", Platform::MacAppleSilicon, &tok);
        report.modules = vec![
            ModuleInfo {
                name: "libMoltenVK.dylib".into(),
                path: "/Applications/CrossOver.app/libMoltenVK.dylib".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "D3DMetal.framework".into(),
                path: "/Applications/Game Porting Toolkit/D3DMetal.framework".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "wine64-preloader".into(),
                path: "/Applications/CrossOver.app/wine64-preloader".into(),
                ..Default::default()
            },
        ];
        // 60 Hz frames with two 180 ms Rosetta/CrossOver spikes.
        let mut frames = vec![16.6_f64; 30];
        frames[10] = 180.0;
        frames[11] = 240.0;
        report.frame_samples_ms = frames;
        // Baseline then a large step that the spike fraction fully covers.
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            flags: vec!["skydiving".into()],
            dt_ms: 33.0,
            ..Default::default()
        });
        let v1 = e.evaluate(&report, NOW_MS);
        assert!(v1.allowed, "{:?}", v1.flags);
        assert!(v1.spike_count >= 2);
        report.movement = Some(MovementSample {
            pos: [900.0, 420.0, 0.0],
            flags: vec!["frame_spike".into()],
            dt_ms: 420.0,
            ..Default::default()
        });
        let v2 = e.evaluate(&report, NOW_MS + 33);
        assert!(
            v2.allowed,
            "Rosetta spike produced false positive: {:?}",
            v2.flags
        );
        assert!(!v2.flags.iter().any(|f| f.code == "movement_speed"
            || f.code == "teleport"
            || f.code == "time_desync"));
    }

    #[test]
    fn windows_speedhack_flagged_and_unknown_unsigned_module_ignored() {
        let e = engine();
        let tok = token(&e, "win1", Platform::WindowsPc);
        let mut report = base_report("win1", Platform::WindowsPc, &tok);
        report.source = "client".into();
        report.modules = vec![ModuleInfo {
            name: "cool_overlay.dll".into(),
            path: "C:\\temp\\cool_overlay.dll".into(),
            signed: false,
            ..Default::default()
        }];
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            ..Default::default()
        });
        let v1 = e.evaluate(&report, NOW_MS);
        assert_eq!(v1.action, "allow");
        assert!(
            v1.flags.is_empty(),
            "unknown module must not flag: {:?}",
            v1.flags
        );
        assert_eq!(v1.suspicion, 0);
        // 1500 units in 33 ms = 45,000 u/s (speedhack).
        report.movement = Some(MovementSample {
            pos: [1500.0, 0.0, 0.0],
            dt_ms: 33.0,
            ..Default::default()
        });
        let v2 = e.evaluate(&report, NOW_MS + 33);
        assert!(
            v2.flags.iter().any(|f| f.code == "movement_speed"),
            "{:?}",
            v2.flags
        );
        assert_eq!(v2.suspicion, 60);
        // Two speedhack steps cross the kick threshold (100).
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            dt_ms: 33.0,
            ..Default::default()
        });
        let v3 = e.evaluate(&report, NOW_MS + 66);
        assert!(!v3.allowed);
        assert!(v3.flags.iter().any(|f| f.code == "movement_speed"));
        assert_eq!(v3.action, "kick");
    }

    #[test]
    fn virtual_machine_modules_are_clean_on_vm_hardware() {
        let e = engine();
        let tok = token(&e, "vm1", Platform::VirtualMachine);
        let mut report = base_report("vm1", Platform::VirtualMachine, &tok);
        report.modules = vec![
            ModuleInfo {
                name: "vmware-vmx.exe".into(),
                path: "C:\\Program Files\\VMware\\vmware-vmx.exe".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "VBoxGuest.sys".into(),
                path: "C:\\Windows\\System32\\drivers\\VBoxGuest.sys".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "vmtoolsd.exe".into(),
                path: "C:\\Program Files\\VMware Tools\\vmtoolsd.exe".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "virtio_gpu.dll".into(),
                path: "C:\\Windows\\System32\\virtio_gpu.dll".into(),
                ..Default::default()
            },
            ModuleInfo {
                name: "some_custom_hardware_helper.dll".into(),
                path: "C:\\Apps\\some_custom_hardware_helper.dll".into(),
                ..Default::default()
            },
        ];
        let mut frames = vec![16.6_f64; 30];
        frames[10] = 210.0;
        frames[20] = 260.0;
        report.frame_samples_ms = frames;
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            flags: vec!["skydiving".into()],
            dt_ms: 33.0,
            ..Default::default()
        });
        let v = e.evaluate(&report, NOW_MS);
        assert!(
            v.allowed,
            "VM must never be flagged for hardware/modules: {:?}",
            v.flags
        );
        assert!(v.flags.is_empty(), "{:?}", v.flags);
        assert_eq!(v.action, "allow");
        assert_eq!(v.platform, "virtual_machine");
        assert_eq!(v.mode, "pc");
        assert!(v.spike_count >= 2);
    }

    #[test]
    fn unknown_modules_never_flag_on_any_platform() {
        for platform in [
            Platform::WindowsPc,
            Platform::WindowsHandheld,
            Platform::Linux,
            Platform::MacAppleSilicon,
            Platform::VirtualMachine,
        ] {
            let e = engine();
            let tok = token(&e, "unk1", platform);
            let mut report = base_report("unk1", platform, &tok);
            report.modules = vec![ModuleInfo {
                name: "unknown_platform_layer.so".into(),
                path: "/opt/vendor/unknown_platform_layer.so".into(),
                ..Default::default()
            }];
            let v = e.evaluate(&report, NOW_MS);
            assert!(v.allowed, "{platform:?}: {:?}", v.flags);
            assert!(
                v.flags.is_empty(),
                "{platform:?} flagged unknown module: {:?}",
                v.flags
            );
            assert_eq!(v.suspicion, 0);
        }
    }

    #[test]
    fn blocked_cheat_module_flags_on_windows_linux_mac_and_vm() {
        for platform in [
            Platform::WindowsPc,
            Platform::Linux,
            Platform::MacAppleSilicon,
            Platform::VirtualMachine,
        ] {
            let e = engine();
            let tok = token(&e, "cheater", platform);
            let mut report = base_report("cheater", platform, &tok);
            report.modules = vec![ModuleInfo {
                name: "CheatEngine70.dll".into(),
                path: "/tmp/CheatEngine70.dll".into(),
                ..Default::default()
            }];
            let v = e.evaluate(&report, NOW_MS);
            assert!(!v.allowed, "{platform:?} did not flag injected cheat");
            assert!(
                v.flags.iter().any(|f| f.code == "blocked_module"),
                "{platform:?}: {:?}",
                v.flags
            );
            assert_eq!(v.action, "ban");
            assert!(v.flagged_modules.iter().any(|m| m == "CheatEngine70.dll"));
        }
    }

    #[test]
    fn disabled_anticheat_allows_everything_except_manual_bans() {
        let cfg = AnticheatConfig {
            enabled: false,
            ..Default::default()
        };
        let e = ShieldEngine::new(cfg, b"unit-test-secret");
        let tok = token(&e, "off1", Platform::WindowsPc);
        let mut report = base_report("off1", Platform::WindowsPc, &tok);
        report.modules = vec![ModuleInfo {
            name: "CheatEngine70.dll".into(),
            ..Default::default()
        }];
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            ..Default::default()
        });
        let v1 = e.evaluate(&report, NOW_MS);
        assert!(v1.allowed);
        assert_eq!(v1.action, "allow");
        assert!(v1.flags.is_empty());
        assert_eq!(v1.suspicion, 0);
        report.movement = Some(MovementSample {
            pos: [30000.0, 0.0, 0.0],
            dt_ms: 33.0,
            ..Default::default()
        });
        let v2 = e.evaluate(&report, NOW_MS + 33);
        assert!(
            v2.allowed,
            "disabled anti-cheat must not flag: {:?}",
            v2.flags
        );
        assert!(v2.flags.is_empty());
        // Manual moderation bans still apply independently.
        e.ban("off1", "manual moderation ban");
        let v3 = e.evaluate(&report, NOW_MS + 66);
        assert!(!v3.allowed);
        assert_eq!(v3.action, "ban");
    }

    #[test]
    fn signed_and_trusted_windows_modules_are_clean() {
        let e = engine();
        let tok = token(&e, "win2", Platform::WindowsPc);
        let mut report = base_report("win2", Platform::WindowsPc, &tok);
        report.modules = vec![
            ModuleInfo {
                name: "ProjectR_Hook.dll".into(),
                path: "C:\\Games\\ProjectR\\ProjectR_Hook.dll".into(),
                signed: false,
                ..Default::default()
            },
            ModuleInfo {
                name: "kernel32.dll".into(),
                path: "C:\\Windows\\System32\\kernel32.dll".into(),
                signed: false,
                ..Default::default()
            },
            ModuleInfo {
                name: "vendoroverlay.dll".into(),
                path: "C:\\Program Files\\ArmouryCrate\\vendoroverlay.dll".into(),
                signed: false,
                ..Default::default()
            },
            ModuleInfo {
                name: "SomeSigned.dll".into(),
                path: "C:\\Apps\\SomeSigned.dll".into(),
                signed: true,
                ..Default::default()
            },
        ];
        let v = e.evaluate(&report, NOW_MS);
        assert!(v.allowed);
        assert!(v.flags.is_empty(), "{:?}", v.flags);
    }

    #[test]
    fn blocked_cheat_module_bans_on_all_desktop_platforms() {
        for platform in [
            Platform::WindowsPc,
            Platform::Linux,
            Platform::MacAppleSilicon,
        ] {
            let e = engine();
            let tok = token(&e, "cheater", platform);
            let mut report = base_report("cheater", platform, &tok);
            report.modules = vec![ModuleInfo {
                name: "CheatEngine-x86_64.dll".into(),
                path: "/tmp/CheatEngine".into(),
                ..Default::default()
            }];
            let v = e.evaluate(&report, NOW_MS);
            assert!(!v.allowed, "{platform:?}");
            assert_eq!(v.action, "ban", "{platform:?}");
        }
    }

    #[test]
    fn console_heartbeat_mode_xbox_and_playstation_without_modules() {
        for platform in [
            Platform::XboxSeries,
            Platform::XboxOne,
            Platform::Ps4,
            Platform::Ps5,
        ] {
            let e = engine();
            let tok = token(&e, "console1", platform);
            let mut report = base_report("console1", platform, &tok);
            report.source = "console".into();
            report.frame_samples_ms = vec![16.6; 20];
            report.movement = Some(MovementSample {
                pos: [100.0, 200.0, 50.0],
                ..Default::default()
            });
            report.combat = Some(CombatSample {
                shots_fired: 10,
                min_shot_interval_ms: 110.0,
                max_damage_hit: 120.0,
                eliminations_last_minute: 3,
                headshots: 2,
                hits: 8,
            });
            report.network = Some(NetworkSample {
                packets_sent_per_second: 120,
                bytes_sent_per_second: 40_000,
            });
            report.inventory = Some(InventorySample {
                mutations_last_minute: 5,
                builds_last_second: 2,
                edits_last_second: 1,
                hash_mismatch: false,
                desync_count: 0,
            });
            let v = e.evaluate(&report, NOW_MS);
            assert!(v.allowed, "{platform:?}: {:?}", v.flags);
            assert_eq!(v.mode, "console");
            assert!(v.flagged_modules.is_empty());
            assert_eq!(v.action, "allow");

            // A module list on a console is ignored (no Windows PE expectations).
            report.modules = vec![ModuleInfo {
                name: "whatever.dll".into(),
                ..Default::default()
            }];
            let v2 = e.evaluate(&report, NOW_MS + 20_000);
            assert!(v2.allowed);
            assert!(v2.flags.iter().all(|f| f.code != "untrusted_module"));
        }
    }

    #[test]
    fn mobile_heartbeat_mode_for_ios_and_android() {
        for platform in [Platform::Ios, Platform::Android] {
            let e = engine();
            let tok = token(&e, "mobile1", platform);
            let mut report = base_report("mobile1", platform, &tok);
            report.source = "client".into();
            report.frame_samples_ms = vec![16.6; 20];
            report.movement = Some(MovementSample {
                pos: [100.0, 200.0, 50.0],
                ..Default::default()
            });
            report.combat = Some(CombatSample {
                shots_fired: 10,
                min_shot_interval_ms: 110.0,
                max_damage_hit: 120.0,
                eliminations_last_minute: 3,
                headshots: 2,
                hits: 8,
            });
            report.network = Some(NetworkSample {
                packets_sent_per_second: 120,
                bytes_sent_per_second: 40_000,
            });
            let v = e.evaluate(&report, NOW_MS);
            assert!(v.allowed, "{platform:?}: {:?}", v.flags);
            assert_eq!(v.mode, "console");
            assert_eq!(v.platform, platform.id());
            assert!(v.flagged_modules.is_empty());

            // Mobile clients never send Windows module lists; modules are ignored.
            report.modules = vec![ModuleInfo {
                name: "whatever.dll".into(),
                ..Default::default()
            }];
            let v2 = e.evaluate(&report, NOW_MS + 20_000);
            assert!(v2.allowed, "{platform:?}: {:?}", v2.flags);
            assert!(v2.flags.iter().all(|f| f.code != "untrusted_module"));

            // Forged tokens are rejected, and real server-side violations still flag.
            let mut forged = base_report("mobile1", platform, "forged.token");
            let bad = e.evaluate(&forged, NOW_MS + 40_000);
            assert!(!bad.allowed);
            assert_eq!(bad.action, "reject");

            forged.session_token = tok.clone();
            forged.movement = Some(MovementSample {
                pos: [100.0, 200.0, 50.0],
                ..Default::default()
            });
            let ok_again = e.evaluate(&forged, NOW_MS + 40_000);
            assert!(ok_again.allowed, "{platform:?}: {:?}", ok_again.flags);
            forged.movement = Some(MovementSample {
                pos: [30000.0, 0.0, 0.0],
                dt_ms: 100.0,
                ..Default::default()
            });
            forged.combat = Some(CombatSample {
                shots_fired: 20,
                min_shot_interval_ms: 10.0,
                max_damage_hit: 9999.0,
                eliminations_last_minute: 80,
                headshots: 49,
                hits: 50,
            });
            let bad2 = e.evaluate(&forged, NOW_MS + 40_040);
            assert!(!bad2.allowed);
            let codes: Vec<&str> = bad2.flags.iter().map(|f| f.code.as_str()).collect();
            assert!(codes.contains(&"fire_rate"), "{codes:?}");
            assert!(codes.contains(&"damage_cap"), "{codes:?}");
            assert!(
                codes.contains(&"teleport") || codes.contains(&"movement_speed"),
                "{codes:?}"
            );
        }
    }

    #[test]
    fn console_rejects_forged_token_and_flags_server_side_violations() {
        let e = engine();
        let platform = Platform::Ps5;
        let mut report = base_report("ps5user", platform, "forged.token");
        let v = e.evaluate(&report, NOW_MS);
        assert!(!v.allowed);
        assert_eq!(v.action, "reject");
        assert!(!v.token_ok);
        assert!(v.flags.iter().any(|f| f.code == "invalid_session_token"));

        // Valid token: console mode still catches movement, packet, combat abuse.
        let tok = token(&e, "ps5user", platform);
        report.session_token = tok;
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            ..Default::default()
        });
        let ok = e.evaluate(&report, NOW_MS + 1000);
        assert!(ok.allowed);
        report.network = Some(NetworkSample {
            packets_sent_per_second: 900,
            bytes_sent_per_second: 900_000,
        });
        report.combat = Some(CombatSample {
            shots_fired: 20,
            min_shot_interval_ms: 10.0,
            max_damage_hit: 9999.0,
            eliminations_last_minute: 80,
            headshots: 49,
            hits: 50,
        });
        report.movement = Some(MovementSample {
            pos: [30000.0, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let bad = e.evaluate(&report, NOW_MS + 1040);
        assert!(!bad.allowed);
        let codes: Vec<&str> = bad.flags.iter().map(|f| f.code.as_str()).collect();
        assert!(codes.contains(&"packet_flood"), "{codes:?}");
        assert!(codes.contains(&"fire_rate"), "{codes:?}");
        assert!(codes.contains(&"damage_cap"), "{codes:?}");
        assert!(codes.contains(&"elimination_rate"), "{codes:?}");
        assert!(
            codes.contains(&"teleport") || codes.contains(&"movement_speed"),
            "{codes:?}"
        );
    }

    #[test]
    fn inventory_build_and_headshot_checks() {
        let e = engine();
        let tok = token(&e, "inv1", Platform::XboxSeries);
        let mut report = base_report("inv1", Platform::XboxSeries, &tok);
        report.inventory = Some(InventorySample {
            mutations_last_minute: 99,
            builds_last_second: 40,
            edits_last_second: 30,
            hash_mismatch: true,
            desync_count: 5,
        });
        report.combat = Some(CombatSample {
            shots_fired: 30,
            min_shot_interval_ms: 100.0,
            max_damage_hit: 80.0,
            eliminations_last_minute: 2,
            headshots: 25,
            hits: 25,
        });
        let v = e.evaluate(&report, NOW_MS);
        assert!(!v.allowed);
        let codes: Vec<&str> = v.flags.iter().map(|f| f.code.as_str()).collect();
        for expected in [
            "inventory_mutation",
            "build_rate",
            "edit_rate",
            "inventory_desync",
            "inventory_desync_repeat",
            "headshot_ratio",
        ] {
            assert!(codes.contains(&expected), "missing {expected} in {codes:?}");
        }
    }

    #[test]
    fn banned_account_is_always_rejected() {
        let e = engine();
        e.ban("badguy", "test ban");
        let tok = token(&e, "badguy", Platform::WindowsPc);
        let report = base_report("badguy", Platform::WindowsPc, &tok);
        let v = e.evaluate(&report, NOW_MS);
        assert!(!v.allowed);
        assert_eq!(v.action, "ban");
        assert!(e.is_banned("badguy"));
        e.unban("badguy");
        assert!(!e.is_banned("badguy"));
    }

    #[test]
    fn dt_normalization_clamps_spikes_only() {
        let frames = [16.0, 16.0, 200.0, 16.0, 16.0, 16.0];
        let normal = analyze_frame_times(&frames, false);
        let trans = analyze_frame_times(&frames, true);
        assert_eq!(normal.spike_count, 1);
        assert!(normal.normalized_total_ms < normal.raw_total_ms);
        assert!(trans.normalized_total_ms >= normal.normalized_total_ms);
        assert!(trans.spike_ratio > normal.spike_ratio);
    }

    #[test]
    fn webkit_user_agents_are_not_misdetected_as_macos() {
        let win_chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
        let linux_chrome = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
        let mac_chrome = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
        assert_eq!(Platform::detect(win_chrome, None), Platform::WindowsPc);
        assert_eq!(Platform::detect(linux_chrome, None), Platform::Linux);
        assert_eq!(
            Platform::detect(mac_chrome, None),
            Platform::MacAppleSilicon
        );
        assert_eq!(
            Platform::detect("Mozilla/5.0 AppleWebKit/537.36 Electron/33", None),
            Platform::Other
        );
    }

    #[test]
    fn forged_token_does_not_add_suspicion_or_store_movement() {
        let e = engine();
        let mut forged = base_report("victim1", Platform::WindowsPc, "forged.token");
        forged.source = "client".into();
        forged.modules = vec![ModuleInfo {
            name: "CheatEngine70.dll".into(),
            ..Default::default()
        }];
        forged.movement = Some(MovementSample {
            pos: [100.0, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let bad = e.evaluate(&forged, NOW_MS);
        assert_eq!(bad.action, "reject");
        assert_eq!(bad.delta, 0);
        assert_eq!(bad.suspicion, 0);
        assert!(
            bad.flagged_modules.is_empty(),
            "unauthenticated module list must be ignored"
        );
        assert!(
            e.suspicion_snapshot().is_empty(),
            "reject must not create player state"
        );
        assert!(
            !e.players.lock().unwrap().contains_key("victim1"),
            "reject must not create player state or store movement"
        );

        let tok = token(&e, "victim1", Platform::WindowsPc);
        let mut clean = base_report("victim1", Platform::WindowsPc, &tok);
        clean.source = "client".into();
        // Deliberately far from the forged position: a stored forged last_move
        // would make this step huge and flag movement.
        clean.movement = Some(MovementSample {
            pos: [400_000.0, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let ok = e.evaluate(&clean, NOW_MS + 1000);
        assert!(ok.allowed, "{:?}", ok.flags);
        assert!(
            ok.flags.is_empty(),
            "forged movement must not become a baseline: {:?}",
            ok.flags
        );
        assert_eq!(ok.suspicion, 0);
    }

    #[test]
    fn non_finite_position_is_not_stored_as_last_move() {
        let e = engine();
        let tok = token(&e, "nanmove", Platform::WindowsPc);
        let mut report = base_report("nanmove", Platform::WindowsPc, &tok);
        report.source = "client".into();
        report.movement = Some(MovementSample {
            pos: [0.0, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let first = e.evaluate(&report, NOW_MS);
        assert!(first.allowed, "{:?}", first.flags);

        report.movement = Some(MovementSample {
            pos: [f64::NAN, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let bad = e.evaluate(&report, NOW_MS + 1000);
        assert!(
            bad.flags.iter().any(|f| f.code == "world_bounds"),
            "{:?}",
            bad.flags
        );
        {
            let players = e.players.lock().unwrap();
            let stored = players
                .get("nanmove")
                .and_then(|s| s.last_move.as_ref())
                .expect("finite baseline kept");
            assert!(stored.pos.iter().all(|c| c.is_finite()));
            assert_eq!(stored.pos, [0.0, 0.0, 0.0]);
        }

        // A later in-bounds position is measured against the last finite sample.
        report.movement = Some(MovementSample {
            pos: [1000.0, 0.0, 0.0],
            dt_ms: 100.0,
            ..Default::default()
        });
        let next = e.evaluate(&report, NOW_MS + 2000);
        assert!(next.allowed, "{:?}", next.flags);
        let players = e.players.lock().unwrap();
        assert_eq!(
            players
                .get("nanmove")
                .and_then(|s| s.last_move.as_ref())
                .map(|m| m.pos),
            Some([1000.0, 0.0, 0.0])
        );
    }

    #[test]
    fn score_decays_over_time() {
        let e = engine();
        let tok = token(&e, "decay1", Platform::WindowsPc);
        let mut report = base_report("decay1", Platform::WindowsPc, &tok);
        report.modules = vec![ModuleInfo {
            name: "CheatEngine70.dll".into(),
            ..Default::default()
        }];
        let v1 = e.evaluate(&report, NOW_MS);
        assert_eq!(v1.suspicion, 200);
        let hour_later = NOW_MS + 60_000 * 3; // 3 minutes -> -18
        report.modules.clear(); // clean heartbeat, only decay applies
        let v2 = e.evaluate(&report, hour_later);
        assert_eq!(v2.delta, 0);
        assert_eq!(v2.suspicion, 182);
        // Decay never goes below zero.
        let day_later = hour_later + 60_000 * 60 * 24;
        let tok2 = e
            .issue_token("decay1", Platform::WindowsPc, day_later / 1000)
            .token;
        report.session_token = tok2;
        let v3 = e.evaluate(&report, day_later);
        assert!(v3.allowed, "{:?}", v3.flags);
        assert_eq!(v3.suspicion, 0);
    }
}
