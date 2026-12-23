#include "ue5_reflection.hpp"

#include <string>

namespace {

void ConfigureFromEnvironment() {
    char value[256]{};
    DWORD length = GetEnvironmentVariableA("PROJECTR_PLAYLIST", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::GameModeManager::Instance().SetPlaylist(value);
    }
    length = GetEnvironmentVariableA("PROJECTR_BUILD_VERSION", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::GameModeManager::Instance().SetBuildVersion(value);
    }
    length = GetEnvironmentVariableA("PROJECTR_BOT_FILL", value, static_cast<DWORD>(sizeof(value)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(value))) {
        ProjectR::Server::BotManager::Instance().ConfigureBotFill(
            static_cast<uint32_t>(std::strtoul(value, nullptr, 10)));
    }
}

} // namespace

extern "C" {

__declspec(dllexport) bool ProjectR_GS_Init(uint16_t udp_port, uint32_t tick_rate_hz) {
    ConfigureFromEnvironment();
    return ProjectR::Server::GameModeManager::Instance().Start(
        udp_port ? udp_port : 7777,
        tick_rate_hz ? tick_rate_hz : 60);
}

__declspec(dllexport) void ProjectR_GS_Shutdown() {
    ProjectR::Server::GameModeManager::Instance().Stop();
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
    }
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
    auto& registry = ProjectR::Server::PlaylistRegistry::Instance();
    registry.Scan(resolver);
    registry.ScanConfiguredBuildDirectory();
    registry.PushDiscoveryToBackend(ProjectR::Server::GameModeManager::Instance().CurrentBuildVersion());
    return static_cast<int>(registry.PlaylistCount());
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

__declspec(dllexport) bool ProjectR_GS_AuthorizeAdmin(const char* secret) {
    return secret && ProjectR::Server::ServerShield::Instance().AuthorizeAdminSecret(secret);
}

__declspec(dllexport) int ProjectR_GS_NetPlayerCount() {
    return static_cast<int>(ProjectR::Server::GameServerNet::Instance().PlayerCount());
}

} // extern "C"

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ul_reason_for_call, LPVOID /*lpReserved*/) {
    switch (ul_reason_for_call) {
    case DLL_PROCESS_ATTACH:
        DisableThreadLibraryCalls(hModule);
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
