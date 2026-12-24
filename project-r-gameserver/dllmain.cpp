#include "ue5_reflection.hpp"

#include "anticheat.h"
#include "auto_update_manifest.h"
#include "bots.h"
#include "crash_handler.h"
#include "e2e_test.h"
#include "events.h"
#include "fncs.h"
#include "gamemodes.h"
#include "hardware_scaler.h"
#include "mcp_loadout_applier.h"
#include "replays.h"
#include "version_pack.h"
#include "src/rpc/ProcessEventRpcBindings.h"
#include "src/security/SafetyHooks.hpp"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <string>

namespace {

std::string ModuleDirectory(HMODULE module) {
    char path[MAX_PATH]{};
    const DWORD len = GetModuleFileNameA(module, path, static_cast<DWORD>(sizeof(path)));
    if (len == 0 || len >= static_cast<DWORD>(sizeof(path))) return "";
    const std::string full(path, len);
    const size_t slash = full.find_last_of("\\/");
    return slash == std::string::npos ? "" : full.substr(0, slash);
}

void ConfigureFromEnvironment() {
    char value[256]{};
    DWORD length = GetEnvironmentVariableA("PROJECTR_PLAYLIST", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::GameModeManager::Instance().SetPlaylist(value);
    }
    length = GetEnvironmentVariableA("PROJECTR_BUILD_VERSION", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::GameModeManager::Instance().SetBuildVersion(value);
        ProjectR::Server::McpLoadoutApplier::Instance().SetActiveBuild(value);
    }
    length = GetEnvironmentVariableA("PROJECTR_BOT_FILL", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::BotManager::Instance().ConfigureBotFill(
            static_cast<uint32_t>(std::strtoul(value, nullptr, 10)));
    }
    length = GetEnvironmentVariableA("PROJECTR_CUSTOM_KEY", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::GameServerNet::Instance().SetMatchKey(value);
    }
    char shield_secret[256]{};
    length = GetEnvironmentVariableA("PROJECTR_SHIELD_SECRET", shield_secret, static_cast<DWORD>(sizeof(shield_secret)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(shield_secret))) {
        ProjectR::Server::ServerShield::Instance().SetTokenSecret(shield_secret);
    }
    // Server-side replay recording can be disabled with PROJECTR_RECORD_REPLAYS=0.
    ProjectR::Server::ReplayRecorder::Instance().ReloadConfiguration();
    // Hardware-adaptive profile: PROJECTR_PERF_PROFILE / TICK_RATE / CULL_DISTANCE / AI_HZ.
    ProjectR::Server::HardwareScaler::Instance().ConfigureFromEnvironment();
    // Auto-updated manifest: data/auto_update_manifest.json or ProjectR_Data mirror.
    ProjectR::Server::AutoUpdateManifestStore::Instance().Reload();
    ProjectR::Security::ConfigureSafetyHooksFromEnvironment();
    // Sprites: teammate stealing is off by default; enable only through server policy.
    char sprite_steal[16]{};
    length = GetEnvironmentVariableA("PROJECTR_ALLOW_TEAMMATE_SPRITE_STEAL", sprite_steal, static_cast<DWORD>(sizeof(sprite_steal)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(sprite_steal))) {
        ProjectR::Sprites::GlobalSpriteManager().SetAllowTeammateSteal(std::strcmp(sprite_steal, "1") == 0);
    }
}

} // namespace

extern "C" {

__declspec(dllexport) bool ProjectR_GS_Init(uint16_t udp_port, uint32_t tick_rate_hz) {
    ConfigureFromEnvironment();
    // Dedicated headless matches pass PROJECTR_UDP_PORT=7777+ so several server
    // instances can run side by side.
    char port_env[32]{};
    const DWORD port_len = GetEnvironmentVariableA("PROJECTR_UDP_PORT", port_env, static_cast<DWORD>(sizeof(port_env)));
    if (port_len > 0 && port_len < static_cast<DWORD>(sizeof(port_env))) {
        const int env_port = std::atoi(port_env);
        if (env_port > 0 && env_port < 65536) udp_port = static_cast<uint16_t>(env_port);
    }
    return ProjectR::Server::GameModeManager::Instance().Start(
        udp_port ? udp_port : 7777,
        tick_rate_hz ? tick_rate_hz : 60);
}

__declspec(dllexport) void ProjectR_GS_Shutdown() {
    ProjectR::Server::GameModeManager::Instance().Stop();
    ProjectR::Server::ReplayRecorder::Instance().OnServerShutdown();
}

namespace {

bool IsLateGamePlaylistName(const std::string& playlist_id) {
    std::string lower = playlist_id;
    for (char& c : lower) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return lower.find("lategame") != std::string::npos ||
           lower.find("late_game") != std::string::npos ||
           lower.find("bluecheese") != std::string::npos ||
           lower.find("late game") != std::string::npos;
}

} // namespace

__declspec(dllexport) bool ProjectR_GS_PrepareReplayRecording() {
    auto& recorder = ProjectR::Server::ReplayRecorder::Instance();
    recorder.ReloadConfiguration();
    recorder.ResolveReflection();
    return recorder.RecordingEnabled();
}

__declspec(dllexport) bool ProjectR_GS_StartReplayRecording() {
    using namespace ProjectR::Server;
    auto& manager = GameModeManager::Instance();
    auto& recorder = ReplayRecorder::Instance();
    recorder.ReloadConfiguration();
    recorder.ResolveReflection();
    const std::string playlist = manager.CurrentPlaylist();
    const std::string build_version = manager.CurrentBuildVersion();
    const PlaylistRules rules = manager.CurrentRules();
    const MatchRuntime runtime = manager.Runtime();
    const auto bots = BotManager::Instance().Snapshot();
    const int bot_count = static_cast<int>(bots.size());
    const int max_players = rules.MaxPlayers > 0 ? rules.MaxPlayers : 100;
    const bool late_game = IsLateGamePlaylistName(playlist);
    int player_count = std::clamp(runtime.HumanPlayersAtStart + bot_count, 0, max_players);
    if (late_game) player_count = std::max(player_count, max_players);
    return recorder.OnMatchStarted(playlist, build_version, player_count, bot_count,
                                   runtime.StormPhase, late_game);
}

__declspec(dllexport) bool ProjectR_GS_StopReplayRecording() {
    return ProjectR::Server::ReplayRecorder::Instance().StopRecording("host_stop");
}

__declspec(dllexport) const char* ProjectR_GS_ReplayStatusJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::ReplayRecorder::Instance().StatusJson();
    return cached.c_str();
}

__declspec(dllexport) uint32_t ProjectR_GS_GetTickRate() {
    return ProjectR::Server::GameModeManager::Instance().TickRate();
}

__declspec(dllexport) uint64_t ProjectR_GS_GetTickCount() {
    return ProjectR::Server::GameModeManager::Instance().TickCount();
}

__declspec(dllexport) void ProjectR_GS_SetPlaylist(const char* playlist_id) {
    if (playlist_id) {
        ProjectR::Server::GameModeManager::Instance().SetPlaylist(playlist_id);
    }
}

__declspec(dllexport) void ProjectR_GS_SetBuildVersion(const char* version) {
    if (version) {
        ProjectR::Server::GameModeManager::Instance().SetBuildVersion(version);
        ProjectR::Server::McpLoadoutApplier::Instance().SetActiveBuild(version);
    }
}

__declspec(dllexport) const char* ProjectR_GS_VersionPackJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::VersionPackStore::Instance().CurrentJson();
    return cached.c_str();
}

__declspec(dllexport) void ProjectR_GS_SetBotCount(uint32_t count) {
    ProjectR::Server::BotManager::Instance().ConfigureBotFill(count);
}

__declspec(dllexport) const char* ProjectR_GS_CurrentPlaylist() {
    static thread_local std::string cached;
    cached = ProjectR::Server::GameModeManager::Instance().CurrentPlaylist();
    return cached.c_str();
}

__declspec(dllexport) bool ProjectR_GS_ApplyHostCommand(const char* command, const char* argument) {
    if (!command) return false;
    return ProjectR::Server::GameModeManager::Instance().ApplyHostCommand(command, argument ? argument : "");
}

__declspec(dllexport) int ProjectR_GS_RescanUniverse() {
    // Re-runs reflection + mounted build discovery and pushes the snapshot to
    // the Rust backend. Returns the number of playlists after the merge.
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    resolver.Rescan();
    ProjectR::Server::AutoUpdateManifestStore::Instance().Reload();
    auto& registry = ProjectR::Server::PlaylistRegistry::Instance();
    registry.Scan(resolver);
    registry.ScanConfiguredBuildDirectory();
    registry.PushDiscoveryToBackend(ProjectR::Server::GameModeManager::Instance().CurrentBuildVersion());
    return static_cast<int>(registry.PlaylistCount());
}

__declspec(dllexport) const char* ProjectR_GS_ReflectionStatusJson() {
    static thread_local std::string cached;
    cached = ProjectR::UE::ReflectionResolver::Instance().ReflectionStatusJson();
    return cached.c_str();
}

__declspec(dllexport) int ProjectR_GS_ProbeReflection() {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.Rescan()) return 0;
    return resolver.IsInitialized() ? 1 : 0;
}

__declspec(dllexport) bool ProjectR_GS_ApplyCompetitiveRules() {
    return ProjectR::Server::GameModeManager::Instance().ApplyCompetitiveReflectionNow();
}

__declspec(dllexport) const char* ProjectR_GS_CompetitiveReflectionJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::CompetitiveReflection::Instance().StatusJson();
    return cached.c_str();
}

// SEH memory-guard self check: bad pointers must be rejected, and stack reads/
// writes through the guarded helpers must round-trip without touching game code.
__declspec(dllexport) bool ProjectR_GS_SelfTestMemoryGuard() {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    int local = 0x5A17;
    int out = 0;
    if (resolver.IsReadable(reinterpret_cast<const void*>(0x10), sizeof(int))) return false;
    if (resolver.ReadBytes(reinterpret_cast<const void*>(0x10), &out, sizeof(out))) return false;
    if (!resolver.ReadBytes(&local, &out, sizeof(out)) || out != 0x5A17) return false;
    int next = 0x1357;
    if (!resolver.WriteBytes(&local, &next, sizeof(next))) return false;
    return local == 0x1357 && !resolver.ReflectionStatusJson().empty();
}

__declspec(dllexport) int ProjectR_GS_PushDiscovery() {
    auto& registry = ProjectR::Server::PlaylistRegistry::Instance();
    const bool ok = registry.PushDiscoveryToBackend(
        ProjectR::Server::GameModeManager::Instance().CurrentBuildVersion());
    return ok ? 1 : 0;
}

__declspec(dllexport) const char* ProjectR_GS_DiscoveryJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::PlaylistRegistry::Instance().BuildDiscoveryJson(
        ProjectR::Server::GameModeManager::Instance().CurrentBuildVersion());
    return cached.c_str();
}

// Legacy one-argument export: verifies the admin token only. It does not grant
// any player a bypass. Use ProjectR_GS_AuthorizeAdminForPlayer for a scoped,
// expiring bypass bound to one player ID.
__declspec(dllexport) bool ProjectR_GS_AuthorizeAdmin(const char* secret) {
    return secret && ProjectR::Server::ServerShield::Instance().VerifyAdminSecret(secret);
}

__declspec(dllexport) bool ProjectR_GS_AuthorizeAdminForPlayer(const char* player_id, const char* secret) {
    return player_id && secret &&
           ProjectR::Server::ServerShield::Instance().AuthorizeAdminSecret(player_id, secret);
}

__declspec(dllexport) void ProjectR_GS_RevokeAdmin(const char* player_id) {
    if (player_id) ProjectR::Server::ServerShield::Instance().RevokeAdmin(player_id);
}

__declspec(dllexport) int ProjectR_GS_NetPlayerCount() {
    return static_cast<int>(ProjectR::Server::GameServerNet::Instance().PlayerCount());
}

// Incoming ProcessEvent RPC bridge. Returns true when the RPC was handled by
// the STW campaign or modern mechanics bindings; unknown RPCs leave the
// existing UE4/UE5 ProcessEvent path untouched.
__declspec(dllexport) bool ProjectR_GS_HandleProcessEventRpc(const char* function_name, void* object,
                                                              const void* params, uint32_t params_size) {
    if (!function_name) {
        ProjectR::Security::GlobalSafetyHooks().rejectedRpcs++;
        return false;
    }
    // DispatchIncomingProcessEventRpc runs the RpcGuard payload validation.
    return ProjectR::Rpc::DispatchIncomingProcessEventRpc(function_name, object, params, params_size);
}

// ----- C++ safety hook exports (RpcGuard / SafeProcessEvent / ProjectRShield) -----

__declspec(dllexport) const char* ProjectR_GS_SafetyStatusJson() {
    static thread_local std::string cached;
    cached = ProjectR::Security::SafetyStatusJson();
    return cached.c_str();
}

__declspec(dllexport) void ProjectR_GS_ConfigureSafetyHooks(uint32_t max_rpcs_per_second,
                                                            int enforce_cosmetic_locks) {
    ProjectR::Security::ConfigureSafetyLimits(max_rpcs_per_second, enforce_cosmetic_locks != 0);
}

__declspec(dllexport) bool ProjectR_GS_InstallNativeProcessEvent(void* function_pointer) {
    return ProjectR::Security::InstallNativeProcessEvent(function_pointer);
}

__declspec(dllexport) int ProjectR_GS_ValidateRpcForPlayer(const char* account_id,
                                                           const char* function_name,
                                                           void* object,
                                                           const void* params,
                                                           uint32_t params_size) {
    if (!ProjectR::Security::ValidateIncomingRpcPayload(
            function_name ? function_name : "", object, params, params_size)) {
        if (account_id && *account_id) {
            ProjectR::Security::GlobalSafetyHooks().shield.ReportInvalidRpc(account_id, 35.0f);
        }
        return 0;
    }
    if (account_id && *account_id && !ProjectR::Security::CheckPlayerRpcRate(account_id)) {
        ProjectR::Security::GlobalSafetyHooks().shield.ReportInvalidRpc(account_id, 35.0f);
        return 0;
    }
    return 1;
}

__declspec(dllexport) void ProjectR_GS_ShieldRegisterPlayer(const char* account_id, const char* display_name,
                                                            int staff_exempt, double x, double y, double z,
                                                            uint64_t tick) {
    if (!account_id || !*account_id) return;
    ProjectR::Security::GlobalSafetyHooks().shield.RegisterPlayer(
        account_id, display_name ? display_name : account_id, staff_exempt != 0,
        ProjectR::Shield::Vec3{x, y, z}, tick);
}

__declspec(dllexport) int ProjectR_GS_ShieldValidateMovement(const char* account_id, double x, double y, double z,
                                                             double dt, uint64_t tick, int movement_state,
                                                             double* out_x, double* out_y, double* out_z) {
    if (!account_id || !*account_id) return static_cast<int>(ProjectR::Shield::EnforcementAction::RejectAction);
    ProjectR::Shield::Vec3 out{};
    const auto action = ProjectR::Security::GlobalSafetyHooks().shield.ValidateMovement(
        account_id, ProjectR::Shield::Vec3{x, y, z},
        static_cast<ProjectR::Shield::MovementState>(static_cast<uint8_t>(std::clamp(movement_state, 0, 6))),
        dt, tick, out);
    if (out_x) *out_x = out.x;
    if (out_y) *out_y = out.y;
    if (out_z) *out_z = out.z;
    return static_cast<int>(action);
}

__declspec(dllexport) int ProjectR_GS_ShieldValidateWeaponFire(const char* account_id, uint32_t weapon_id,
                                                               double fire_rate_hz, double max_range,
                                                               double muzzle_x, double muzzle_y, double muzzle_z,
                                                               double target_x, double target_y, double target_z,
                                                               int line_of_sight_clear, double time_sec) {
    if (!account_id || !*account_id) return static_cast<int>(ProjectR::Shield::EnforcementAction::RejectAction);
    return static_cast<int>(ProjectR::Security::GlobalSafetyHooks().shield.ValidateWeaponFire(
        account_id, weapon_id, fire_rate_hz, max_range,
        ProjectR::Shield::Vec3{muzzle_x, muzzle_y, muzzle_z},
        ProjectR::Shield::Vec3{target_x, target_y, target_z}, line_of_sight_clear != 0, time_sec));
}

__declspec(dllexport) int ProjectR_GS_ShieldReportInvalidRpc(const char* account_id, double severity) {
    if (!account_id || !*account_id) return static_cast<int>(ProjectR::Shield::EnforcementAction::RejectAction);
    return static_cast<int>(ProjectR::Security::GlobalSafetyHooks().shield.ReportInvalidRpc(
        account_id, static_cast<float>(severity)));
}

// ----- Live events, hardware scaling, crash handler and e2e exports -----

__declspec(dllexport) bool ProjectR_GS_TriggerEvent(const char* event_name) {
    return event_name && ProjectR::Server::EventsManager::Instance().Trigger(event_name);
}

__declspec(dllexport) void ProjectR_GS_EndEvent() {
    ProjectR::Server::EventsManager::Instance().EndActive();
}

__declspec(dllexport) const char* ProjectR_GS_ActiveEventJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::EventsManager::Instance().ActiveJson();
    return cached.c_str();
}

__declspec(dllexport) const char* ProjectR_GS_EventsCatalogJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::EventsManager::Instance().CatalogJson();
    return cached.c_str();
}

__declspec(dllexport) const char* ProjectR_GS_PerformanceJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::HardwareScaler::Instance().SummaryJson();
    return cached.c_str();
}

__declspec(dllexport) void ProjectR_GS_SetActivePlayerCount(int count) {
    ProjectR::Server::HardwareScaler::Instance().SetActivePlayerCount(count);
}

__declspec(dllexport) const char* ProjectR_GS_LastCrashReportPath() {
    static thread_local std::string cached;
    cached = ProjectR::Server::LastCrashReportPath();
    return cached.c_str();
}

__declspec(dllexport) int ProjectR_GS_RunE2ETest(int offline_mode) {
    ProjectR::Server::E2EOptions options;
    options.Offline = offline_mode != 0;
    const ProjectR::Server::E2EResult result = ProjectR::Server::RunE2ETest(options);
    return result.Passed ? 0 : 1;
}

// ----- McpLoadoutApplier / verified backport exports -----

__declspec(dllexport) bool ProjectR_GS_RegisterVerifiedBackport(const char* build_version,
                                                                 const char* template_id) {
    if (!template_id || !*template_id) return false;
    auto& applier = ProjectR::Server::McpLoadoutApplier::Instance();
    applier.RegisterBackportTemplateForBuild(build_version ? build_version : "", template_id);
    return true;
}

__declspec(dllexport) bool ProjectR_GS_ApplyMcpLoadoutSlot(const char* account_id, const char* slot,
                                                            const char* template_id) {
    if (!slot || !template_id || !*template_id) return false;
    ProjectR::Server::McpLoadout loadout;
    loadout.AccountId = account_id ? account_id : "";
    loadout.Source = "mcp";
    std::string slot_lower(slot);
    for (char& c : slot_lower) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    if (slot_lower == "character" || slot_lower == "outfit" || slot_lower == "skin") {
        loadout.CharacterId = template_id;
    } else if (slot_lower == "backpack" || slot_lower == "backbling") {
        loadout.BackpackId = template_id;
    } else if (slot_lower == "pickaxe") {
        loadout.PickaxeId = template_id;
    } else if (slot_lower == "glider") {
        loadout.GliderId = template_id;
    } else if (slot_lower == "contrail") {
        loadout.ContrailId = template_id;
    } else if (slot_lower == "wrap" || slot_lower == "itemwrap") {
        loadout.WrapId = template_id;
    } else if (slot_lower == "music" || slot_lower == "musicpack" || slot_lower == "music_pack") {
        loadout.MusicPackId = template_id;
    } else if (slot_lower == "loading" || slot_lower == "loadingscreen") {
        loadout.LoadingScreenId = template_id;
    } else if (slot_lower == "banner_icon" || slot_lower == "bannericon") {
        loadout.BannerIconId = template_id;
    } else if (slot_lower == "banner_color" || slot_lower == "bannercolor") {
        loadout.BannerColorId = template_id;
    } else {
        return false;
    }
    loadout.TemplateIds.push_back(template_id);
    ProjectR::Server::McpLoadoutReport report;
    auto& applier = ProjectR::Server::McpLoadoutApplier::Instance();
    const bool accepted = applier.ApplyLoadoutToPlayer(nullptr, loadout, &report);
    if (!accepted) return false;
    applier.ReplicateLoadoutToConnected(loadout);
    return true;
}

__declspec(dllexport) const char* ProjectR_GS_McpLoadoutStatusJson() {
    static thread_local std::string cached;
    cached = ProjectR::Server::McpLoadoutApplier::Instance().StatusJson();
    return cached.c_str();
}

__declspec(dllexport) const char* ProjectR_GS_EvaluateCommitMatchJson(const char* account_id, int is_bot,
                                                                      unsigned int placement,
                                                                      unsigned int eliminations,
                                                                      int victory_royale) {
    static thread_local std::string cached;
    ProjectR::Server::MatchRewardPayload payload;
    payload.mode = "battle_royale";
    payload.account_id = account_id ? account_id : "ProjectR_OfflineUser";
    payload.is_bot = is_bot != 0;
    payload.placement = placement;
    payload.eliminations = eliminations;
    payload.victory_royale = victory_royale != 0;
    const ProjectR::Server::CommitMatchResult gate =
        ProjectR::Server::EvaluateCommitMatch(payload);
    std::ostringstream out;
    out << "{\"statusCode\":" << gate.status_code
        << ",\"accepted\":" << (gate.accepted ? "true" : "false")
        << ",\"botBlocked\":" << (gate.bot_blocked ? "true" : "false")
        << ",\"code\":\"" << gate.code << "\",\"payload\":" << gate.body << "}";
    cached = out.str();
    return cached.c_str();
}

} // extern "C"

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ul_reason_for_call, LPVOID /*lpReserved*/) {
    switch (ul_reason_for_call) {
    case DLL_PROCESS_ATTACH:
        DisableThreadLibraryCalls(hModule);
        ProjectR::Server::VersionPackStore::Instance().SetBaseDir(ModuleDirectory(hModule));
        ProjectR::Server::AutoUpdateManifestStore::Instance().SetBaseDir(ModuleDirectory(hModule));
        ProjectR_GS_Init(7777, 60);
        break;
    case DLL_PROCESS_DETACH:
        ProjectR_GS_Shutdown();
        break;
    default:
        break;
    }
    return TRUE;
}
