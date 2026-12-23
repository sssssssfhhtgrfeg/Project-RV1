#include "rewards.h"

#include <winhttp.h>
#include <sstream>

namespace ProjectR::Server {

RewardReporter& RewardReporter::Instance() {
    static RewardReporter inst;
    return inst;
}

bool RewardReporter::PostJson(const std::string& path, const std::string& body) const {
    if (path.empty() || body.empty()) return false;
    const std::wstring wide_path(path.begin(), path.end());
    HINTERNET session = WinHttpOpen(L"ProjectR-GameServer/31.40",
                                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                                    WINHTTP_NO_PROXY_NAME,
                                    WINHTTP_NO_PROXY_BYPASS,
                                    0);
    if (!session) return false;

    HINTERNET connect = WinHttpConnect(session, L"127.0.0.1", 3551, 0);
    if (!connect) {
        WinHttpCloseHandle(session);
        return false;
    }

    HINTERNET request = WinHttpOpenRequest(connect,
                                           L"POST",
                                           wide_path.c_str(),
                                           nullptr,
                                           WINHTTP_NO_REFERER,
                                           WINHTTP_DEFAULT_ACCEPT_TYPES,
                                           0);
    if (!request) {
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        return false;
    }

    const wchar_t* headers = L"Content-Type: application/json\r\n";
    BOOL sent = WinHttpSendRequest(request,
                                   headers,
                                   static_cast<DWORD>(-1L),
                                   const_cast<char*>(body.data()),
                                   static_cast<DWORD>(body.size()),
                                   static_cast<DWORD>(body.size()),
                                   0);
    BOOL ok = FALSE;
    if (sent) {
        ok = WinHttpReceiveResponse(request, nullptr);
    }

    WinHttpCloseHandle(request);
    WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return ok == TRUE;
}

bool RewardReporter::PostMatchReward(const MatchRewardPayload& payload) {
    std::ostringstream json;
    json << "{"
         << "\"mode\":\"" << payload.mode << "\","
         << "\"eliminations\":" << payload.eliminations << ","
         << "\"victory_royale\":" << (payload.victory_royale ? "true" : "false") << ","
         << "\"creative_minutes\":" << payload.creative_minutes << ","
         << "\"stw_mission_completed\":" << (payload.stw_mission_completed ? "true" : "false")
         << "}";
    return PostJson("/api/projectr/match/reward", json.str());
}

} // namespace ProjectR::Server
