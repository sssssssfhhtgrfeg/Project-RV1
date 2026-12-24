//! Canonical final-update era table: OT1–OT11/Cert, every Chapter 1–7 season,
//! Fortnite Infinite (v44.10) and dynamically parsed future builds (v45.00+).
//!
//! Every season is anchored to its final released patch so the catalog/shop
//! ceiling includes every weapon, style and live-event asset from that season.

use project_r_shared::era::parse_build_version;
pub use project_r_shared::StorageMode;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Pre-cert ordering sentinel for `Cert-CL-*`: sorts after OT11 (0.11) and
/// before Ch1S1 (1.10).
const CERT_VERSION_MINOR: u32 = 100;

fn parse_version_label(raw: &str) -> Option<Version> {
    let parsed = parse_build_version(raw)?;
    if parsed.cert {
        Some(Version::new(0, CERT_VERSION_MINOR))
    } else {
        Some(Version::new(parsed.major, parsed.minor))
    }
}

/// Numeric Fortnite release version. Ordering is major then minor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        parse_version_label(raw)
    }

    pub const fn key(self) -> u32 {
        self.major.saturating_mul(1000).saturating_add(self.minor)
    }

    pub const fn is_pre_cert(self) -> bool {
        self.major == 0
    }

    pub fn as_label(self) -> String {
        if self.major == 0 {
            format!("OT{}", self.minor)
        } else {
            format!("v{}.{:02}", self.major, self.minor)
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_label())
    }
}

/// Parsed client identity extracted from a User-Agent
/// (`++Fortnite+Release-{major}.{minor}-CL-{cl}`) or an explicit build label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClientBuild {
    pub major: u32,
    pub minor: u32,
    pub cl: u64,
    pub cert: bool,
    pub ot: bool,
}

impl ClientBuild {
    pub fn parse(raw: &str) -> Option<Self> {
        let parsed = parse_build_version(raw)?;
        let (major, minor) = if parsed.cert {
            (0, CERT_VERSION_MINOR)
        } else {
            (parsed.major, parsed.minor)
        };
        Some(Self {
            major,
            minor,
            cl: parsed.cl,
            cert: parsed.cert,
            ot: parsed.ot,
        })
    }

    pub fn version(&self) -> Version {
        Version::new(self.major, self.minor)
    }

    pub fn raw_label(&self) -> String {
        if self.cert {
            if self.cl > 0 {
                format!("Cert-CL-{}", self.cl)
            } else {
                "Cert-CL-3532353".to_string()
            }
        } else if self.ot {
            format!("OT{}", self.minor)
        } else {
            format!("v{}.{:02}", self.major, self.minor)
        }
    }
}

/// Resolved era identity. Future eras keep their parsed major/minor pair.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EraKind {
    PreCert { ot: u32 },
    Cert,
    Seasonal { chapter: u32, season: u32 },
    Infinite,
    Future { major: u32, minor: u32 },
}

/// One row of the canonical final-update table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraEntry {
    /// Canonical id (`OT1`..`OT11`, `Cert`, `Ch1S1`..`Ch7MS1`, `InfiniteS1`,
    /// or `FutureEra(45, 20)`).
    pub id: String,
    pub label: String,
    pub kind: EraKind,
    pub chapter: u32,
    pub season: u32,
    /// Final released patch anchored for this era.
    pub final_version: Version,
    /// Exact human-readable build label (`v1.10`, `Cert-CL-3532353`, ...).
    pub final_build: String,
    pub changelist: Option<u64>,
    /// Dynamic future era inserted at runtime from a client User-Agent.
    #[serde(default)]
    pub dynamic: bool,
}

impl EraEntry {
    pub fn is_pre_cert(&self) -> bool {
        matches!(self.kind, EraKind::PreCert { .. } | EraKind::Cert)
    }

    pub fn is_future(&self) -> bool {
        matches!(self.kind, EraKind::Future { .. })
    }

    /// Items with `introduced_version <= final_version` are eligible under Gate A.
    pub fn allows_version(&self, version: Version) -> bool {
        version <= self.final_version
    }

    /// Gate A key (ceiling) as a normalized string.
    pub fn gate_a_ceiling(&self) -> String {
        self.final_build.clone()
    }

    pub fn future_pair(&self) -> Option<(u32, u32)> {
        match self.kind {
            EraKind::Future { major, minor } => Some((major, minor)),
            _ => None,
        }
    }
}

impl fmt::Display for EraEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id)
    }
}

#[allow(clippy::too_many_arguments)]
fn entry(
    id: &str,
    label: &str,
    kind: EraKind,
    chapter: u32,
    season: u32,
    major: u32,
    minor: u32,
    final_build: &str,
    changelist: Option<u64>,
) -> EraEntry {
    EraEntry {
        id: id.to_string(),
        label: label.to_string(),
        kind,
        chapter,
        season,
        final_version: Version::new(major, minor),
        final_build: final_build.to_string(),
        changelist,
        dynamic: false,
    }
}

fn pre(id: &str, ot: u32) -> EraEntry {
    entry(
        id,
        &format!("Online Test {ot}"),
        EraKind::PreCert { ot },
        0,
        0,
        0,
        ot,
        id,
        None,
    )
}

fn canonical_final_build(major: u32, minor: u32) -> String {
    match (major, minor) {
        (2, 5) => "v2.5.0".to_string(),
        (3, 6) => "v3.6".to_string(),
        (4, 5) => "v4.5".to_string(),
        _ => format!("v{major}.{minor:02}"),
    }
}

fn season(id: &str, label: &str, chapter: u32, season: u32, major: u32, minor: u32) -> EraEntry {
    let v = canonical_final_build(major, minor);
    entry(
        id,
        label,
        EraKind::Seasonal { chapter, season },
        chapter,
        season,
        major,
        minor,
        &v,
        None,
    )
}

/// Canonical final-update table, ordered from oldest to newest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EraVersionTable {
    entries: Vec<EraEntry>,
}

impl EraVersionTable {
    /// Built-in table containing OT1–OT11, Cert, Ch1S1–Ch7MS1 and InfiniteS1.
    pub fn canonical() -> Self {
        let mut entries = Vec::with_capacity(56);
        for ot in 1..=11 {
            entries.push(pre(&format!("OT{ot}"), ot));
        }
        entries.push(entry(
            "Cert",
            "Cert (July 2017 Launch)",
            EraKind::Cert,
            1,
            0,
            1,
            0,
            "Cert-CL-3532353",
            Some(3_532_353),
        ));
        entries.push(season("Ch1S1", "Chapter 1 Season 1", 1, 1, 1, 10));
        entries.push(season("Ch1S2", "Chapter 1 Season 2", 1, 2, 2, 5));
        entries.push(season("Ch1S3", "Chapter 1 Season 3", 1, 3, 3, 6));
        entries.push(season("Ch1S4", "Chapter 1 Season 4", 1, 4, 4, 5));
        entries.push(season("Ch1S5", "Chapter 1 Season 5", 1, 5, 5, 41));
        entries.push(season("Ch1S6", "Chapter 1 Season 6", 1, 6, 6, 31));
        entries.push(season("Ch1S7", "Chapter 1 Season 7", 1, 7, 7, 40));
        entries.push(season("Ch1S8", "Chapter 1 Season 8", 1, 8, 8, 51));
        entries.push(season("Ch1S9", "Chapter 1 Season 9", 1, 9, 9, 41));
        entries.push(season("Ch1SX", "Chapter 1 Season X", 1, 10, 10, 40));
        entries.push(season("Ch2S1", "Chapter 2 Season 1", 2, 1, 11, 50));
        entries.push(season("Ch2S2", "Chapter 2 Season 2", 2, 2, 12, 61));
        entries.push(season("Ch2S3", "Chapter 2 Season 3", 2, 3, 13, 40));
        entries.push(season("Ch2S4", "Chapter 2 Season 4", 2, 4, 14, 60));
        entries.push(season("Ch2S5", "Chapter 2 Season 5", 2, 5, 15, 50));
        entries.push(season("Ch2S6", "Chapter 2 Season 6", 2, 6, 16, 50));
        entries.push(season("Ch2S7", "Chapter 2 Season 7", 2, 7, 17, 50));
        entries.push(season("Ch2S8", "Chapter 2 Season 8", 2, 8, 18, 40));
        entries.push(season("Ch3S1", "Chapter 3 Season 1", 3, 1, 19, 40));
        entries.push(season("Ch3S2", "Chapter 3 Season 2", 3, 2, 20, 40));
        entries.push(season("Ch3S3", "Chapter 3 Season 3", 3, 3, 21, 51));
        entries.push(season("Ch3S4", "Chapter 3 Season 4", 3, 4, 22, 40));
        entries.push(season("Ch4S1", "Chapter 4 Season 1", 4, 1, 23, 50));
        entries.push(season("Ch4S2", "Chapter 4 Season 2", 4, 2, 24, 40));
        entries.push(season("Ch4S3", "Chapter 4 Season 3", 4, 3, 25, 30));
        entries.push(season("Ch4S4", "Chapter 4 Season 4", 4, 4, 26, 30));
        entries.push(season("Ch4SOG", "Chapter 4 Season OG", 4, 5, 27, 11));
        entries.push(season("Ch5S1", "Chapter 5 Season 1", 5, 1, 28, 30));
        entries.push(season("Ch5S2", "Chapter 5 Season 2", 5, 2, 29, 40));
        entries.push(season("Ch5S3", "Chapter 5 Season 3", 5, 3, 30, 40));
        entries.push(season("Ch5S4", "Chapter 5 Season 4", 5, 4, 31, 40));
        entries.push(season("Ch5Remix", "Chapter 5 Remix", 5, 5, 32, 11));
        entries.push(season("Ch6S1", "Chapter 6 Season 1", 6, 1, 33, 30));
        entries.push(season("Ch6S2", "Chapter 6 Season 2", 6, 2, 34, 40));
        entries.push(season(
            "Ch6MS1",
            "Chapter 6 Mini Season 1 (Galactic Battle)",
            6,
            3,
            35,
            20,
        ));
        entries.push(season("Ch6S3", "Chapter 6 Season 3", 6, 4, 36, 30));
        entries.push(season("Ch6S4", "Chapter 6 Season 4", 6, 5, 37, 50));
        entries.push(season(
            "Ch6MS2",
            "Chapter 6 Mini Season 2 (The Simpsons)",
            6,
            6,
            38,
            11,
        ));
        entries.push(season(
            "Ch7S1",
            "Chapter 7 Season 1 (Pacific Break)",
            7,
            1,
            39,
            51,
        ));
        entries.push(season(
            "Ch7S2",
            "Chapter 7 Season 2 (Showdown)",
            7,
            2,
            40,
            41,
        ));
        entries.push(season(
            "Ch7S3",
            "Chapter 7 Season 3 (Runners)",
            7,
            3,
            41,
            30,
        ));
        entries.push(season(
            "Ch7S4",
            "Chapter 7 Season 4 (Override)",
            7,
            4,
            42,
            40,
        ));
        entries.push(season(
            "Ch7MS1",
            "Chapter 7 Mini Season 1 (Treasure Hunters)",
            7,
            5,
            43,
            11,
        ));
        entries.push(entry(
            "InfiniteS1",
            "Fortnite Infinite Season 1",
            EraKind::Infinite,
            8,
            1,
            44,
            10,
            "v44.10",
            None,
        ));
        entries.push(entry(
            "FutureEra(45, 0)",
            "Future Era 45.00",
            EraKind::Future {
                major: 45,
                minor: 0,
            },
            8,
            2,
            45,
            0,
            "v45.00",
            None,
        ));
        Self { entries }
    }

    pub fn all() -> Self {
        Self::canonical()
    }

    pub fn entries(&self) -> &[EraEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn latest_static(&self) -> &EraEntry {
        self.entries
            .iter()
            .rev()
            .find(|e| !e.is_future())
            .expect("canonical table always has InfiniteS1")
    }

    /// Latest live patch (InfiniteS1, currently `v44.10`).
    pub fn current_live() -> EraEntry {
        Self::canonical()
            .entries
            .into_iter()
            .find(|e| matches!(e.kind, EraKind::Infinite))
            .expect("InfiniteS1 exists")
    }

    fn normalize_id(raw: &str) -> String {
        raw.trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    }

    /// Look up a static era by id (`Ch2S2`, `CH2_S2`, `ch2s2`, `InfiniteS1`,
    /// `Ch6MS1`, ...) or by final build label (`v12.61`, `Cert`).
    pub fn lookup(&self, id: &str) -> Option<EraEntry> {
        let wanted = Self::normalize_id(id);
        if wanted.is_empty() {
            return None;
        }
        if let Some(found) = self
            .entries
            .iter()
            .find(|e| Self::normalize_id(&e.id) == wanted)
        {
            return Some(found.clone());
        }
        // Match aliases such as "Ch1S10" -> Ch1SX.
        if wanted == "ch1s10" {
            if let Some(found) = self.entries.iter().find(|e| e.id == "Ch1SX") {
                return Some(found.clone());
            }
        }
        // Match exact build labels.
        let wanted_lower = id.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .find(|e| {
                e.final_build.to_ascii_lowercase() == wanted_lower
                    || e.final_build.trim_start_matches('v').to_ascii_lowercase()
                        == wanted_lower.trim_start_matches('v')
            })
            .cloned()
    }

    pub fn get(&self, id: &str) -> Option<EraEntry> {
        self.lookup(id)
    }

    fn first_entry_at_or_after(&self, version: Version) -> Option<EraEntry> {
        self.entries
            .iter()
            .find(|e| {
                !e.is_future() && e.final_version >= version && !matches!(e.kind, EraKind::Infinite)
            })
            .cloned()
    }

    /// Map an item's `introduced_version` to the final-update era bucket. An
    /// item introduced in `v12.41` lands in `Ch2S2` (ceiling `v12.61`).
    pub fn bucket_for_version(&self, version: Version) -> EraEntry {
        if version.major >= 45 {
            return Self::future_era(version.major, version.minor);
        }
        if version.major == 44 {
            let mut infinite = Self::current_live();
            if version > infinite.final_version {
                infinite.final_version = version;
                infinite.final_build = format!("v{}.{:02}", version.major, version.minor);
            }
            return infinite;
        }
        if let Some(found) = self.first_entry_at_or_after(version) {
            return found;
        }
        // Versions in the gap after Ch7MS1 (43.11) before 44.00 inherit the
        // latest static era, and cannot exceed the next release boundary.
        if version > Version::new(43, 11) && version < Version::new(44, 0) {
            return self.lookup("Ch7MS1").expect("Ch7MS1 in canonical table");
        }
        Self::current_live()
    }

    pub fn bucket_for_version_str(&self, raw: &str) -> Option<EraEntry> {
        let client = ClientBuild::parse(raw)?;
        if client.cert {
            return self.lookup("Cert");
        }
        if client.ot {
            return self.lookup(&format!("OT{}", client.minor));
        }
        Some(self.bucket_for_version(client.version()))
    }

    pub fn era_for_item_version(&self, raw: &str) -> Result<EraEntry, String> {
        self.bucket_for_version_str(raw)
            .ok_or_else(|| format!("Unparseable introduced_version '{raw}'"))
    }

    /// Construct a dynamic era for any unseen future version.
    pub fn future_era(major: u32, minor: u32) -> EraEntry {
        let v = Version::new(major, minor);
        let chapter = 8u32.saturating_add(major.saturating_sub(45));
        let season = 2u32.saturating_add(major.saturating_sub(45));
        EraEntry {
            id: format!("FutureEra({major}, {minor})"),
            label: format!("Future Era {major}.{minor:02}"),
            kind: EraKind::Future { major, minor },
            chapter,
            season,
            final_version: v,
            final_build: format!("v{major}.{minor:02}"),
            changelist: None,
            dynamic: true,
        }
    }

    /// Register an unseen future era in this mutable table. Existing matching
    /// entries are returned unchanged.
    pub fn register_future_era(&mut self, major: u32, minor: u32) -> EraEntry {
        let entry = Self::future_era(major, minor);
        if let Some(existing) = self
            .entries
            .iter()
            .find(|e| e.kind == (EraKind::Future { major, minor }))
        {
            return existing.clone();
        }
        self.entries.push(entry.clone());
        entry
    }

    /// Resolve and persist a dynamic future era slot when unseen.
    pub fn resolve_and_register(&mut self, raw: &str) -> Result<EraEntry, String> {
        let resolved = self.resolve(raw)?;
        if let EraKind::Future { major, minor } = resolved.kind {
            return Ok(self.register_future_era(major, minor));
        }
        Ok(resolved)
    }

    /// Resolve any era id or client build/User-Agent string. Unseen `v45.00+`
    /// builds return a dynamically registered [`EraKind::Future`] era.
    pub fn resolve(&self, raw: &str) -> Result<EraEntry, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Empty era/build version".to_string());
        }
        // First try direct id lookup (covers OT/Cert/season labels).
        if let Some(found) = self.lookup(trimmed) {
            return Ok(found);
        }
        let client = ClientBuild::parse(trimmed)
            .ok_or_else(|| format!("Unsupported era/build version '{raw}'"))?;
        if client.cert {
            return self
                .lookup("Cert")
                .ok_or_else(|| "Cert missing from table".to_string());
        }
        if client.ot {
            return self
                .lookup(&format!("OT{}", client.minor))
                .ok_or_else(|| format!("Unsupported online test OT{}", client.minor));
        }
        let version = client.version();
        if version.major >= 45 {
            return Ok(Self::future_era(version.major, version.minor));
        }
        if version.major == 44 {
            let mut infinite = Self::current_live();
            if version > infinite.final_version {
                infinite.final_version = version;
                infinite.final_build = format!("v{}.{:02}", version.major, version.minor);
                infinite.label = format!(
                    "Fortnite Infinite Season 1 (v{}.{:02})",
                    version.major, version.minor
                );
            }
            return Ok(infinite);
        }
        self.first_entry_at_or_after(version)
            .ok_or_else(|| format!("No era anchors build '{raw}'"))
    }

    pub fn resolve_client_build(&self, raw: &str) -> Result<(ClientBuild, EraEntry), String> {
        let client =
            ClientBuild::parse(raw).ok_or_else(|| format!("Unsupported client build '{raw}'"))?;
        let era = self.resolve(raw)?;
        Ok((client, era))
    }

    pub fn resolve_from_user_agent(
        &self,
        user_agent: &str,
    ) -> Result<(ClientBuild, EraEntry), String> {
        self.resolve_client_build(user_agent)
    }

    pub fn era_for_version(&self, raw: &str) -> Result<EraEntry, String> {
        self.resolve(raw)
    }

    pub fn final_version_for(&self, era_or_build: &str) -> Result<Version, String> {
        self.resolve(era_or_build).map(|e| e.final_version)
    }

    pub fn final_version(&self, era_or_build: &str) -> Result<Version, String> {
        self.final_version_for(era_or_build)
    }

    pub fn for_version(&self, raw: &str) -> Result<EraEntry, String> {
        self.resolve(raw)
    }

    /// The online clock walks the season rows starting at `start_era`, then
    /// synthesizes future eras after InfiniteS1. Index 0 is the start era.
    pub fn online_era_for_index(&self, start_era: &str, index: u64) -> EraEntry {
        let start = self
            .lookup(start_era)
            .unwrap_or_else(|| self.lookup("Ch1S1").expect("Ch1S1 exists"));
        let static_seasons: Vec<&EraEntry> = self
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EraKind::Seasonal { .. } | EraKind::Infinite))
            .collect();
        let start_pos = static_seasons
            .iter()
            .position(|e| e.id == start.id)
            .unwrap_or(0);
        let idx = start_pos.saturating_add(index as usize);
        if let Some(found) = static_seasons.get(idx) {
            return (*found).clone();
        }
        let overflow = (idx - static_seasons.len()) as u32 + 1;
        let infinite = Self::current_live().final_version;
        let major = infinite.major.saturating_add(overflow);
        Self::future_era(major, 0)
    }

    /// Static seasons from Ch1S1 to Ch7MS1 plus InfiniteS1.
    pub fn seasons() -> Vec<EraEntry> {
        Self::canonical()
            .entries
            .into_iter()
            .filter(|e| matches!(e.kind, EraKind::Seasonal { .. } | EraKind::Infinite))
            .collect()
    }

    pub fn season_id_for_index(index: usize) -> Option<String> {
        Self::seasons().get(index).map(|e| e.id.clone())
    }
}

/// Static helper resolving a client build or era id against the canonical table.
pub fn resolve_era(raw: &str) -> Result<EraEntry, String> {
    EraVersionTable::canonical().resolve(raw)
}

/// Dynamic parser for `++Fortnite+Release-{major}.{minor}-CL-{cl}` and newer.
pub fn parse_client_user_agent(user_agent: &str) -> Option<ClientBuild> {
    let parsed = parse_build_version(user_agent)?;
    Some(ClientBuild {
        major: parsed.major,
        minor: parsed.minor,
        cl: parsed.cl,
        cert: parsed.cert,
        ot: parsed.ot,
    })
}

/// Re-export for callers that only need the isolation mode alongside eras.
pub fn storage_mode_is_offline(mode: StorageMode) -> bool {
    matches!(mode, StorageMode::OfflineLocal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_table_contains_every_required_anchor() {
        let table = EraVersionTable::canonical();
        let expected = [
            ("Ch1S1", "1.10"),
            ("Ch1S2", "2.5"),
            ("Ch1S3", "3.6"),
            ("Ch1S4", "4.5"),
            ("Ch1S5", "5.41"),
            ("Ch1S6", "6.31"),
            ("Ch1S7", "7.40"),
            ("Ch1S8", "8.51"),
            ("Ch1S9", "9.41"),
            ("Ch1SX", "10.40"),
            ("Ch2S1", "11.50"),
            ("Ch2S2", "12.61"),
            ("Ch2S3", "13.40"),
            ("Ch2S4", "14.60"),
            ("Ch2S5", "15.50"),
            ("Ch2S6", "16.50"),
            ("Ch2S7", "17.50"),
            ("Ch2S8", "18.40"),
            ("Ch3S1", "19.40"),
            ("Ch3S2", "20.40"),
            ("Ch3S3", "21.51"),
            ("Ch3S4", "22.40"),
            ("Ch4S1", "23.50"),
            ("Ch4S2", "24.40"),
            ("Ch4S3", "25.30"),
            ("Ch4S4", "26.30"),
            ("Ch4SOG", "27.11"),
            ("Ch5S1", "28.30"),
            ("Ch5S2", "29.40"),
            ("Ch5S3", "30.40"),
            ("Ch5S4", "31.40"),
            ("Ch5Remix", "32.11"),
            ("Ch6S1", "33.30"),
            ("Ch6S2", "34.40"),
            ("Ch6MS1", "35.20"),
            ("Ch6S3", "36.30"),
            ("Ch6S4", "37.50"),
            ("Ch6MS2", "38.11"),
            ("Ch7S1", "39.51"),
            ("Ch7S2", "40.41"),
            ("Ch7S3", "41.30"),
            ("Ch7S4", "42.40"),
            ("Ch7MS1", "43.11"),
            ("InfiniteS1", "44.10"),
        ];
        for (id, version) in expected {
            let entry = table.lookup(id).unwrap_or_else(|| panic!("missing {id}"));
            let expected_version = Version::parse(version).expect("expected version parses");
            assert_eq!(entry.final_version, expected_version, "{id}");
            let expected_build = match (id, version) {
                ("Ch1S2", _) => "v2.5.0",
                ("Ch1S3", _) => "v3.6",
                ("Ch1S4", _) => "v4.5",
                _ => "",
            };
            if !expected_build.is_empty() {
                assert_eq!(entry.final_build, expected_build, "{id}");
            }
            assert_eq!(table.resolve(id).unwrap().id, id);
        }
        assert_eq!(table.lookup("Cert").unwrap().final_build, "Cert-CL-3532353");
        for ot in 1..=11 {
            assert!(table.lookup(&format!("OT{ot}")).is_some());
        }
    }

    #[test]
    fn future_versions_resolve_dynamically() {
        let table = EraVersionTable::canonical();
        let ua = "++Fortnite+Release-45.20-CL-1234567 Windows/10";
        let (client, era) = table.resolve_from_user_agent(ua).unwrap();
        assert_eq!(client.version(), Version::new(45, 20));
        assert_eq!(era.final_version, Version::new(45, 20));
        assert!(era.is_future());
        assert_eq!(era.future_pair(), Some((45, 20)));
        // v44.20 extends InfiniteS1 without a code change.
        let (_, inf) = table
            .resolve_from_user_agent("++Fortnite+Release-44.20-CL-99")
            .unwrap();
        assert_eq!(inf.id, "InfiniteS1");
        assert_eq!(inf.final_version, Version::new(44, 20));
    }

    #[test]
    fn item_versions_bucket_to_final_update_era() {
        let table = EraVersionTable::canonical();
        assert_eq!(table.bucket_for_version(Version::new(12, 41)).id, "Ch2S2");
        assert_eq!(table.bucket_for_version(Version::new(1, 8)).id, "Ch1S1");
        assert_eq!(table.bucket_for_version(Version::new(43, 11)).id, "Ch7MS1");
        assert_eq!(
            table.bucket_for_version(Version::new(44, 10)).id,
            "InfiniteS1"
        );
        assert_eq!(
            table.bucket_for_version(Version::new(46, 5)).id,
            "FutureEra(46, 5)"
        );
    }
}
