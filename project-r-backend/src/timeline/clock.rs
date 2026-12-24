//! Online multiplayer timeline clock: one season advances every 365 days from
//! `storage.epoch_start_timestamp`, with an explicit admin override.

use crate::timeline::eras::{EraEntry, EraVersionTable};
use chrono::{DateTime, Utc};
use project_r_shared::ProjectRConfig;
use serde::{Deserialize, Serialize};

pub const SECONDS_PER_ONLINE_SEASON: u64 = 365 * 24 * 60 * 60;
/// Prefix carried by session tokens issued while running in offline mode.
pub const OFFLINE_TOKEN_PREFIX: &str = "projectr_offline_token_";

/// Storage-mode token boundary: offline tokens are never accepted by online
/// multiplayer endpoints.
pub fn check_token_storage_mode(
    token: &str,
    mode: project_r_shared::StorageMode,
) -> Result<(), &'static str> {
    if mode == project_r_shared::StorageMode::OnlineMultiplayer
        && (token.starts_with(OFFLINE_TOKEN_PREFIX) || token.starts_with("offline_"))
    {
        return Err("OFFLINE_MODE_TOKEN_REJECTED");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineOverride {
    pub era_id: String,
    pub final_version: String,
    pub overridden_at: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineClockSnapshot {
    pub mode: String,
    pub epoch_start_timestamp: i64,
    pub start_era: String,
    pub seasons_elapsed: u64,
    pub active_era: EraEntry,
    pub active_server_era: String,
    pub next_advance_utc: String,
    pub override_active: bool,
}

#[derive(Debug, Clone)]
pub struct OnlineEraClock {
    pub epoch_start_timestamp: i64,
    pub start_era: String,
    pub override_era: Option<EraEntry>,
}

impl OnlineEraClock {
    pub fn from_config(config: &ProjectRConfig) -> Self {
        Self {
            epoch_start_timestamp: config.storage.epoch_start_timestamp,
            start_era: if config.storage.online_start_era.trim().is_empty() {
                "InfiniteS1".to_string()
            } else {
                config.storage.online_start_era.trim().to_string()
            },
            override_era: None,
        }
    }

    pub fn with_override(mut self, era: Option<EraEntry>) -> Self {
        self.override_era = era;
        self
    }

    /// Whole 365-day seasons elapsed at `now`. Before the epoch this is 0.
    pub fn seasons_elapsed_at(&self, now: DateTime<Utc>) -> u64 {
        let elapsed = now.timestamp().saturating_sub(self.epoch_start_timestamp);
        if elapsed <= 0 {
            0
        } else {
            (elapsed as u64) / SECONDS_PER_ONLINE_SEASON
        }
    }

    pub fn active_era_at(&self, now: DateTime<Utc>) -> EraEntry {
        if let Some(entry) = &self.override_era {
            return entry.clone();
        }
        let table = EraVersionTable::canonical();
        table.online_era_for_index(&self.start_era, self.seasons_elapsed_at(now))
    }

    /// Unix timestamp of the next 365-day season advance (or override expiry
    /// boundary, which remains based on the epoch).
    pub fn next_advance_timestamp(&self, now: DateTime<Utc>) -> i64 {
        let elapsed_days = (self.seasons_elapsed_at(now) + 1) as i64;
        self.epoch_start_timestamp
            .saturating_add(elapsed_days.saturating_mul(SECONDS_PER_ONLINE_SEASON as i64))
    }

    pub fn next_advance_utc(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(self.next_advance_timestamp(now), 0).unwrap_or(now)
    }

    pub fn snapshot(&self, now: DateTime<Utc>) -> OnlineClockSnapshot {
        let active = self.active_era_at(now);
        OnlineClockSnapshot {
            mode: if self.override_era.is_some() {
                "manual_override".to_string()
            } else {
                "annual_365d".to_string()
            },
            epoch_start_timestamp: self.epoch_start_timestamp,
            start_era: self.start_era.clone(),
            seasons_elapsed: self.seasons_elapsed_at(now),
            active_server_era: active.id.clone(),
            active_era: active,
            next_advance_utc: self.next_advance_utc(now).to_rfc3339(),
            override_active: self.override_era.is_some(),
        }
    }
}

impl Default for OnlineEraClock {
    fn default() -> Self {
        Self {
            epoch_start_timestamp: 1_767_225_600,
            start_era: "InfiniteS1".to_string(),
            override_era: None,
        }
    }
}

/// Offline mode anchors to the player's selected launcher era/build.
pub fn offline_era_for_selected(config: &ProjectRConfig, selected: Option<&str>) -> EraEntry {
    let raw = selected
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(config.project.build_version.trim());
    let table = EraVersionTable::canonical();
    table
        .resolve(raw)
        .unwrap_or_else(|_| EraVersionTable::current_live())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_one_season_every_365_days() {
        let epoch = DateTime::<Utc>::from_timestamp(1_767_225_600, 0).unwrap();
        let clock = OnlineEraClock {
            epoch_start_timestamp: epoch.timestamp(),
            start_era: "Ch1S1".to_string(),
            override_era: None,
        };
        assert_eq!(clock.active_era_at(epoch).id, "Ch1S1");
        let day_364 = epoch + chrono::Duration::days(364);
        assert_eq!(clock.active_era_at(day_364).id, "Ch1S1");
        let day_365 = epoch + chrono::Duration::days(365);
        assert_eq!(clock.active_era_at(day_365).id, "Ch1S2");
        let day_730 = epoch + chrono::Duration::days(730);
        assert_eq!(clock.active_era_at(day_730).id, "Ch1S3");
    }

    #[test]
    fn manual_override_wins() {
        let clock =
            OnlineEraClock::default().with_override(EraVersionTable::canonical().lookup("Ch2S2"));
        let era = clock.active_era_at(Utc::now());
        assert_eq!(era.id, "Ch2S2");
        assert_eq!(era.final_version.as_label(), "v12.61");
    }
}
