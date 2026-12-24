#include "ue5_reflection.hpp"

namespace {
void ConfigurePlaylistFromEnvironment() {
    char playlist_id[128]{};
    const DWORD length = GetEnvironmentVariableA(
        "PROJECTR_PLAYLIST",
        playlist_id,
        static_cast<DWORD>(sizeof(playlist_id)));
    if (length > 0 && length < static_cast<DWORD>(sizeof(playlist_id))) {
        ProjectR::Server::GameModeManager::Instance().SetPlaylist(playlist_id);
    }
}
} // namespace

extern "C" {

__declspec(dllexport) bool ProjectR_GS_Init(uint16_t udp_port, uint32_t tick_rate_hz) {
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

__declspec(dllexport) bool ProjectR_GS_AuthorizeAdmin(const char* secret) {
    return secret && ProjectR::Server::ServerShield::Instance().AuthorizeAdminSecret(secret);
}

} // extern "C"

namespace {
DWORD WINAPI InitWorkerThread(LPVOID /*param*/) {
    ConfigurePlaylistFromEnvironment();
    ProjectR_GS_Init(7777, 60);
    return 0;
}
} // namespace

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ul_reason_for_call, LPVOID /*lpReserved*/) {
    switch (ul_reason_for_call) {
    case DLL_PROCESS_ATTACH: {
        DisableThreadLibraryCalls(hModule);
        HANDLE th = CreateThread(nullptr, 0, InitWorkerThread, nullptr, 0, nullptr);
        if (th) {
            CloseHandle(th);
        }
        break;
    }
    case DLL_PROCESS_DETACH:
        ProjectR_GS_Shutdown();
        break;
    default:
        break;
    }
    return TRUE;
}
