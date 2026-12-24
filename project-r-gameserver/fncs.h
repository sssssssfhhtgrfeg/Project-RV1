#pragma once

// Evergreen FNCS / Arena competitive runtime support for the game server.
//
// - Dynamic build parser with no maximum chapter/build ceiling.
// - Competitive era inheritance (PreArenaEra / ClassicArenaEra /
//   ModernRankedHabaneroEra) for every future UE5 release.
// - Zero-crash runtime UObject/FProperty reflection for AFortGameModeAthena,
//   AFortPlayerStateAthena and UFortPlaylistAthena: Siphon, 500/500/500
//   material caps, and Storm Surge resolve by property reflection with safe
//   fallbacks so future UE5 updates never crash the server.

#include "ue_reflection.h"

#include <cstdint>
#include <mutex>
#include <string>

namespace ProjectR::Server {

enum class CompetitiveEra {
    PreArenaEra,
    ClassicArenaEra,
    ModernRankedHabaneroEra,
};

const char* CompetitiveEraName(CompetitiveEra era);

struct CompetitiveBuildVersion {
    uint32_t Major = 0;
    uint32_t Minor = 0;
    uint64_t CL = 0;
    bool bCert = false;
    bool bOT = false;
    bool bValid = false;

    CompetitiveEra Era() const;
    uint32_t Chapter() const;
    std::string VersionString() const;
};

/// Parse any `User-Agent` / `BuildVersion`:
/// `++Fortnite+Release-{major}.{minor}-CL-{cl}`, `Cert-*`, `OT*`, `v12.41`,
/// or full game User-Agent strings containing those labels.
CompetitiveBuildVersion ParseCompetitiveBuildVersion(const std::string& raw);

/// Dynamic era inheritance: major < 8 -> PreArenaEra, 8..24 -> ClassicArenaEra,
/// major >= 25 -> ModernRankedHabaneroEra (unbounded).
CompetitiveEra ClassifyCompetitiveEra(uint32_t major);

/// Dynamic chapter mapping (Chapter 1-7 plus automatic future chapters).
uint32_t CompetitiveChapterForMajor(uint32_t major);

bool IsFutureCompetitiveBuild(const CompetitiveBuildVersion& version);

struct CompetitiveRuleSet {
    double ElimSiphonPercent = 25.0;
    int WoodMaterialCap = 500;
    int StoneMaterialCap = 500;
    int MetalMaterialCap = 500;
    bool bStormSurgeEnabled = true;
    double StormSurgeThreshold = 150.0;
    double StormSurgeDamagePerSecond = 10.0;
    std::string BuildVersion = "44.10";
    std::string PlaylistId;
    bool bApplySiphon = true;
    bool bApplyMaterialCaps = true;
    bool bApplyStormSurge = true;
};

struct CompetitiveReflectionStatus {
    bool bResolverInitialized = false;

    bool bGameModeClassResolved = false;
    bool bPlayerStateClassResolved = false;
    bool bPlaylistClassResolved = false;

    std::string GameModeClassName;
    std::string PlayerStateClassName;
    std::string PlaylistClassName;

    bool bGameModeInstance = false;
    bool bPlayerStateInstance = false;
    bool bPlaylistInstance = false;

    bool bSiphonApplied = false;
    bool bWoodCapApplied = false;
    bool bStoneCapApplied = false;
    bool bMetalCapApplied = false;
    bool bMatCapsApplied = false;
    bool bStormSurgeApplied = false;

    bool bFallbackUsed = false;
    std::string FallbackReason;
    std::string LastError;

    CompetitiveBuildVersion Version;
    std::string EraName;
    uint32_t Chapter = 1;

    double ElimSiphonPercent = 0.0;
    int WoodMaterialCap = 0;
    int StoneMaterialCap = 0;
    int MetalMaterialCap = 0;
    bool bStormSurgeEnabled = false;
    double StormSurgeThreshold = 0.0;
};

class CompetitiveReflection {
public:
    static CompetitiveReflection& Instance();

    /// Resolve class objects purely through runtime reflection (safe when the
    /// engine is not present; all unresolved fields stay null/false).
    void Resolve();

    /// Parse the build version and resolve classes.
    bool ResolveForBuild(const std::string& build_version);

    /// Apply Siphon, 500/500/500 mat caps, and Storm Surge through
    /// UObject/FProperty reflection. Never crashes: every missing class,
    /// instance or property becomes a safe fallback. Returns true when at
    /// least one live engine property was written.
    bool ApplyRules(const CompetitiveRuleSet& rules);

    /// Convenience: apply with an explicit build version.
    bool ApplyRulesForBuild(const std::string& build_version, const CompetitiveRuleSet& rules);

    CompetitiveReflectionStatus Snapshot() const;
    std::string StatusJson() const;

    void ResetForTests();

private:
    CompetitiveReflection() = default;

    mutable std::mutex Mutex_;
    CompetitiveBuildVersion Version_{};
    CompetitiveReflectionStatus LastStatus_{};
};

/// Apply competitive rules for a build version through the singleton.
bool ApplyCompetitiveRulesToGame(const std::string& build_version,
                                 const CompetitiveRuleSet& rules);

/// JSON snapshot of the last competitive reflection pass.
std::string CompetitiveReflectionJson();

} // namespace ProjectR::Server
