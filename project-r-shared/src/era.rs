//! Dynamic, future-proof Fortnite build/version and competitive-era parser.
//!
//! This module has no maximum chapter or build-version ceiling. Any numeric
//! release (`++Fortnite+Release-{major}.{minor}-CL-{cl}`), legacy `Cert-*`
//! label, or `OT*` online-test label parses to `(major, minor, cl)`.
//!
//! Competitive eras are inherited purely by major version:
//! - `major < 8` -> [`CompetitiveEra::PreArenaEra`]
//! - `8 <= major <= 24` -> [`CompetitiveEra::ClassicArenaEra`]
//! - `major >= 25` -> [`CompetitiveEra::ModernRankedHabaneroEra`]
//!
//! Future builds (`v45.00+`, Chapter 8+, and all later releases) therefore
//! classify automatically without code changes.

use serde::{Deserialize, Serialize};

/// Competitive rules era derived from the parsed build major version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CompetitiveEra {
    /// Pre-Arena era (OT/Cert and Chapter 1 builds before v8).
    PreArenaEra,
    /// Classic Arena era (v8 through v24; Chapter 2 through Chapter 4 start).
    ClassicArenaEra,
    /// Modern Ranked / Habanero era (v25+; Chapter 4+ through all future builds).
    ModernRankedHabaneroEra,
}

impl CompetitiveEra {
    /// Inherit the era for any build major, including unknown future majors.
    pub fn from_major(major: u32) -> Self {
        if major < 8 {
            Self::PreArenaEra
        } else if major <= 24 {
            Self::ClassicArenaEra
        } else {
            Self::ModernRankedHabaneroEra
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PreArenaEra => "PreArenaEra",
            Self::ClassicArenaEra => "ClassicArenaEra",
            Self::ModernRankedHabaneroEra => "ModernRankedHabaneroEra",
        }
    }

    pub fn uses_arena(self) -> bool {
        matches!(self, Self::ClassicArenaEra | Self::ModernRankedHabaneroEra)
    }

    pub fn uses_ranked(self) -> bool {
        matches!(self, Self::ModernRankedHabaneroEra)
    }

    pub fn uses_habanero(self) -> bool {
        matches!(self, Self::ModernRankedHabaneroEra)
    }
}

impl std::fmt::Display for CompetitiveEra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fully parsed build identity, including the changelist when present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParsedBuildVersion {
    pub major: u32,
    pub minor: u32,
    pub cl: u64,
    /// True when the source was a legacy `Cert-*` label.
    #[serde(default)]
    pub cert: bool,
    /// True when the source was an `OT*` online-test label.
    #[serde(default)]
    pub ot: bool,
}

impl ParsedBuildVersion {
    pub fn parse(raw: &str) -> Option<Self> {
        parse_build_version(raw)
    }

    pub fn as_tuple(&self) -> (u32, u32, u64) {
        (self.major, self.minor, self.cl)
    }

    pub fn era(&self) -> CompetitiveEra {
        CompetitiveEra::from_major(self.major)
    }

    pub fn chapter(&self) -> u32 {
        chapter_for_major(self.major)
    }

    pub fn is_future_build(&self) -> bool {
        self.major > 44
    }

    /// Human-readable version label (`OT6`, `12.41`, or `45.00`).
    pub fn version_string(&self) -> String {
        if self.ot {
            format!("OT{}", self.minor)
        } else {
            format!("{}.{:02}", self.major, self.minor)
        }
    }
}

impl std::fmt::Display for ParsedBuildVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.version_string())
    }
}

/// Extract the first `CL-<digits>` / `-CL-<digits>` changelist number.
fn parse_changelist(raw: &str) -> Option<u64> {
    let lower = raw.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'c' && bytes[i + 1] == b'l' && bytes[i + 2] == b'-' {
            // Do not match inside an unrelated word such as "class-".
            let boundary = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                || matches!(bytes[i - 1], b'-' | b'_' | b'+' | b'/' | b' ');
            if boundary {
                let mut j = i + 3;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start {
                    return lower[start..j].parse::<u64>().ok();
                }
            }
        }
        i += 1;
    }
    None
}

/// Parse an `OT*` label (for example `OT1`, `OT6`, `++Fortnite+Release-OT6-CL-1`).
fn parse_ot(raw: &str) -> Option<(u32, u64)> {
    let lower = raw.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'o' && bytes[i + 1] == b't' && bytes[i + 2].is_ascii_digit() {
            let boundary = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                || matches!(bytes[i - 1], b'-' | b'_' | b'+' | b'/' | b' ' | b'.');
            if boundary {
                let mut j = i + 2;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if let Ok(n) = lower[i + 2..j].parse::<u32>() {
                    if n > 0 {
                        return Some((n, parse_changelist(raw).unwrap_or(0)));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Extract a numeric `major.minor` pair anywhere in a build label or UA.
fn parse_numeric(raw: &str) -> Option<(u32, u32)> {
    let lower = raw.to_ascii_lowercase();
    // Prefer the segment following `release-` so a UA with other numbers
    // (engine/platform versions) still resolves the Fortnite release version.
    let candidates: Vec<&str> = if let Some(pos) = lower.find("release-") {
        vec![&lower[pos + "release-".len()..], lower.as_str()]
    } else {
        vec![lower.as_str()]
    };
    for candidate in candidates {
        let bytes = candidate.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            // A version number must start at a version boundary, optionally
            // prefixed by `v`, and must contain a dot followed by digits.
            if bytes[i].is_ascii_digit() {
                let boundary = i == 0
                    || !bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'v' | b'-' | b'_' | b'+' | b'/' | b' ' | b'(');
                if boundary {
                    let start = i;
                    let mut j = i;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'.' {
                        let major: u32 = candidate[start..j].parse().ok()?;
                        let mut k = j + 1;
                        let minor_start = k;
                        while k < bytes.len() && bytes[k].is_ascii_digit() {
                            k += 1;
                        }
                        if k > minor_start {
                            let minor: u32 = candidate[minor_start..k].parse().ok()?;
                            return Some((major, minor));
                        }
                    }
                }
            }
            i += 1;
        }
        // Bare integer release labels such as `Release-44` or `v44` are valid
        // as major.0 only when they are the whole trimmed token after labels.
        if let Some(rest) = candidate
            .trim()
            .strip_prefix("v")
            .or_else(|| candidate.trim().strip_prefix('v'))
        {
            let token: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !token.is_empty()
                && rest[token.len()..].chars().all(|c| {
                    c.is_ascii_whitespace()
                        || matches!(c, '-' | '+' | '(' | ')' | ';' | ',')
                })
            {
                if let Ok(major) = token.parse::<u32>() {
                    return Some((major, 0));
                }
            }
        }
    }
    None
}

/// Parse any Fortnite build or User-Agent string into `(major, minor, cl)`.
///
/// Supported forms include:
/// - `12.41`, `v12.41`, `++Fortnite+Release-44.10-CL-41993247`
/// - `++Fortnite+Release-45.00-CL-...` and any future major/minor
/// - `Cert-CL-3532353`, `++Fortnite+Release-Cert-CL-3532353`
/// - `OT1`, `OT6`, `++Fortnite+Release-OT6-CL-123`
/// - full game User-Agent strings containing any of the above
pub fn parse_build_version(raw: &str) -> Option<ParsedBuildVersion> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let cl = parse_changelist(trimmed).unwrap_or(0);

    // Legacy Cert builds represent the earliest pre-release era.
    if lower.starts_with("cert")
        || lower.contains("release-cert")
        || lower.contains("-cert-")
        || lower.contains("+cert-")
    {
        return Some(ParsedBuildVersion {
            major: 0,
            minor: 1,
            cl,
            cert: true,
            ot: false,
        });
    }

    if let Some((ot_num, ot_cl)) = parse_ot(trimmed) {
        return Some(ParsedBuildVersion {
            major: 0,
            minor: ot_num,
            cl: if cl != 0 { cl } else { ot_cl },
            cert: false,
            ot: true,
        });
    }

    if let Some((major, minor)) = parse_numeric(trimmed) {
        return Some(ParsedBuildVersion {
            major,
            minor,
            cl,
            cert: false,
            ot: false,
        });
    }

    None
}

/// Alias kept for callers that use the shorter name.
pub fn parse_version(raw: &str) -> Option<ParsedBuildVersion> {
    parse_build_version(raw)
}

/// Classify any major version into its competitive era. No upper bound.
pub fn classify_era(major: u32) -> CompetitiveEra {
    CompetitiveEra::from_major(major)
}

/// Alias for callers that name the function after the build input.
pub fn era_from_major(major: u32) -> CompetitiveEra {
    CompetitiveEra::from_major(major)
}

/// Parse a build label and return its competitive era.
pub fn era_for_build(raw: &str) -> Option<CompetitiveEra> {
    parse_build_version(raw).map(|v| v.era())
}

/// Parse a build label and return `(major, minor, cl)`.
pub fn parse_version_tuple(raw: &str) -> Option<(u32, u32, u64)> {
    parse_build_version(raw).map(|v| v.as_tuple())
}

/// Map any build major to its Fortnite chapter. Future chapters beyond
/// Chapter 7 continue automatically: v45.00+ is Chapter 8, then each
/// six-major block advances one chapter. No maximum chapter exists.
///
/// Boundaries match the repository's release table:
/// - Chapter 1: OT/Cert through v10.x
/// - Chapter 2: v11.00 - v18.x
/// - Chapter 3: v19.00 - v22.x
/// - Chapter 4: v23.00 - v26.x
/// - Chapter 5: v27.00 - v32.x (includes v31.40 and v32.10 remix)
/// - Chapter 6: v33.00 - v39.x
/// - Chapter 7: v40.00 - v44.x (Fortnite Infinite v44.10+)
/// - Chapter 8+: v45.00+ (`8 + (major - 45) / 6`)
pub fn chapter_for_major(major: u32) -> u32 {
    match major {
        0..=10 => 1,
        11..=18 => 2,
        19..=22 => 3,
        23..=26 => 4,
        27..=32 => 5,
        33..=39 => 6,
        40..=44 => 7,
        _ => 8 + (major - 45) / 6,
    }
}

/// Chapter for a full build label (minor included for clarity; thresholds are
/// by major version so future seasons inherit the correct chapter).
pub fn chapter_for_build(raw: &str) -> Option<u32> {
    parse_build_version(raw).map(|v| chapter_for_major(v.major))
}

/// Chapter for explicit `(major, minor)` components.
pub fn chapter_for_components(major: u32, _minor: u32) -> u32 {
    chapter_for_major(major)
}

/// True when the chapter is a valid 1-based chapter track; unbounded.
pub fn is_valid_chapter(chapter: u32) -> bool {
    chapter >= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_build_formats_with_changelist() {
        assert_eq!(
            parse_version_tuple("++Fortnite+Release-12.41-CL-123456"),
            Some((12, 41, 123_456))
        );
        assert_eq!(
            parse_version_tuple("++Fortnite+Release-44.10-CL-41993247"),
            Some((44, 10, 41_993_247))
        );
        assert_eq!(
            parse_version_tuple("v31.40"),
            Some((31, 40, 0))
        );
        assert_eq!(
            parse_version_tuple("Cert-CL-3532353"),
            Some((0, 1, 3_532_353))
        );
        assert_eq!(
            parse_version_tuple("++Fortnite+Release-Cert-CL-3532353"),
            Some((0, 1, 3_532_353))
        );
        assert_eq!(parse_version_tuple("OT1"), Some((0, 1, 0)));
        assert_eq!(
            parse_version_tuple("Fortnite/++Fortnite+Release-OT6-CL-999 Windows/10"),
            Some((0, 6, 999))
        );
        let ua = "Fortnite/++Fortnite+Release-45.00-CL-12345678 Windows/10.0";
        assert_eq!(parse_version_tuple(ua), Some((45, 0, 12_345_678)));
        assert!(parse_build_version("not a version").is_none());
        assert!(parse_build_version("").is_none());
    }

    #[test]
    fn future_builds_parse_without_any_ceiling() {
        let v = parse_build_version("++Fortnite+Release-87.30-CL-777777").unwrap();
        assert_eq!(v.as_tuple(), (87, 30, 777_777));
        assert_eq!(v.era(), CompetitiveEra::ModernRankedHabaneroEra);
        assert!(v.is_future_build());
        assert_eq!(chapter_for_major(45), 8);
        assert_eq!(chapter_for_major(50), 8);
        assert_eq!(chapter_for_major(51), 9);
        assert_eq!(chapter_for_major(99), 17);
    }

    #[test]
    fn era_inheritance_boundaries_match_requirements() {
        assert_eq!(classify_era(0), CompetitiveEra::PreArenaEra);
        assert_eq!(classify_era(7), CompetitiveEra::PreArenaEra);
        assert_eq!(classify_era(8), CompetitiveEra::ClassicArenaEra);
        assert_eq!(classify_era(12), CompetitiveEra::ClassicArenaEra);
        assert_eq!(classify_era(24), CompetitiveEra::ClassicArenaEra);
        assert_eq!(classify_era(25), CompetitiveEra::ModernRankedHabaneroEra);
        assert_eq!(classify_era(44), CompetitiveEra::ModernRankedHabaneroEra);
        assert_eq!(classify_era(45), CompetitiveEra::ModernRankedHabaneroEra);
        assert_eq!(classify_era(1000), CompetitiveEra::ModernRankedHabaneroEra);
    }

    #[test]
    fn chapter_mapping_covers_all_eras_and_future() {
        assert_eq!(chapter_for_build("OT1"), Some(1));
        assert_eq!(chapter_for_build("12.41"), Some(2));
        assert_eq!(chapter_for_build("19.00"), Some(3));
        assert_eq!(chapter_for_build("23.00"), Some(4));
        assert_eq!(chapter_for_build("27.00"), Some(5));
        assert_eq!(chapter_for_build("31.40"), Some(5));
        assert_eq!(chapter_for_build("33.00"), Some(6));
        assert_eq!(chapter_for_build("40.00"), Some(7));
        assert_eq!(chapter_for_build("44.10"), Some(7));
        assert_eq!(chapter_for_build("45.00"), Some(8));
        assert_eq!(chapter_for_build("60.00"), Some(10));
        assert!(is_valid_chapter(999));
    }
}
