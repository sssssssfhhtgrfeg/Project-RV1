//! Shared Fortnite `.replay` models, validation and compatibility helpers.
//!
//! Used by the client hook (routing/config), the Rust backend (storage and
//! HTTP Network Replay Streamer endpoints) and the web portal summary API.

use crate::eras::EraCapabilities;
use crate::ProjectRConfig;
use serde::{Deserialize, Serialize};

/// Default maximum number of saved completed replays kept per account.
pub const DEFAULT_MAX_REPLAYS_PER_ACCOUNT: usize = 25;
/// Default per-account replay storage quota (2 GiB).
pub const DEFAULT_MAX_REPLAY_BYTES_PER_ACCOUNT: u64 = 2 * 1024 * 1024 * 1024;
/// Default maximum bytes accepted for one replay upload chunk/file (64 MiB).
pub const DEFAULT_MAX_REPLAY_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Default maximum total bytes accepted for one replay (2 GiB).
pub const DEFAULT_MAX_REPLAY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Default per-account HTTP request budget per minute.
pub const DEFAULT_REPLAY_RATE_LIMIT_PER_MINUTE: u32 = 240;
/// Default directory (relative to the backend working directory).
pub const DEFAULT_REPLAY_DIRECTORY: &str = "data/replays";
/// Default replay HTTP base path.
pub const DEFAULT_REPLAY_BASE_PATH: &str = "/fortnite/api/game/v2/replays";

fn default_true() -> bool {
    true
}

/// `[replays]` section in `ProjectR.toml` (also honored by the launcher).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplaySection {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub record_replays: bool,
    #[serde(default = "default_max_per_account")]
    pub max_per_account: usize,
    #[serde(default = "default_max_bytes_per_account")]
    pub max_bytes_per_account: u64,
    #[serde(default = "default_directory")]
    pub directory: String,
    #[serde(default = "default_rate_limit_per_minute")]
    pub rate_limit_per_minute: u32,
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: u64,
    #[serde(default = "default_max_replay_bytes")]
    pub max_replay_bytes: u64,
}

fn default_max_per_account() -> usize {
    DEFAULT_MAX_REPLAYS_PER_ACCOUNT
}
fn default_max_bytes_per_account() -> u64 {
    DEFAULT_MAX_REPLAY_BYTES_PER_ACCOUNT
}
fn default_directory() -> String {
    DEFAULT_REPLAY_DIRECTORY.to_string()
}
fn default_rate_limit_per_minute() -> u32 {
    DEFAULT_REPLAY_RATE_LIMIT_PER_MINUTE
}
fn default_max_file_bytes() -> u64 {
    DEFAULT_MAX_REPLAY_FILE_BYTES
}
fn default_max_replay_bytes() -> u64 {
    DEFAULT_MAX_REPLAY_BYTES
}

impl Default for ReplaySection {
    fn default() -> Self {
        Self {
            enabled: true,
            record_replays: true,
            max_per_account: DEFAULT_MAX_REPLAYS_PER_ACCOUNT,
            max_bytes_per_account: DEFAULT_MAX_REPLAY_BYTES_PER_ACCOUNT,
            directory: DEFAULT_REPLAY_DIRECTORY.to_string(),
            rate_limit_per_minute: DEFAULT_REPLAY_RATE_LIMIT_PER_MINUTE,
            max_file_bytes: DEFAULT_MAX_REPLAY_FILE_BYTES,
            max_replay_bytes: DEFAULT_MAX_REPLAY_BYTES,
        }
    }
}

fn env_bool(name: &str) -> Option<bool> {
    let raw = std::env::var(name).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// True when replay recording/HTTP streamer routing is enabled by environment,
/// launcher config and the active era (`record_replays` in `eras.toml`).
pub fn recording_enabled(config: &ProjectRConfig) -> bool {
    if let Some(forced) =
        env_bool("PROJECTR_RECORD_REPLAYS").or_else(|| env_bool("PROJECTR_REPLAYS"))
    {
        return forced;
    }
    if !config.replays.enabled || !config.replays.record_replays {
        return false;
    }
    EraCapabilities::for_version(&config.project.build_version).record_replays
}

/// Resolved local replay HTTP base URL without a trailing slash.
pub fn replay_base_url(config: &ProjectRConfig) -> String {
    if let Ok(url) = std::env::var("PROJECTR_REPLAY_BASE_URL") {
        let trimmed = url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!(
        "http://127.0.0.1:{}{}",
        config.network.http_eos_port, DEFAULT_REPLAY_BASE_PATH
    )
}

/// Replay IDs are restricted to ASCII alphanumerics and hyphens (UUIDs are
/// accepted). This rejects every path separator, dot, percent escape and
/// underscore before a replay ID ever reaches the filesystem.
pub fn validate_replay_id(replay_id: &str) -> Result<(), String> {
    if replay_id.is_empty() || replay_id.len() > 128 {
        return Err("replay_id must be 1..=128 characters".to_string());
    }
    if !replay_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("replay_id may only contain ASCII letters, digits and hyphens".to_string());
    }
    Ok(())
}

/// Allowed replay payload filenames: `replay.header`, `replay.data`, or
/// `checkpoint.*`, `stream.*`, `event.*` with traversal-free suffixes.
pub fn validate_replay_filename(filename: &str) -> Result<(), String> {
    if filename.is_empty() || filename.len() > 160 {
        return Err("replay filename must be 1..=160 characters".to_string());
    }
    if filename == "replay.header" || filename == "replay.data" {
        return Ok(());
    }
    let suffix = filename
        .strip_prefix("checkpoint.")
        .or_else(|| filename.strip_prefix("stream."))
        .or_else(|| filename.strip_prefix("event."))
        .ok_or_else(|| {
            "filename must be replay.header or start with checkpoint., stream. or event."
                .to_string()
        })?;
    if suffix.is_empty() || suffix.len() > 120 {
        return Err("replay chunk suffix must be 1..=120 characters".to_string());
    }
    if suffix.starts_with('.') || suffix.contains("..") {
        return Err("replay filename may not contain dot-segments".to_string());
    }
    if !suffix
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
    {
        return Err("replay filename suffix contains invalid characters".to_string());
    }
    Ok(())
}

/// Sanitize one account ID segment used below `data/replays/<account_id>`.
pub fn validate_account_segment(account_id: &str) -> Result<(), String> {
    if account_id.is_empty() || account_id.len() > 128 {
        return Err("account_id must be 1..=128 characters".to_string());
    }
    if account_id == "." || account_id == ".." || account_id.starts_with('.') {
        return Err("account_id may not be a dot-segment".to_string());
    }
    if account_id.contains("..")
        || account_id.contains('/')
        || account_id.contains('\\')
        || account_id.chars().any(|c| c.is_control())
    {
        return Err("account_id contains a path traversal sequence".to_string());
    }
    if !account_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'|' | b'-' | b'+'))
    {
        return Err("account_id contains unsupported characters".to_string());
    }
    Ok(())
}

/// Canonical network family for cross-era checks.
pub fn replay_network_family(version: &str) -> &'static str {
    let normalized = normalize_version(version);
    if let Some(major) = normalized
        .split('.')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
    {
        if major == 0 {
            return "ue4";
        }
        return if major < 19 { "ue4" } else { "ue5" };
    }
    "unknown"
}

fn normalize_version(raw: &str) -> String {
    let mut v = raw.trim().to_ascii_lowercase();
    if let Some(pos) = v.find("release-") {
        v = v[pos + "release-".len()..].to_string();
    }
    let v = v.trim_start_matches('v');
    let cleaned: String = v
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    let cleaned = cleaned.trim_end_matches('.');
    if cleaned == "ot1" || cleaned == "ot" {
        return "12.41".to_string();
    }
    // Normalize "12.4" / "12" to major.minor for alias matching; the parser
    // uses the same major/minor comparison as eras.rs.
    let mut parts = cleaned.split('.');
    let major = parts.next().unwrap_or("");
    if major.is_empty() {
        return cleaned.to_string();
    }
    let minor = parts.next().unwrap_or("0");
    let minor_digits: String = minor.chars().take_while(|c| c.is_ascii_digit()).collect();
    let minor_num: u32 = minor_digits.parse().unwrap_or(0);
    format!("{}.{minor_num}", major.trim_start_matches('0'))
}

/// Compatibility test used by Career -> Replays listing. Exact normalized
/// version match is required; OT1 aliases v12.41. Different UE4/UE5 versions
/// have incompatible network replay headers and are not listed together.
pub fn replay_versions_compatible(requested: &str, stored: &str) -> bool {
    let req = requested.trim();
    let stored = stored.trim();
    if req.is_empty() || stored.is_empty() {
        return true;
    }
    let a = normalize_version(req);
    let b = normalize_version(stored);
    if a == b {
        return true;
    }
    // OT1 / 12.41 aliases on either side.
    let ot_alias = |s: &str| s.eq_ignore_ascii_case("ot1") || s.eq_ignore_ascii_case("ot");
    (ot_alias(req) && b == "12.41") || (ot_alias(stored) && a == "12.41")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplayRecord {
    pub replay_id: String,
    pub account_id: String,
    pub session_id: String,
    pub friendly_name: String,
    pub playlist_name: String,
    pub build_version: String,
    pub changelist: i64,
    pub timestamp_utc: i64,
    pub length_ms: i64,
    pub file_size_bytes: i64,
    pub player_count: i32,
    pub eliminations: i32,
    pub placement: i32,
    pub is_corrupted: bool,
    pub is_complete: bool,
    pub is_pinned: bool,
    pub storage_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplaySummary {
    pub replay_id: String,
    pub account_id: String,
    pub friendly_name: String,
    pub playlist_name: String,
    pub build_version: String,
    pub changelist: i64,
    pub timestamp_utc: i64,
    pub length_ms: i64,
    pub file_size_bytes: i64,
    pub player_count: i32,
    pub bot_count: i32,
    pub eliminations: i32,
    pub placement: i32,
    pub is_corrupted: bool,
    pub is_complete: bool,
    pub is_pinned: bool,
}

impl ReplayRecord {
    pub fn summary(&self) -> ReplaySummary {
        ReplaySummary {
            replay_id: self.replay_id.clone(),
            account_id: self.account_id.clone(),
            friendly_name: self.friendly_name.clone(),
            playlist_name: self.playlist_name.clone(),
            build_version: self.build_version.clone(),
            changelist: self.changelist,
            timestamp_utc: self.timestamp_utc,
            length_ms: self.length_ms,
            file_size_bytes: self.file_size_bytes,
            player_count: self.player_count,
            bot_count: (self.player_count - 1).max(0),
            eliminations: self.eliminations,
            placement: self.placement,
            is_corrupted: self.is_corrupted,
            is_complete: self.is_complete,
            is_pinned: self.is_pinned,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_id_validation_blocks_traversal() {
        assert!(validate_replay_id("3f1e2d4c-5b6a-4788-9a0b-1c2d3e4f5a6b").is_ok());
        assert!(validate_replay_id("Replay123").is_ok());
        for bad in [
            "",
            "../evil",
            "a/b",
            "a\\b",
            "a..b",
            "replay_1",
            "replay%2f",
            ".",
            "..",
        ] {
            assert!(validate_replay_id(bad).is_err(), "accepted {bad:?}");
        }
        assert!(validate_replay_id(&"a".repeat(129)).is_err());
    }

    #[test]
    fn replay_filename_validation_accepts_streams_and_rejects_traversal() {
        for good in [
            "replay.header",
            "replay.data",
            "checkpoint.0",
            "checkpoint.aa-bb",
            "stream.000001",
            "event.elimination",
        ] {
            assert!(validate_replay_filename(good).is_ok(), "rejected {good:?}");
        }
        for bad in [
            "../replay.header",
            "stream../evil",
            "stream.",
            "stream..hidden",
            "stream.a/b",
            "other.file",
            "replay.header/../../x",
            "stream.a\\b",
        ] {
            assert!(validate_replay_filename(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn version_compatibility_aliases_ot1_and_blocks_cross_family() {
        assert!(replay_versions_compatible("OT1", "12.41"));
        assert!(replay_versions_compatible("v12.41", "12.41"));
        assert!(replay_versions_compatible(
            "++Fortnite+Release-44.10",
            "44.10"
        ));
        assert!(replay_versions_compatible("44.10", "44.10"));
        assert!(!replay_versions_compatible("12.41", "44.10"));
        assert_eq!(replay_network_family("12.41"), "ue4");
        assert_eq!(replay_network_family("OT1"), "ue4");
        assert_eq!(replay_network_family("31.40"), "ue5");
        assert_eq!(replay_network_family("44.10"), "ue5");
    }

    #[test]
    fn account_segment_validation_blocks_traversal() {
        assert!(validate_account_segment("acct_123").is_ok());
        assert!(validate_account_segment("Player-One@example.com").is_ok());
        for bad in ["", "..", ".hidden", "a/b", "a\\b", "../x", "a b"] {
            assert!(validate_account_segment(bad).is_err(), "accepted {bad:?}");
        }
    }
}
