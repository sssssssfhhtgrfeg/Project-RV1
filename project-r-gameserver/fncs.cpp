#include "fncs.h"

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <initializer_list>
#include <sstream>
#include <string>
#include <vector>

namespace ProjectR::Server {

using ProjectR::UE::UObject;

namespace {

std::string LowerCopy(std::string value) {
    for (char& c : value) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return value;
}

bool IsBoundary(char c) {
    return !std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '_' || c == '+' ||
           c == '/' || c == ' ' || c == '.';
}

bool ParseUnsigned(const std::string& text, size_t begin, size_t end, uint64_t& out) {
    if (begin >= end || end > text.size()) return false;
    uint64_t value = 0;
    for (size_t i = begin; i < end; ++i) {
        const unsigned char c = static_cast<unsigned char>(text[i]);
        if (!std::isdigit(c)) return false;
        value = value * 10u + static_cast<uint64_t>(c - '0');
    }
    out = value;
    return true;
}

uint64_t ParseChangelist(const std::string& raw) {
    const std::string lower = LowerCopy(raw);
    for (size_t i = 0; i + 2 < lower.size(); ++i) {
        if (lower[i] == 'c' && lower[i + 1] == 'l' && lower[i + 2] == '-') {
            const bool boundary = i == 0 || !std::isalnum(static_cast<unsigned char>(lower[i - 1])) ||
                                  lower[i - 1] == '-' || lower[i - 1] == '_' ||
                                  lower[i - 1] == '+' || lower[i - 1] == '/' || lower[i - 1] == ' ';
            if (!boundary) continue;
            size_t j = i + 3;
            while (j < lower.size() && std::isspace(static_cast<unsigned char>(lower[j]))) ++j;
            const size_t begin = j;
            while (j < lower.size() && std::isdigit(static_cast<unsigned char>(lower[j]))) ++j;
            uint64_t value = 0;
            if (ParseUnsigned(lower, begin, j, value)) return value;
        }
    }
    return 0;
}

bool ParseOTLabel(const std::string& raw, uint32_t& ot_number) {
    const std::string lower = LowerCopy(raw);
    for (size_t i = 0; i + 2 < lower.size(); ++i) {
        if (lower[i] == 'o' && lower[i + 1] == 't' &&
            std::isdigit(static_cast<unsigned char>(lower[i + 2]))) {
            const bool boundary = i == 0 || !std::isalnum(static_cast<unsigned char>(lower[i - 1])) ||
                                  lower[i - 1] == '-' || lower[i - 1] == '_' ||
                                  lower[i - 1] == '+' || lower[i - 1] == '/' || lower[i - 1] == ' ';
            if (!boundary) continue;
            size_t j = i + 2;
            while (j < lower.size() && std::isdigit(static_cast<unsigned char>(lower[j]))) ++j;
            uint64_t value = 0;
            if (ParseUnsigned(lower, i + 2, j, value) && value > 0) {
                ot_number = static_cast<uint32_t>(std::min<uint64_t>(value, 9999u));
                return true;
            }
        }
    }
    return false;
}

bool ParseNumericVersion(const std::string& raw, uint32_t& major, uint32_t& minor) {
    const std::string lower = LowerCopy(raw);
    std::vector<std::string> candidates;
    const size_t release = lower.find("release-");
    if (release != std::string::npos) {
        candidates.push_back(lower.substr(release + 8));
    }
    candidates.push_back(lower);

    for (const std::string& candidate : candidates) {
        for (size_t i = 0; i < candidate.size(); ++i) {
            if (!std::isdigit(static_cast<unsigned char>(candidate[i]))) continue;
            if (i > 0) {
                const char prev = candidate[i - 1];
                if (std::isalnum(static_cast<unsigned char>(prev)) && prev != 'v' && !IsBoundary(prev)) {
                    continue;
                }
                if (std::isalpha(static_cast<unsigned char>(prev)) && prev != 'v') continue;
            }
            size_t j = i;
            while (j < candidate.size() && std::isdigit(static_cast<unsigned char>(candidate[j]))) ++j;
            if (j >= candidate.size() || candidate[j] != '.') continue;
            size_t k = j + 1;
            const size_t minor_begin = k;
            while (k < candidate.size() && std::isdigit(static_cast<unsigned char>(candidate[k]))) ++k;
            uint64_t maj = 0;
            uint64_t min = 0;
            if (k > minor_begin && ParseUnsigned(candidate, i, j, maj) &&
                ParseUnsigned(candidate, minor_begin, k, min)) {
                major = static_cast<uint32_t>(std::min<uint64_t>(maj, 99999u));
                minor = static_cast<uint32_t>(std::min<uint64_t>(min, 99999u));
                return true;
            }
        }
    }
    return false;
}

std::string JsonEscape(const std::string& input) {
    std::string out;
    out.reserve(input.size() + 8);
    for (char c : input) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': break;
            case '\t': out += "\\t"; break;
            default: out += c; break;
        }
    }
    return out;
}

UObject* FindFirstClass(ProjectR::UE::ReflectionResolver& resolver,
                        std::initializer_list<const char*> names,
                        std::string& resolved_name) {
    for (const char* name : names) {
        if (UObject* cls = resolver.FindClass(name)) {
            resolved_name = name;
            return cls;
        }
    }
    resolved_name.clear();
    return nullptr;
}

UObject* FindFirstLiveObject(ProjectR::UE::ReflectionResolver& resolver,
                             std::initializer_list<const char*> class_names,
                             std::initializer_list<const char*> object_paths) {
    for (const char* path : object_paths) {
        if (UObject* obj = resolver.FindObject(path)) return obj;
    }
    for (const char* name : class_names) {
        std::vector<UObject*> objects = resolver.FindObjectsByClass(name, 1);
        if (!objects.empty() && objects[0]) return objects[0];
    }
    return nullptr;
}

bool SetAnyFloat(const ProjectR::UE::ReflectionResolver& resolver,
                 const std::vector<UObject*>& targets,
                 std::initializer_list<const char*> property_names,
                 double value) {
    for (UObject* target : targets) {
        if (!target) continue;
        for (const char* name : property_names) {
            if (resolver.SetFloatProperty(target, name, value)) return true;
        }
    }
    return false;
}

bool SetAnyInt(const ProjectR::UE::ReflectionResolver& resolver,
               const std::vector<UObject*>& targets,
               std::initializer_list<const char*> property_names,
               int64_t value) {
    for (UObject* target : targets) {
        if (!target) continue;
        for (const char* name : property_names) {
            if (resolver.SetIntProperty(target, name, value)) return true;
        }
    }
    return false;
}

bool SetAnyBool(const ProjectR::UE::ReflectionResolver& resolver,
                const std::vector<UObject*>& targets,
                std::initializer_list<const char*> property_names,
                bool value) {
    for (UObject* target : targets) {
        if (!target) continue;
        for (const char* name : property_names) {
            if (resolver.SetBoolProperty(target, name, value)) return true;
        }
    }
    return false;
}

} // namespace

const char* CompetitiveEraName(CompetitiveEra era) {
    switch (era) {
        case CompetitiveEra::PreArenaEra: return "PreArenaEra";
        case CompetitiveEra::ClassicArenaEra: return "ClassicArenaEra";
        case CompetitiveEra::ModernRankedHabaneroEra: return "ModernRankedHabaneroEra";
    }
    return "PreArenaEra";
}

CompetitiveEra CompetitiveBuildVersion::Era() const {
    return ClassifyCompetitiveEra(Major);
}

uint32_t CompetitiveBuildVersion::Chapter() const {
    return CompetitiveChapterForMajor(Major);
}

std::string CompetitiveBuildVersion::VersionString() const {
    if (bOT) return "OT" + std::to_string(Minor);
    char buffer[64]{};
    std::snprintf(buffer, sizeof(buffer), "%u.%02u", Major, Minor);
    return buffer;
}

CompetitiveBuildVersion ParseCompetitiveBuildVersion(const std::string& raw) {
    CompetitiveBuildVersion version{};
    std::string trimmed = raw;
    while (!trimmed.empty() && std::isspace(static_cast<unsigned char>(trimmed.front()))) trimmed.erase(0, 1);
    while (!trimmed.empty() && std::isspace(static_cast<unsigned char>(trimmed.back()))) trimmed.pop_back();
    if (trimmed.empty()) return version;

    const std::string lower = LowerCopy(trimmed);
    version.CL = ParseChangelist(trimmed);

    if (lower.rfind("cert", 0) == 0 || lower.find("release-cert") != std::string::npos ||
        lower.find("-cert-") != std::string::npos || lower.find("+cert-") != std::string::npos) {
        version.Major = 0;
        version.Minor = 1;
        version.bCert = true;
        version.bValid = true;
        return version;
    }

    uint32_t ot_number = 0;
    if (ParseOTLabel(trimmed, ot_number)) {
        version.Major = 0;
        version.Minor = ot_number;
        version.bOT = true;
        version.bValid = true;
        return version;
    }

    uint32_t major = 0;
    uint32_t minor = 0;
    if (ParseNumericVersion(trimmed, major, minor)) {
        version.Major = major;
        version.Minor = minor;
        version.bValid = true;
    }
    return version;
}

CompetitiveEra ClassifyCompetitiveEra(uint32_t major) {
    if (major < 8) return CompetitiveEra::PreArenaEra;
    if (major <= 24) return CompetitiveEra::ClassicArenaEra;
    return CompetitiveEra::ModernRankedHabaneroEra;
}

uint32_t CompetitiveChapterForMajor(uint32_t major) {
    if (major <= 10) return 1;
    if (major <= 18) return 2;
    if (major <= 22) return 3;
    if (major <= 26) return 4;
    if (major <= 32) return 5;
    if (major <= 39) return 6;
    if (major <= 44) return 7;
    return 8 + ((major - 45) / 6);
}

bool IsFutureCompetitiveBuild(const CompetitiveBuildVersion& version) {
    return version.bValid && version.Major > 44;
}

CompetitiveReflection& CompetitiveReflection::Instance() {
    static CompetitiveReflection instance;
    return instance;
}

void CompetitiveReflection::Resolve() {
    std::lock_guard<std::mutex> lock(Mutex_);
    CompetitiveReflectionStatus status{};
    status.Version = Version_;
    status.EraName = CompetitiveEraName(Version_.Era());
    status.Chapter = Version_.Chapter();

    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    status.bResolverInitialized = resolver.IsInitialized();
    if (!resolver.IsInitialized()) {
        status.bFallbackUsed = true;
        status.FallbackReason = "reflection-resolver-not-initialized";
        LastStatus_ = status;
        return;
    }

    std::string game_mode_name;
    std::string player_state_name;
    std::string playlist_name;
    UObject* game_mode_class = FindFirstClass(
        resolver,
        {"FortGameModeAthena", "AFortGameModeAthena", "FortGameModeAthena_C"},
        game_mode_name);
    UObject* player_state_class = FindFirstClass(
        resolver,
        {"FortPlayerStateAthena", "AFortPlayerStateAthena", "FortPlayerStateAthena_C"},
        player_state_name);
    UObject* playlist_class = FindFirstClass(
        resolver,
        {"FortPlaylistAthena", "UFortPlaylistAthena", "FortPlaylistAthena_C"},
        playlist_name);

    status.GameModeClassName = game_mode_name;
    status.PlayerStateClassName = player_state_name;
    status.PlaylistClassName = playlist_name;
    status.bGameModeClassResolved = game_mode_class != nullptr;
    status.bPlayerStateClassResolved = player_state_class != nullptr;
    status.bPlaylistClassResolved = playlist_class != nullptr;

    // Class pointers are intentionally not dereferenced beyond null checks;
    // instances are resolved safely below when applying rules.
    LastStatus_ = status;
}

bool CompetitiveReflection::ResolveForBuild(const std::string& build_version) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!build_version.empty()) {
            Version_ = ParseCompetitiveBuildVersion(build_version);
        }
    }
    Resolve();
    std::lock_guard<std::mutex> lock(Mutex_);
    return LastStatus_.bGameModeClassResolved || LastStatus_.bPlayerStateClassResolved ||
           LastStatus_.bPlaylistClassResolved;
}

bool CompetitiveReflection::ApplyRules(const CompetitiveRuleSet& rules) {
    std::lock_guard<std::mutex> lock(Mutex_);
    CompetitiveReflectionStatus status{};
    status.Version = Version_;
    status.EraName = CompetitiveEraName(Version_.Era());
    status.Chapter = Version_.Chapter();
    status.ElimSiphonPercent = rules.ElimSiphonPercent;
    status.WoodMaterialCap = rules.WoodMaterialCap;
    status.StoneMaterialCap = rules.StoneMaterialCap;
    status.MetalMaterialCap = rules.MetalMaterialCap;
    status.bStormSurgeEnabled = rules.bStormSurgeEnabled;
    status.StormSurgeThreshold = rules.StormSurgeThreshold;

    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    status.bResolverInitialized = resolver.IsInitialized();
    if (!resolver.IsInitialized()) {
        status.bFallbackUsed = true;
        status.FallbackReason = "reflection-resolver-not-initialized";
        LastStatus_ = status;
        return false;
    }

    std::string resolved_name;
    UObject* game_mode_class = FindFirstClass(
        resolver,
        {"FortGameModeAthena", "AFortGameModeAthena", "FortGameModeAthena_C"},
        resolved_name);
    status.bGameModeClassResolved = game_mode_class != nullptr;
    status.GameModeClassName = resolved_name;
    UObject* player_state_class = FindFirstClass(
        resolver,
        {"FortPlayerStateAthena", "AFortPlayerStateAthena", "FortPlayerStateAthena_C"},
        resolved_name);
    status.bPlayerStateClassResolved = player_state_class != nullptr;
    status.PlayerStateClassName = resolved_name;
    UObject* playlist_class = FindFirstClass(
        resolver,
        {"FortPlaylistAthena", "UFortPlaylistAthena", "FortPlaylistAthena_C"},
        resolved_name);
    status.bPlaylistClassResolved = playlist_class != nullptr;
    status.PlaylistClassName = resolved_name;

    // Resolve live instances only through safe property/object lookups.
    UObject* world = nullptr;
    if (resolver.IsInitialized()) {
        world = resolver.GetWorld();
    }
    UObject* game_mode = nullptr;
    if (world) {
        for (const char* prop : {"AuthorityGameMode", "GameMode", "GameModeBase"}) {
            UObject* candidate = nullptr;
            if (resolver.GetObjectProperty(world, prop, candidate) && candidate) {
                game_mode = candidate;
                break;
            }
        }
    }
    if (!game_mode) {
        game_mode = FindFirstLiveObject(resolver, {"FortGameModeAthena", "AFortGameModeAthena"},
                                        {"FortGameModeAthena", "GameMode"});
    }
    UObject* player_state = FindFirstLiveObject(
        resolver,
        {"FortPlayerStateAthena", "AFortPlayerStateAthena"},
        {"FortPlayerStateAthena"});
    UObject* playlist = nullptr;
    if (game_mode) {
        for (const char* prop : {"CurrentPlaylist", "PlaylistData", "Playlist", "CurrentPlaylistInfo"}) {
            UObject* candidate = nullptr;
            if (resolver.GetObjectProperty(game_mode, prop, candidate) && candidate) {
                playlist = candidate;
                break;
            }
        }
    }
    if (!playlist) {
        playlist = FindFirstLiveObject(resolver, {"FortPlaylistAthena", "UFortPlaylistAthena"},
                                       {"FortPlaylistAthena"});
    }
    status.bGameModeInstance = game_mode != nullptr;
    status.bPlayerStateInstance = player_state != nullptr;
    status.bPlaylistInstance = playlist != nullptr;

    std::vector<UObject*> targets;
    if (playlist) targets.push_back(playlist);
    if (game_mode) targets.push_back(game_mode);
    if (player_state) targets.push_back(player_state);

    // Never touch a null or unresolved object: targets only contains guarded
    // pointers, and every setter checks ClassPrivate/FProperty bounds.
    if (!targets.empty()) {
        if (rules.bApplySiphon) {
            status.bSiphonApplied = SetAnyFloat(
                resolver, targets,
                {"ElimSiphonPercent", "SiphonPercent", "ElimSiphon", "HealthSiphonPercent",
                 "ShieldSiphonPercent"},
                rules.ElimSiphonPercent);
        }
        if (rules.bApplyMaterialCaps) {
            status.bWoodCapApplied = SetAnyInt(
                resolver, targets,
                {"WoodMaterialCap", "MaxWood", "WoodCap", "MaterialCapWood", "StartingWood"},
                rules.WoodMaterialCap);
            status.bStoneCapApplied = SetAnyInt(
                resolver, targets,
                {"StoneMaterialCap", "MaxStone", "StoneCap", "MaterialCapStone", "StartingStone"},
                rules.StoneMaterialCap);
            status.bMetalCapApplied = SetAnyInt(
                resolver, targets,
                {"MetalMaterialCap", "MaxMetal", "MetalCap", "MaterialCapMetal", "StartingMetal"},
                rules.MetalMaterialCap);
            const bool generic_cap = SetAnyInt(
                resolver, targets,
                {"MaterialsStart", "StartingMaterials", "MaxMaterials"},
                rules.WoodMaterialCap);
            status.bMatCapsApplied =
                status.bWoodCapApplied && status.bStoneCapApplied && status.bMetalCapApplied;
            if (!status.bMatCapsApplied && generic_cap) {
                // Generic starting material property exists, but individual
                // caps were not all found: keep the safe fallback marker.
                status.bFallbackUsed = true;
                if (status.FallbackReason.empty()) status.FallbackReason = "material-cap-fallback";
            }
        }
        if (rules.bApplyStormSurge) {
            const bool enabled_set = SetAnyBool(
                resolver, targets,
                {"bStormSurgeEnabled", "StormSurgeEnabled", "bEnableStormSurge",
                 "bEnableStormSurgeDamage"},
                rules.bStormSurgeEnabled);
            const bool threshold_set = SetAnyFloat(
                resolver, targets,
                {"StormSurgeThreshold", "StormSurgeStartPlayers", "StormSurgePlayerThreshold",
                 "StormSurgeStartTime"},
                rules.StormSurgeThreshold);
            const bool damage_set = SetAnyFloat(
                resolver, targets,
                {"StormSurgeDamagePerSecond", "StormSurgeDamage", "StormSurgeDps",
                 "StormSurgeDamageRate"},
                rules.StormSurgeDamagePerSecond);
            status.bStormSurgeApplied = enabled_set || threshold_set || damage_set;
        }
    }

    const bool any_applied = status.bSiphonApplied || status.bMatCapsApplied ||
                             status.bWoodCapApplied || status.bStoneCapApplied ||
                             status.bMetalCapApplied || status.bStormSurgeApplied;
    if (!any_applied) {
        status.bFallbackUsed = true;
        if (status.FallbackReason.empty()) {
            if (!status.bGameModeInstance && !status.bPlayerStateInstance && !status.bPlaylistInstance) {
                status.FallbackReason = "no-live-athena-objects";
            } else if (!status.bGameModeClassResolved && !status.bPlayerStateClassResolved &&
                       !status.bPlaylistClassResolved) {
                status.FallbackReason = "athena-classes-not-found";
            } else {
                status.FallbackReason = "properties-not-found";
            }
        }
    } else if (!status.bMatCapsApplied || (rules.bApplyStormSurge && !status.bStormSurgeApplied)) {
        status.bFallbackUsed = true;
        if (status.FallbackReason.empty()) {
            status.FallbackReason = "partial-competitive-property-fallback";
        }
    }
    status.LastError.clear();
    LastStatus_ = status;
    return any_applied;
}

bool CompetitiveReflection::ApplyRulesForBuild(const std::string& build_version,
                                               const CompetitiveRuleSet& rules) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!build_version.empty()) Version_ = ParseCompetitiveBuildVersion(build_version);
    }
    return ApplyRules(rules);
}

CompetitiveReflectionStatus CompetitiveReflection::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return LastStatus_;
}

std::string CompetitiveReflection::StatusJson() const {
    const CompetitiveReflectionStatus status = Snapshot();
    std::ostringstream out;
    out << "{"
        << "\"version\":\"" << JsonEscape(status.Version.VersionString()) << "\","
        << "\"validVersion\":" << (status.Version.bValid ? "true" : "false") << ","
        << "\"era\":\"" << JsonEscape(status.EraName) << "\","
        << "\"chapter\":" << status.Chapter << ","
        << "\"futureBuild\":" << (IsFutureCompetitiveBuild(status.Version) ? "true" : "false") << ","
        << "\"resolverInitialized\":" << (status.bResolverInitialized ? "true" : "false") << ","
        << "\"gameModeClassResolved\":" << (status.bGameModeClassResolved ? "true" : "false") << ","
        << "\"playerStateClassResolved\":" << (status.bPlayerStateClassResolved ? "true" : "false") << ","
        << "\"playlistClassResolved\":" << (status.bPlaylistClassResolved ? "true" : "false") << ","
        << "\"gameModeClassName\":\"" << JsonEscape(status.GameModeClassName) << "\","
        << "\"playerStateClassName\":\"" << JsonEscape(status.PlayerStateClassName) << "\","
        << "\"playlistClassName\":\"" << JsonEscape(status.PlaylistClassName) << "\","
        << "\"gameModeInstance\":" << (status.bGameModeInstance ? "true" : "false") << ","
        << "\"playerStateInstance\":" << (status.bPlayerStateInstance ? "true" : "false") << ","
        << "\"playlistInstance\":" << (status.bPlaylistInstance ? "true" : "false") << ","
        << "\"siphonApplied\":" << (status.bSiphonApplied ? "true" : "false") << ","
        << "\"woodCapApplied\":" << (status.bWoodCapApplied ? "true" : "false") << ","
        << "\"stoneCapApplied\":" << (status.bStoneCapApplied ? "true" : "false") << ","
        << "\"metalCapApplied\":" << (status.bMetalCapApplied ? "true" : "false") << ","
        << "\"matCapsApplied\":" << (status.bMatCapsApplied ? "true" : "false") << ","
        << "\"stormSurgeApplied\":" << (status.bStormSurgeApplied ? "true" : "false") << ","
        << "\"fallbackUsed\":" << (status.bFallbackUsed ? "true" : "false") << ","
        << "\"fallbackReason\":\"" << JsonEscape(status.FallbackReason) << "\","
        << "\"lastError\":\"" << JsonEscape(status.LastError) << "\","
        << "\"rules\":{"
        << "\"elimSiphonPercent\":" << status.ElimSiphonPercent << ","
        << "\"woodMaterialCap\":" << status.WoodMaterialCap << ","
        << "\"stoneMaterialCap\":" << status.StoneMaterialCap << ","
        << "\"metalMaterialCap\":" << status.MetalMaterialCap << ","
        << "\"stormSurgeEnabled\":" << (status.bStormSurgeEnabled ? "true" : "false") << ","
        << "\"stormSurgeThreshold\":" << status.StormSurgeThreshold
        << "}"
        << "}";
    return out.str();
}

void CompetitiveReflection::ResetForTests() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Version_ = CompetitiveBuildVersion{};
    LastStatus_ = CompetitiveReflectionStatus{};
}

bool ApplyCompetitiveRulesToGame(const std::string& build_version,
                                 const CompetitiveRuleSet& rules) {
    return CompetitiveReflection::Instance().ApplyRulesForBuild(build_version, rules);
}

std::string CompetitiveReflectionJson() {
    return CompetitiveReflection::Instance().StatusJson();
}

} // namespace ProjectR::Server
