//! Community Chapter-Finale timeline.
//!
//! The community runs ONE live chapter finale at a time. Every chapter steps
//! through its final build; Chapter 7+ (`v43.11`, `v44.10+`, and future
//! `v45.00+` builds) is open-ended so new releases never need a timeline
//! migration. Client builds that do not match the live finale are rejected at
//! login and matchmaking with a clear message showing the live build.

use crate::era::{parse_build_version, ParsedBuildVersion};
use serde::{Deserialize, Serialize};

pub const TOTAL_FINALE_PHASES: u32 = 7;

/// One chapter finale in the community timeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChapterFinale {
    pub code: String,
    pub chapter: u32,
    pub phase: u32,
    pub build_version: String,
    pub dll_name: String,
    pub optional_build_version: Option<String>,
    pub optional_dll_name: Option<String>,
    pub label: String,
    pub open_ended: bool,
}

impl ChapterFinale {
    /// Builds accepted while this chapter is live. The optional OG/Remix
    /// build is accepted only when the operator enabled the toggle.
    pub fn allowed_builds(&self, optional_toggle: bool) -> Vec<String> {
        let mut builds = vec![self.build_version.clone()];
        if let Some(optional) = &self.optional_build_version {
            if optional_toggle && !optional.is_empty() {
                builds.push(optional.clone());
            }
        }
        builds
    }

    /// Effective live build label (optional OG/Remix build when toggled).
    pub fn live_build(&self, optional_toggle: bool) -> String {
        if optional_toggle {
            if let Some(optional) = &self.optional_build_version {
                if !optional.is_empty() {
                    return optional.clone();
                }
            }
        }
        self.build_version.clone()
    }

    /// Effective DLL name for the live build.
    pub fn live_dll(&self, optional_toggle: bool) -> String {
        if optional_toggle {
            if let Some(dll) = &self.optional_dll_name {
                if !dll.is_empty() {
                    return dll.clone();
                }
            }
        }
        self.dll_name.clone()
    }

    /// Human-readable gate message used in login/matchmaking rejections.
    pub fn live_message(&self, optional_toggle: bool) -> String {
        format!(
            "Chapter {} Finale is live on v{} ({})",
            self.chapter,
            self.live_build(optional_toggle),
            self.live_dll(optional_toggle)
        )
    }

    /// True when `requested` is accepted by this finale.
    pub fn accepts_build(&self, requested: &str, optional_toggle: bool) -> bool {
        let Some(requested_parsed) = parse_build_version(requested) else {
            return false;
        };
        if requested_parsed.ot || requested_parsed.cert || requested_parsed.major == 0 {
            return false;
        }
        let live = self.live_build(optional_toggle);
        let Some(live_parsed) = parse_build_version(&live) else {
            return false;
        };
        if same_version(&requested_parsed, &live_parsed) {
            return true;
        }
        // Chapter 7+ is open-ended: v44.10+ and every future v45.00+ build
        // (Chapter 8 and later) run on the active CH7+ finale server gate.
        if self.open_ended {
            return is_future_ch7_build(&requested_parsed);
        }
        false
    }

    /// Check a client build against this finale, returning a helpful error on
    /// mismatch. `requested == None` means "use the live build".
    pub fn gate(&self, requested: Option<&str>, optional_toggle: bool) -> Result<String, String> {
        let live = self.live_build(optional_toggle);
        let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(live);
        };
        if self.accepts_build(raw, optional_toggle) {
            Ok(live)
        } else {
            let accepted = self.allowed_builds(optional_toggle).join(", ");
            Err(format!(
                "{}; client build '{}' is not allowed. Launch v{} with {} (accepted builds: {}).",
                self.live_message(optional_toggle),
                raw.trim(),
                live,
                self.live_dll(optional_toggle),
                accepted
            ))
        }
    }
}

fn same_version(a: &ParsedBuildVersion, b: &ParsedBuildVersion) -> bool {
    a.major == b.major && a.minor == b.minor
}

/// v44.10+ and all future v45.00+ builds (Chapter 8+) inherit the open-ended
/// CH7+ finale gate.
fn is_future_ch7_build(parsed: &ParsedBuildVersion) -> bool {
    parsed.major >= 45 || (parsed.major == 44 && parsed.minor >= 10)
}

/// Ordered Chapter 1 -> Chapter 7+ finale timeline.
pub fn all_chapter_finales() -> Vec<ChapterFinale> {
    vec![
        ChapterFinale {
            code: "CH1".to_string(),
            chapter: 1,
            phase: 1,
            build_version: "10.40".to_string(),
            dll_name: "ProjectR_GS_v10_40.dll".to_string(),
            optional_build_version: None,
            optional_dll_name: None,
            label: "Phase 1: Chapter 1 Finale".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH2".to_string(),
            chapter: 2,
            phase: 2,
            build_version: "18.40".to_string(),
            dll_name: "ProjectR_GS_v18_40.dll".to_string(),
            optional_build_version: None,
            optional_dll_name: None,
            label: "Phase 2: Chapter 2 Finale".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH3".to_string(),
            chapter: 3,
            phase: 3,
            build_version: "22.40".to_string(),
            dll_name: "ProjectR_GS_v22_40.dll".to_string(),
            optional_build_version: None,
            optional_dll_name: None,
            label: "Phase 3: Chapter 3 Finale".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH4".to_string(),
            chapter: 4,
            phase: 4,
            build_version: "26.30".to_string(),
            dll_name: "ProjectR_GS_v26_30.dll".to_string(),
            optional_build_version: Some("27.11".to_string()),
            optional_dll_name: Some("ProjectR_GS_v27_11.dll".to_string()),
            label: "Phase 4: Chapter 4 Finale (optional v27.11 OG)".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH5".to_string(),
            chapter: 5,
            phase: 5,
            build_version: "31.40".to_string(),
            dll_name: "ProjectR_GS_v31_40.dll".to_string(),
            optional_build_version: Some("32.11".to_string()),
            optional_dll_name: Some("ProjectR_GS_v32_11.dll".to_string()),
            label: "Phase 5: Chapter 5 Finale (optional v32.11 Remix)".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH6".to_string(),
            chapter: 6,
            phase: 6,
            build_version: "37.50".to_string(),
            dll_name: "ProjectR_GS_v37_50.dll".to_string(),
            optional_build_version: None,
            optional_dll_name: None,
            label: "Phase 6: Chapter 6 Finale".to_string(),
            open_ended: false,
        },
        ChapterFinale {
            code: "CH7+".to_string(),
            chapter: 7,
            phase: 7,
            build_version: "43.11".to_string(),
            dll_name: "ProjectR_GS_v43_11.dll".to_string(),
            optional_build_version: Some("44.10".to_string()),
            optional_dll_name: Some("ProjectR_GS_v43_11.dll".to_string()),
            label: "Phase 7: Chapter 7+ Finale (v43.11 / v44.10+ / v45.00+ open-ended)".to_string(),
            open_ended: true,
        },
    ]
}

pub fn first_finale() -> ChapterFinale {
    all_chapter_finales()
        .into_iter()
        .next()
        .expect("timeline always has Chapter 1")
}

pub fn finale_by_code(code: &str) -> Option<ChapterFinale> {
    let normalized = code.trim().to_ascii_uppercase().replace(' ', "");
    all_chapter_finales().into_iter().find(|finale| {
        finale.code.eq_ignore_ascii_case(&normalized)
            || normalized == format!("CHAPTER{}", finale.chapter)
            || (finale.open_ended
                && (normalized == "CH7" || normalized == "CH7+" || normalized == "CHAPTER7+"))
    })
}

/// Map a chapter number to its finale. Chapter 7 and every later chapter share
/// the open-ended CH7+ finale.
pub fn finale_for_chapter(chapter: u32) -> ChapterFinale {
    let chapter = chapter.max(1);
    if chapter >= 7 {
        return finale_by_code("CH7+").expect("CH7+ exists");
    }
    all_chapter_finales()
        .into_iter()
        .find(|f| f.chapter == chapter)
        .unwrap_or_else(first_finale)
}

/// Find the finale that serves a build (including optional OG/Remix builds and
/// open-ended future builds).
pub fn finale_for_build(build: &str) -> Option<ChapterFinale> {
    let parsed = parse_build_version(build)?;
    if parsed.ot || parsed.cert || parsed.major == 0 {
        return None;
    }
    for finale in all_chapter_finales() {
        let optional_match = finale
            .optional_build_version
            .as_deref()
            .and_then(parse_build_version)
            .map(|opt| same_version(&parsed, &opt))
            .unwrap_or(false);
        let base_match = parse_build_version(&finale.build_version)
            .map(|base| same_version(&parsed, &base))
            .unwrap_or(false);
        if optional_match || base_match {
            return Some(finale);
        }
        if finale.open_ended && is_future_ch7_build(&parsed) {
            return Some(finale);
        }
    }
    None
}

/// Build version label -> DLL for the active chapter timeline.
pub fn dll_name_for_build(build: &str) -> Option<String> {
    finale_for_build(build).map(|finale| {
        let parsed = parse_build_version(build);
        let optional_match = parsed
            .as_ref()
            .zip(
                finale
                    .optional_build_version
                    .as_deref()
                    .and_then(parse_build_version),
            )
            .map(|(a, b)| same_version(a, &b))
            .unwrap_or(false);
        if optional_match {
            finale
                .optional_dll_name
                .clone()
                .unwrap_or_else(|| finale.dll_name.clone())
        } else {
            finale.dll_name.clone()
        }
    })
}

/// Next finale in the community progression. Chapter 7+ is open-ended and
/// stays live (with an incremented archive sequence and soft seasonal reset)
/// until an operator selects another chapter explicitly.
pub fn next_chapter_code(current_code: &str) -> String {
    let Some(current) = finale_by_code(current_code) else {
        return first_finale().code;
    };
    match current.code.as_str() {
        "CH1" => "CH2".to_string(),
        "CH2" => "CH3".to_string(),
        "CH3" => "CH4".to_string(),
        "CH4" => "CH5".to_string(),
        "CH5" => "CH6".to_string(),
        "CH6" => "CH7+".to_string(),
        "CH7+" => "CH7+".to_string(),
        _ => first_finale().code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_has_exact_final_builds_and_dlls() {
        let all = all_chapter_finales();
        assert_eq!(all.len(), 7);
        let expected = [
            ("CH1", 1, "10.40", "ProjectR_GS_v10_40.dll"),
            ("CH2", 2, "18.40", "ProjectR_GS_v18_40.dll"),
            ("CH3", 3, "22.40", "ProjectR_GS_v22_40.dll"),
            ("CH4", 4, "26.30", "ProjectR_GS_v26_30.dll"),
            ("CH5", 5, "31.40", "ProjectR_GS_v31_40.dll"),
            ("CH6", 6, "37.50", "ProjectR_GS_v37_50.dll"),
            ("CH7+", 7, "43.11", "ProjectR_GS_v43_11.dll"),
        ];
        for (finale, (code, chapter, build, dll)) in all.iter().zip(expected) {
            assert_eq!(finale.code, code);
            assert_eq!(finale.chapter, chapter);
            assert_eq!(finale.build_version, build);
            assert_eq!(finale.dll_name, dll);
            assert_eq!(finale.phase, chapter);
        }
        assert_eq!(all[0], first_finale());
        assert_eq!(all[3].optional_build_version.as_deref(), Some("27.11"));
        assert_eq!(all[4].optional_build_version.as_deref(), Some("32.11"));
        assert!(all[6].open_ended);
    }

    #[test]
    fn gate_locks_one_live_chapter_and_shows_live_build() {
        let ch1 = finale_by_code("CH1").unwrap();
        assert!(ch1.accepts_build("10.40", false));
        assert!(ch1.accepts_build("++Fortnite+Release-10.40-CL-123", false));
        assert!(!ch1.accepts_build("18.40", false));
        let err = ch1.gate(Some("44.10"), false).unwrap_err();
        assert!(err.contains("v10.40"), "{err}");
        assert!(err.contains("ProjectR_GS_v10_40.dll"), "{err}");
        assert!(err.contains("44.10"), "{err}");
        assert_eq!(ch1.gate(None, false).unwrap(), "10.40");
    }

    #[test]
    fn optional_og_and_remix_builds_only_work_when_toggled() {
        let ch4 = finale_by_code("CH4").unwrap();
        assert!(ch4.accepts_build("26.30", false));
        assert!(!ch4.accepts_build("27.11", false));
        assert!(ch4.accepts_build("27.11", true));
        assert_eq!(ch4.live_build(true), "27.11");
        assert_eq!(ch4.live_dll(true), "ProjectR_GS_v27_11.dll");
        assert!(ch4.gate(Some("26.30"), true).is_err());

        let ch5 = finale_by_code("CH5").unwrap();
        assert!(ch5.accepts_build("31.40", false));
        assert!(!ch5.accepts_build("32.11", false));
        assert!(ch5.accepts_build("32.11", true));
        assert_eq!(ch5.live_dll(true), "ProjectR_GS_v32_11.dll");
    }

    #[test]
    fn chapter7_plus_accepts_v44_and_future_v45_without_ceiling() {
        let ch7 = finale_by_code("CH7+").unwrap();
        for build in [
            "43.11",
            "44.10",
            "++Fortnite+Release-44.10-CL-1",
            "45.00",
            "45.10",
            "52.11",
            "99.99",
        ] {
            assert!(ch7.accepts_build(build, false), "build {build} must pass");
        }
        assert!(!ch7.accepts_build("44.00", false));
        assert!(!ch7.accepts_build("40.00", false));
        assert!(!ch7.accepts_build("OT7", false));
        assert_eq!(finale_for_build("45.00").unwrap().code, "CH7+");
        assert_eq!(finale_for_build("44.10").unwrap().code, "CH7+");
        assert_eq!(finale_for_build("27.11").unwrap().code, "CH4");
        assert_eq!(
            dll_name_for_build("45.00").as_deref(),
            Some("ProjectR_GS_v43_11.dll")
        );
    }

    #[test]
    fn next_chapter_walks_the_phases_and_ch7_stays_open_ended() {
        assert_eq!(next_chapter_code("CH1"), "CH2");
        assert_eq!(next_chapter_code("CH4"), "CH5");
        assert_eq!(next_chapter_code("CH6"), "CH7+");
        assert_eq!(next_chapter_code("CH7+"), "CH7+");
        assert_eq!(finale_for_chapter(8).code, "CH7+");
        assert_eq!(finale_by_code("chapter 3").unwrap().code, "CH3");
    }
}
