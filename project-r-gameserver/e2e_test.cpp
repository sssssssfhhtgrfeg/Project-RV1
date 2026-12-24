#include "e2e_test.h"
#include "version_pack.h"

// Winsock must come before <windows.h> (which the game server headers include).
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <winhttp.h>

#include "auto_update_manifest.h"
#include "events.h"
#include "gamemodes.h"
#include "gameserver_net.h"
#include "hardware_scaler.h"
#include "playlist_registry.h"
#include "sandbox.h"
#include "ue_reflection.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <vector>

namespace ProjectR::Server {

namespace {

struct Endpoint {
    std::string Host = "127.0.0.1";
    uint16_t Port = 3551;
};

Endpoint ParseEndpoint(const std::string& addr) {
    Endpoint ep;
    const size_t colon = addr.rfind(':');
    if (colon == std::string::npos) {
        ep.Host = addr.empty() ? "127.0.0.1" : addr;
        return ep;
    }
    ep.Host = addr.substr(0, colon);
    ep.Port = static_cast<uint16_t>(std::atoi(addr.substr(colon + 1).c_str()));
    if (ep.Port == 0) ep.Port = 3551;
    return ep;
}

std::wstring Widen(const std::string& s) {
    return std::wstring(s.begin(), s.end());
}

// Minimal WinHTTP client: returns the HTTP status code (0 on transport error).
DWORD HttpRequest(const Endpoint& ep, const std::string& method, const std::string& path,
                  const std::string& body, std::string* out_body, int timeout_ms) {
    (void)timeout_ms;
    HINTERNET session = WinHttpOpen(L"ProjectR-E2E/1.0", WINHTTP_ACCESS_TYPE_NO_PROXY,
                                    WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) return 0;
    HINTERNET connect = WinHttpConnect(session, Widen(ep.Host).c_str(), ep.Port, 0);
    if (!connect) {
        WinHttpCloseHandle(session);
        return 0;
    }
    HINTERNET request = WinHttpOpenRequest(connect, Widen(method).c_str(), Widen(path).c_str(), nullptr,
                                           WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, 0);
    if (!request) {
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        return 0;
    }
    const wchar_t* headers = body.empty() ? nullptr : L"Content-Type: application/json\r\n";
    const DWORD headers_len = headers ? static_cast<DWORD>(-1) : 0;
    BOOL ok = WinHttpSendRequest(request, headers, headers_len,
                                 body.empty() ? nullptr : const_cast<char*>(body.data()),
                                 static_cast<DWORD>(body.size()), static_cast<DWORD>(body.size()), 0);
    DWORD status = 0;
    if (ok) ok = WinHttpReceiveResponse(request, nullptr);
    if (ok) {
        DWORD status_size = sizeof(status);
        if (!WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, nullptr,
                                 &status, &status_size, nullptr)) {
            status = 0;
        }
        if (out_body) {
            out_body->clear();
            DWORD available = 0;
            while (WinHttpQueryDataAvailable(request, &available) && available > 0) {
                std::string chunk(available, '\0');
                DWORD read = 0;
                if (!WinHttpReadData(request, chunk.data(), available, &read) || read == 0) break;
                out_body->append(chunk.data(), read);
            }
        }
    }
    WinHttpCloseHandle(request);
    WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return ok ? status : 0;
}

std::string JsonStringField(const std::string& json, const std::string& key) {
    const std::string pattern = "\"" + key + "\":\"";
    const size_t start = json.find(pattern);
    if (start == std::string::npos) return "";
    size_t pos = start + pattern.size();
    std::string out;
    while (pos < json.size() && json[pos] != '"') {
        if (json[pos] == '\\' && pos + 1 < json.size()) ++pos;
        out.push_back(json[pos]);
        ++pos;
    }
    return out;
}

std::vector<std::string> SplitLines(const std::string& body) {
    std::vector<std::string> out;
    size_t start = 0;
    while (start <= body.size()) {
        const size_t nl = body.find('\n', start);
        if (nl == std::string::npos) {
            out.push_back(body.substr(start));
            break;
        }
        out.push_back(body.substr(start, nl - start));
        start = nl + 1;
    }
    return out;
}

void AppendU32(std::vector<uint8_t>& out, uint32_t v) {
    out.push_back(static_cast<uint8_t>(v & 0xFF));
    out.push_back(static_cast<uint8_t>((v >> 8) & 0xFF));
    out.push_back(static_cast<uint8_t>((v >> 16) & 0xFF));
    out.push_back(static_cast<uint8_t>((v >> 24) & 0xFF));
}

uint32_t ReadU32(const uint8_t* p) {
    return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) |
           (static_cast<uint32_t>(p[2]) << 16) | (static_cast<uint32_t>(p[3]) << 24);
}

// Same wire header as gameserver_net.cpp: 'P' 'R' version type u32 seq u32 player.
std::vector<uint8_t> BuildDatagram(NetMessageType type, uint32_t seq, uint32_t player_id, const std::string& body) {
    std::vector<uint8_t> out;
    out.reserve(12 + body.size());
    out.push_back('P');
    out.push_back('R');
    out.push_back(1);
    out.push_back(static_cast<uint8_t>(type));
    AppendU32(out, seq);
    AppendU32(out, player_id);
    out.insert(out.end(), body.begin(), body.end());
    return out;
}

uint16_t PickFreeUdpPort() {
    WSADATA wsa{};
    if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) return 7787;
    uint16_t port = 7787;
    const SOCKET sock = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (sock != INVALID_SOCKET) {
        sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_port = 0;
        addr.sin_addr.s_addr = htonl(INADDR_ANY);
        if (bind(sock, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == 0) {
            sockaddr_in bound{};
            int len = sizeof(bound);
            if (getsockname(sock, reinterpret_cast<sockaddr*>(&bound), &len) == 0 && bound.sin_port != 0) {
                port = ntohs(bound.sin_port);
            }
        }
        closesocket(sock);
    }
    return port;
}

std::string PlatformForClient(int index) {
    static const char* kPlatforms[] = {"xbox_series", "ps5", "linux_steam_deck", "mac_apple_silicon"};
    return kPlatforms[index % 4];
}

// UDP test client. Works over real sockets (online) or in-memory datagrams (offline).
class TestClient {
public:
    TestClient(bool offline, uint16_t port, std::string account, std::string platform,
               std::string display_name = "")
        : offline_(offline), port_(port), account_(std::move(account)), platform_(std::move(platform)),
          display_(std::move(display_name)) {}

    ~TestClient() { Close(); }

    void Close() {
        if (sock_ != INVALID_SOCKET) {
            closesocket(sock_);
            sock_ = INVALID_SOCKET;
        }
    }

    uint32_t PlayerId() const { return player_id_; }
    const std::string& Platform() const { return platform_; }
    const std::string& Account() const { return account_; }
    bool Authorized() const {
        const NetPlayer* p = GameServerNet::Instance().FindPlayer(player_id_);
        return p && p->Connected && p->Authorized;
    }
    bool IsHost() const {
        const NetPlayer* p = GameServerNet::Instance().FindPlayer(player_id_);
        return p && p->Host;
    }

    bool Connect(std::string* err) {
        if (!offline_) {
            WSADATA wsa{};
            WSAStartup(MAKEWORD(2, 2), &wsa);
            sock_ = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
            if (sock_ == INVALID_SOCKET) {
                if (err) *err = "socket() failed";
                return false;
            }
            DWORD timeout_ms = 1500;
            setsockopt(sock_, SOL_SOCKET, SO_RCVTIMEO, reinterpret_cast<const char*>(&timeout_ms), sizeof(timeout_ms));
            server_ = sockaddr_in{};
            server_.sin_family = AF_INET;
            server_.sin_port = htons(port_);
            server_.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        }
        local_ = sockaddr_in{};
        local_.sin_family = AF_INET;
        local_.sin_port = htons(static_cast<unsigned short>(40000 + (std::rand() & 0x3FFF)));
        local_.sin_addr.s_addr = htonl(INADDR_LOOPBACK);

        // 1. Hello (account, display, key, platform).
        const std::string hello = account_ + "\n" +
                                  (display_.empty() ? ("E2E " + account_) : display_) +
                                  "\nE2EKEY\n" + platform_;
        if (!SendDatagram(NetMessageType::Hello, hello)) {
            if (err) *err = "Hello send failed";
            return false;
        }
        if (offline_) {
            const NetPlayer* p = GameServerNet::Instance().FindPlayerByAccount(account_);
            if (!p) {
                if (err) *err = "server did not register offline client";
                return false;
            }
            player_id_ = p->PlayerId;
        } else {
            std::string body;
            if (!WaitFor(NetMessageType::Welcome, "Welcome", &body)) {
                if (err) *err = "no Welcome reply";
                return false;
            }
            const auto lines = SplitLines(body);
            player_id_ = lines.size() > 1 ? static_cast<uint32_t>(std::atoi(lines[1].c_str())) : 0;
            if (player_id_ == 0) {
                if (err) *err = "Welcome had no player id";
                return false;
            }
        }

        // 2. Login.
        if (!SendDatagram(NetMessageType::Login, "token\nprojectr_e2e_" + account_)) {
            if (err) *err = "Login send failed";
            return false;
        }
        if (!offline_ && !WaitFor(NetMessageType::Ack, "Login", nullptr)) {
            if (err) *err = "no Login ack";
            return false;
        }

        // 3. Join.
        if (!SendDatagram(NetMessageType::Join, "Join\nPlaylist_DefaultSolo\nE2EKEY")) {
            if (err) *err = "Join send failed";
            return false;
        }
        if (!offline_ && !WaitFor(NetMessageType::Ack, "Join", nullptr)) {
            if (err) *err = "no Join ack";
            return false;
        }
        return Authorized();
    }

    bool TriggerEvent(const std::string& event_name, std::string* err) {
        if (!SendDatagram(NetMessageType::HostCommand, "HostCommand\nevent\n" + event_name)) {
            if (err) *err = "HostCommand send failed";
            return false;
        }
        if (!offline_) {
            std::string body;
            if (!WaitFor(NetMessageType::Control, "Event", &body)) {
                if (err) *err = "no Event broadcast";
                return false;
            }
            if (body.find("\n1") == std::string::npos && body.size() >= 2 &&
                body.compare(body.size() - 1, 1, "1") != 0) {
                if (err) *err = "event was rejected by the server";
                return false;
            }
        }
        return true;
    }

    void Disconnect() {
        if (!offline_) SendDatagram(NetMessageType::Disconnect, "bye");
        GameServerNet::Instance().HandleDisconnect(player_id_);
        Close();
    }

private:
    bool SendDatagram(NetMessageType type, const std::string& body) {
        const std::vector<uint8_t> dg = BuildDatagram(type, seq_++, player_id_, body);
        if (offline_) {
            return GameServerNet::Instance().ProcessIncomingDatagram(dg.data(), dg.size(), local_);
        }
        const int sent = sendto(sock_, reinterpret_cast<const char*>(dg.data()), static_cast<int>(dg.size()), 0,
                                reinterpret_cast<const sockaddr*>(&server_), sizeof(server_));
        return sent == static_cast<int>(dg.size());
    }

    bool WaitFor(NetMessageType type, const std::string& prefix, std::string* out_body) {
        for (int attempt = 0; attempt < 12; ++attempt) {
            uint8_t buffer[4096]{};
            sockaddr_in from{};
            int from_len = sizeof(from);
            const int got = recvfrom(sock_, reinterpret_cast<char*>(buffer), sizeof(buffer), 0,
                                     reinterpret_cast<sockaddr*>(&from), &from_len);
            if (got < 12) continue;
            if (buffer[0] != 'P' || buffer[1] != 'R') continue;
            if (buffer[3] != static_cast<uint8_t>(type)) continue;
            std::string body(reinterpret_cast<const char*>(buffer + 12), static_cast<size_t>(got - 12));
            if (!prefix.empty() && body.rfind(prefix, 0) != 0) continue;
            if (out_body) *out_body = body;
            return true;
        }
        return false;
    }

    bool offline_ = false;
    uint16_t port_ = 0;
    SOCKET sock_ = INVALID_SOCKET;
    sockaddr_in server_{};
    sockaddr_in local_{};
    uint32_t seq_ = 0;
    uint32_t player_id_ = 0;
    std::string account_;
    std::string platform_;
    std::string display_;
};

} // namespace

E2EResult RunE2ETest(const E2EOptions& options) {
    E2EResult result;
    std::ostringstream report;
    int passed = 0, failed = 0, skipped = 0;
    auto pass = [&](const std::string& name, const std::string& detail) {
        ++passed;
        report << "[PASS] " << name << ": " << detail << "\n";
    };
    auto fail = [&](const std::string& name, const std::string& detail) {
        ++failed;
        report << "[FAIL] " << name << ": " << detail << "\n";
    };
    auto skip = [&](const std::string& name, const std::string& detail) {
        ++skipped;
        report << "[SKIP] " << name << ": " << detail << "\n";
    };
    report << "ProjectR e2e test (" << (options.Offline ? "offline" : "online") << " mode)\n";

    const Endpoint backend = ParseEndpoint(options.BackendAddr);
    PROCESS_INFORMATION backend_pi{};
    bool launched_backend = false;

    // ---- 1. Backend launch + /health ----------------------------------------
    if (options.Offline) {
        skip("backend", "offline mode");
    } else {
        if (!options.BackendExe.empty()) {
            STARTUPINFOA si{};
            si.cb = sizeof(si);
            std::string cmdline = "\"" + options.BackendExe + "\"";
            std::vector<char> mutable_cmd(cmdline.begin(), cmdline.end());
            mutable_cmd.push_back('\0');
            if (CreateProcessA(nullptr, mutable_cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si,
                               &backend_pi)) {
                launched_backend = true;
            }
        }
        bool healthy = false;
        for (int attempt = 0; attempt < 60; ++attempt) {
            if (HttpRequest(backend, "GET", "/health", "", nullptr, 250) == 200) {
                healthy = true;
                break;
            }
            Sleep(250);
        }
        if (healthy) pass("backend", "GET /health returned 200 at " + backend.Host + ":" + std::to_string(backend.Port));
        else fail("backend", "GET /health did not return 200");
    }

    // ---- 2. Auth -------------------------------------------------------------
    if (options.Offline) {
        skip("auth", "offline mode");
    } else {
        std::string body;
        const DWORD status = HttpRequest(backend, "POST", "/account/api/oauth/token", "{}", &body, 5000);
        if (status == 200 && body.find("access_token") != std::string::npos) {
            pass("auth", "OAuth token issued for " + JsonStringField(body, "account_id"));
        } else {
            fail("auth", "POST /account/api/oauth/token returned " + std::to_string(status));
        }
    }

    // ---- 3. Party join -------------------------------------------------------
    if (options.Offline) {
        skip("party", "offline mode");
    } else {
        std::string body;
        const std::string leader = "e2e_host";
        const std::string member = "e2e_guest";
        const std::string create_body = "{\"accountId\":\"" + leader + "\",\"config\":{\"joinability\":\"OPEN\"}}";
        DWORD status = HttpRequest(backend, "POST", "/party/api/v1/Fortnite/parties", create_body, &body, 5000);
        const std::string party_id = JsonStringField(body, "id");
        if (status == 200 && !party_id.empty()) {
            const DWORD join_status = HttpRequest(backend, "POST",
                                                  "/party/api/v1/Fortnite/parties/" + party_id + "/members/" + member + "/join",
                                                  "{}", &body, 5000);
            if (join_status == 200 && body.find(member) != std::string::npos) {
                pass("party", leader + " + " + member + " joined party " + party_id);
            } else {
                fail("party", "party join returned " + std::to_string(join_status));
            }
        } else {
            fail("party", "party create returned " + std::to_string(status));
        }
    }

    // ---- 4. Hardware scaler probe -------------------------------------------
    {
        auto& scaler = HardwareScaler::Instance();
        scaler.ResetForTests();
        scaler.RegisterClientPlatform("xbox_series");
        scaler.RegisterClientPlatform("ps5");
        scaler.SetActivePlayerCount(2);
        const PerformanceSettings ps = scaler.Current();
        const bool ok = ps.Tier == HardwareTier::CurrentConsole && ps.TickRateHz <= 60.0 && ps.CullDistance > 0.0;
        if (ok) {
            pass("hardware-scaling", "console session uses profile '" + ps.ProfileName + "' at " +
                                         std::to_string(static_cast<int>(ps.TickRateHz + 0.5)) + " Hz, cull " +
                                         std::to_string(static_cast<int>(ps.CullDistance)));
        } else {
            fail("hardware-scaling", "unexpected profile '" + ps.ProfileName + "' tier " +
                                         std::to_string(static_cast<int>(ps.Tier)));
        }
        scaler.ResetForTests();
        scaler.RegisterClientPlatform("virtual_machine");
        scaler.SetActivePlayerCount(2);
        const PerformanceSettings vm = scaler.Current();
        const bool vm_ok = vm.Tier == HardwareTier::VirtualMachine && vm.ProfileName == "vm" &&
                           vm.TickRateHz <= 45.0 && vm.CullDistance > 0.0;
        if (vm_ok) {
            pass("hardware-scaling-vm", "virtual machine session uses profile '" + vm.ProfileName + "' at " +
                                            std::to_string(static_cast<int>(vm.TickRateHz + 0.5)) + " Hz, cull " +
                                            std::to_string(static_cast<int>(vm.CullDistance)));
        } else {
            fail("hardware-scaling-vm", "unexpected profile '" + vm.ProfileName + "' tier " +
                                            std::to_string(static_cast<int>(vm.Tier)));
        }
        scaler.ResetForTests();
        scaler.ConfigureFromEnvironment();
    }

    // ---- 4b. Version pack integration ---------------------------------------
    {
        auto& manager = GameModeManager::Instance();
        const std::string previous_version = manager.CurrentBuildVersion();
        const std::string previous_playlist = manager.CurrentPlaylist();
        const bool previous_explicit = manager.PlaylistExplicit();
        manager.SetBuildVersion("44.10");
        const VersionPackInfo pack = VersionPackStore::Instance().Current();
        const bool registry_has_default =
            !pack.DefaultPlaylist.empty() && PlaylistRegistry::Instance().Find(pack.DefaultPlaylist) != nullptr;
        // An explicit playlist (PROJECTR_PLAYLIST or SetPlaylist) stays active by design.
        const bool playlist_applied = previous_explicit
                                          ? manager.CurrentPlaylist() == previous_playlist
                                          : manager.CurrentPlaylist() == pack.DefaultPlaylist;
        if (pack.Loaded && pack.Exact && pack.Version == "44.10" && pack.SeasonNum == 44 &&
            registry_has_default && playlist_applied && !pack.Playlists.empty()) {
            pass("version-pack", "44.10 pack loaded from " + pack.FilePath + " (default " +
                                     pack.DefaultPlaylist + ", " +
                                     std::to_string(pack.Playlists.size()) + " playlists, engine " +
                                     pack.EngineLabel + ")");
        } else if (!pack.Loaded) {
            skip("version-pack", "44.10.json not found (run from the repo/bundle folder or set PROJECTR_VERSION_PACKS_DIR)");
        } else {
            fail("version-pack", "loaded=" + std::string(pack.Loaded ? "yes" : "no") + " exact=" +
                                     std::string(pack.Exact ? "yes" : "no") + " version='" + pack.Version +
                                     "' default='" + pack.DefaultPlaylist + "' current='" +
                                     manager.CurrentPlaylist() + "' registry=" +
                                     std::string(registry_has_default ? "yes" : "no"));
        }
        manager.SetBuildVersion(previous_version);
        if (previous_explicit) manager.SetPlaylist(previous_playlist);
    }

    // ---- 4c. Auto-update manifest + sandbox command parsing ------------------
    {
        auto& manager = GameModeManager::Instance();
        const std::string sample_manifest = R"({
          "schema": 1,
          "updatedAt": "2026-01-01T00:00:00Z",
          "buildVersion": "45.00",
          "cosmetics": [
            {"id":"CID_Sandbox_Hero","name":"CID_Sandbox_Hero","kind":"AthenaCharacter","templateId":"AthenaCharacter:CID_Sandbox_Hero","path":"/Game/Athena/Items/Cosmetics/Characters/CID_Sandbox_Hero.CID_Sandbox_Hero","source":"test"},
            {"id":"BID_Sandbox_Back","name":"BID_Sandbox_Back","kind":"AthenaBackpack","templateId":"AthenaBackpack:BID_Sandbox_Back","path":"","source":"test"}
          ],
          "passes": [{"id":"AthenaSeasonItemDefinition_S45","name":"AthenaSeasonItemDefinition_S45","kind":"AthenaSeasonItemDefinition","source":"test"}],
          "storefront": [{"id":"Offer_Sandbox_Bundle","name":"Offer_Sandbox_Bundle","kind":"FortCatalogOffer","source":"test"}],
          "gameplay": {
            "weapons": [
              {"id":"WID_Sandbox_Rifle","name":"WID_Sandbox_Rifle","kind":"FortWeaponRangedItemDefinition","templateId":"AthenaWeapon:WID_Sandbox_Rifle","path":"/Game/Weapons/WID_Sandbox_Rifle.WID_Sandbox_Rifle","source":"test"},
              {"id":"WID_Sandbox_Shotgun","name":"WID_Sandbox_Shotgun","kind":"FortWeaponRangedItemDefinition","source":"test"}
            ],
            "bots": [{"id":"Bot_Sandbox","name":"Bot_Sandbox","kind":"FortAthenaAIBotCustomizationData","source":"test"}],
            "bosses": [{"id":"Boss_Sandbox","name":"Boss_Sandbox","kind":"FortAthenaAIBotCustomizationData","source":"test"}],
            "vehicles": [{"id":"Vehicle_Sandbox","name":"Vehicle_Sandbox","kind":"FortAthenaVehicle","source":"test"}],
            "sidekicks": [{"id":"Sidekick_Sandbox","name":"Sidekick_Sandbox","kind":"FortSidekick","source":"test"}],
            "abilities": [{"id":"Athena_Wingsuit","name":"Athena_Wingsuit","kind":"FortGameplayAbility","source":"test"}]
          },
          "counts": {"cosmetics":2,"passes":1,"storefront":1,"weapons":2,"bots":1,"bosses":1,"vehicles":1,"sidekicks":1,"abilities":1,"total":11}
        })";
        AutoUpdateManifest parsed;
        const bool parsed_ok = AutoUpdateManifestStore::ParseManifestJson(sample_manifest, parsed);
        auto& manifest_store = AutoUpdateManifestStore::Instance();
        const bool loaded = parsed_ok && manifest_store.ReloadFromJson(sample_manifest, "e2e");
        AutoAsset weapon_hit;
        const bool weapon_found = loaded && manifest_store.FindAsset(AutoAssetCategory::Weapons, "WID_Sandbox_Rifle", weapon_hit);
        if (parsed_ok && parsed.BuildVersion == "45.00" && parsed.Count(AutoAssetCategory::Cosmetics) == 2 &&
            parsed.Count(AutoAssetCategory::Passes) == 1 && parsed.Count(AutoAssetCategory::Storefront) == 1 &&
            parsed.Count(AutoAssetCategory::Weapons) == 2 && parsed.Count(AutoAssetCategory::Sidekicks) == 1 &&
            parsed.TotalCount() == 11 && loaded && weapon_found &&
            weapon_hit.TemplateId == "AthenaWeapon:WID_Sandbox_Rifle") {
            pass("sandbox-manifest", "parsed build 45.00 manifest: 11 indexed assets, weapon lookup by id/template OK");
        } else {
            fail("sandbox-manifest", "parse/load/lookup failed");
        }

        auto& sandbox = Sandbox::Instance();
        WeaponModSettings mods;
        std::string mod_error;
        const bool mods_ok = Sandbox::ParseWeaponModArgs("1.5 2.5 1 0", mods, mod_error) &&
                             mods.FireRateMult == 1.5 && mods.DamageMult == 2.5 && mods.NoRecoil && !mods.NoSpread &&
                             !Sandbox::ParseWeaponModArgs("bad args", mods, mod_error);
        const bool list_ok = sandbox.Execute("listassets", "weapons WID_Sandbox");
        const std::vector<std::string> listed = sandbox.LastAssets();
        const bool list_match = list_ok && listed.size() == 2 &&
                                std::find(listed.begin(), listed.end(), "WID_Sandbox_Rifle") != listed.end() &&
                                std::find(listed.begin(), listed.end(), "WID_Sandbox_Shotgun") != listed.end();
        const bool not_in_game_give = !sandbox.Execute("giveweapon", "WID_Sandbox_Rifle 2") &&
                                      sandbox.LastMessage().find("not in-game") != std::string::npos;
        const bool not_in_game_mod = !sandbox.Execute("modweapon", "1.5 2.5 1 0") &&
                                     sandbox.LastMessage().find("not in-game") != std::string::npos;
        const bool invalid_category = !sandbox.Execute("listassets", "not_a_category");
        const bool helpers_ok = mods_ok && list_match && not_in_game_give && not_in_game_mod && invalid_category &&
                                !sandbox.Execute("modweapon", "bad args");
        if (helpers_ok) {
            pass("sandbox-commands", "manifest listassets (2 filtered weapons), modweapon parser, safe not-in-game failures");
        } else {
            fail("sandbox-commands", std::string("mods=") + (mods_ok ? "yes" : "no") +
                                         " list=" + (list_match ? "yes" : "no") +
                                         " give_fail=" + (not_in_game_give ? "yes" : "no") +
                                         " mod_fail=" + (not_in_game_mod ? "yes" : "no") +
                                         " msg='" + sandbox.LastMessage() + "'");
        }

        const bool god_on = sandbox.Execute("god", "1") && sandbox.IsGodMode();
        const bool god_off = sandbox.Execute("god", "0") && !sandbox.IsGodMode();
        const bool inf_on = sandbox.Execute("infammo", "1") && sandbox.InfiniteAmmo();
        const bool inf_off = sandbox.Execute("infammo", "0") && !sandbox.InfiniteAmmo();
        const bool instant_on = sandbox.Execute("instantreload", "1") && sandbox.InstantReload();
        const bool instant_off = sandbox.Execute("instantreload", "0") && !sandbox.InstantReload();
        const bool gravity_ok = sandbox.Execute("setgravity", "0.35") &&
                                std::fabs(manager.Runtime().GravityScale - 0.35) < 0.0001;
        const bool timescale_ok = sandbox.Execute("timescale", "2.0") &&
                                  std::fabs(manager.Runtime().TimeScale - 2.0) < 0.0001;
        const bool storm_ok = sandbox.Execute("skiptostorm", "5") && manager.Runtime().StormPhase == 5;
        const bool freeze_on = sandbox.Execute("botsfreeze", "1") && sandbox.BotsFrozen();
        const bool freeze_off = sandbox.ExecuteLine("!cheatscript timescale 1.0; botsfreeze 0; setgravity 1.0") &&
                                !sandbox.BotsFrozen() && std::fabs(manager.Runtime().TimeScale - 1.0) < 0.0001 &&
                                std::fabs(manager.Runtime().GravityScale - 1.0) < 0.0001;
        const bool toggles_ok = god_on && god_off && inf_on && inf_off && instant_on && instant_off &&
                                gravity_ok && timescale_ok && storm_ok && freeze_on && freeze_off;
        if (toggles_ok) {
            pass("sandbox-toggles", "god/infammo/instantreload/setgravity/timescale/skiptostorm/botsfreeze + cheatscript line");
        } else {
            fail("sandbox-toggles", std::string("god=") + (god_on && god_off ? "ok" : "bad") +
                                        " ammo=" + (inf_on && inf_off ? "ok" : "bad") +
                                        " reload=" + (instant_on && instant_off ? "ok" : "bad") +
                                        " gravity=" + (gravity_ok ? "ok" : "bad") +
                                        " timescale=" + (timescale_ok ? "ok" : "bad") +
                                        " storm=" + (storm_ok ? "ok" : "bad") +
                                        " freeze=" + (freeze_on && freeze_off ? "ok" : "bad"));
        }
        // Restore test state so later steps start from defaults.
        sandbox.ResetForMatch();
        manager.ResetMatchRuntime();
        manifest_store.Clear();
    }

    // ---- 4d. Reflection memory guard and live probe status ------------------
    {
        auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
        int local = 0x2468;
        int out = 0;
        const bool rejects_bad = !resolver.IsReadable(reinterpret_cast<const void*>(0x10), sizeof(int)) &&
                                 !resolver.ReadBytes(reinterpret_cast<const void*>(0x10), &out, sizeof(out));
        const bool reads_stack = resolver.ReadBytes(&local, &out, sizeof(out)) && out == 0x2468;
        const int next = 0x1357;
        const bool writes_stack = resolver.WriteBytes(&out, &next, sizeof(next)) && out == 0x1357;
        const std::string status = resolver.ReflectionStatusJson();
        const bool status_ok = status.find("\"initialized\"") != std::string::npos &&
                               status.find("\"gObjects\"") != std::string::npos &&
                               status.find("\"gNames\"") != std::string::npos &&
                               status.find("\"processEvent\"") != std::string::npos &&
                               status.find("\"objectLayout\"") != std::string::npos;
        if (rejects_bad && reads_stack && writes_stack && status_ok) {
            pass("memory-guard", "SEH-safe reads reject bad pointers, round-trip stack memory, reflection status JSON present");
        } else {
            fail("memory-guard", std::string("reject=") + (rejects_bad ? "yes" : "no") +
                                       " read=" + (reads_stack ? "yes" : "no") +
                                       " write=" + (writes_stack ? "yes" : "no") +
                                       " status=" + (status_ok ? "yes" : "no"));
        }
        const bool initialized = resolver.IsInitialized();
        if (initialized) {
            pass("reflection-runtime", "GObjects=" + status);
        } else {
            skip("reflection-runtime", "no live UE process image in this harness; probes stay safely uninitialized");
        }
    }

    // ---- 5. Match connection: server + 2 clients -----------------------------
    const int clients = std::max(2, std::min(options.ClientCount, 4));
    uint16_t udp_port = options.UdpPort;
    bool started_game_server = false;
    if (!options.Offline) {
        if (udp_port == 0) udp_port = PickFreeUdpPort();
        GameModeManager::Instance().Start(udp_port, 60);
        started_game_server = true;
        Sleep(150);
    } else {
        if (udp_port == 0) udp_port = 7787;
    }

    std::vector<TestClient*> test_clients;
    bool connected_all = true;
    std::string connect_error;
    for (int i = 0; i < clients; ++i) {
        const std::string account = i == 0 ? "e2e_host" : ("e2e_guest_" + std::to_string(i));
        const std::string display = i == 0 ? "[EPIC] carmiela" : ("E2E " + account);
        auto* client = new TestClient(options.Offline, udp_port, account, PlatformForClient(i), display);
        std::string err;
        if (!client->Connect(&err)) {
            connected_all = false;
            connect_error = account + ": " + (err.empty() ? "connect failed" : err);
            test_clients.push_back(client);
            break;
        }
        test_clients.push_back(client);
    }

    const size_t server_players = GameServerNet::Instance().PlayerCount();
    if (connected_all && server_players >= static_cast<size_t>(clients) && test_clients[0]->IsHost() &&
        test_clients[1]->Authorized()) {
        pass("match-connection", std::to_string(clients) + " clients Hello/Login/Join on UDP port " +
                                     std::to_string(udp_port) + " (host " + test_clients[0]->Account() + " " +
                                     test_clients[0]->Platform() + ", guest " + test_clients[1]->Platform() + ")");
    } else if (connected_all) {
        fail("match-connection", "server reports " + std::to_string(server_players) + " players, expected " +
                                     std::to_string(clients));
    } else {
        fail("match-connection", connect_error);
    }

    // ---- 5b. Two-client display-name propagation ----------------------------
    if (connected_all && server_players >= static_cast<size_t>(clients)) {
        // FindPlayerByAccount returns a thread-local snapshot, so copy each name
        // before the next lookup overwrites that snapshot.
        std::string host_name;
        std::string guest_name;
        if (const NetPlayer* host = GameServerNet::Instance().FindPlayerByAccount("e2e_host")) {
            host_name = host->DisplayName;
        }
        if (const NetPlayer* guest = GameServerNet::Instance().FindPlayerByAccount("e2e_guest_1")) {
            guest_name = guest->DisplayName;
        }
        const bool names_ok = host_name == "[EPIC] carmiela" && guest_name == "E2E e2e_guest_1";
        if (names_ok) {
            pass("display-names", "host='" + host_name + "' guest='" + guest_name +
                                       "' across 2 connected clients");
        } else {
            fail("display-names", "host='" + host_name + "' guest='" + guest_name +
                                       "' (expected host='[EPIC] carmiela' guest='E2E e2e_guest_1')");
        }
    } else {
        skip("display-names", "clients not connected");
    }

    // ---- 6. Live event trigger ----------------------------------------------
    if (connected_all && test_clients.size() >= 2) {
        std::string err;
        const bool sent = test_clients[0]->TriggerEvent("travis_scott", &err);
        const std::string active = EventsManager::Instance().ActiveId();
        const MatchRuntime runtime = GameModeManager::Instance().Runtime();
        const bool gravity_ok = runtime.GravityScale < 0.5;
        if (sent && active == "travis_scott" && gravity_ok) {
            pass("live-event", "!event travis_scott -> " + EventsManager::Instance().ActiveName() +
                                   " (modifier " + EventsManager::Instance().ActiveModifier() + ", gravity " +
                                   std::to_string(runtime.GravityScale).substr(0, 4) + ")");
        } else {
            fail("live-event", "sent=" + std::string(sent ? "yes" : "no") + " active='" + active +
                                   "' gravity=" + std::to_string(runtime.GravityScale) +
                                   (err.empty() ? "" : " (" + err + ")"));
        }
    } else {
        fail("live-event", "clients not connected");
    }

    // ---- 7. Cleanup ----------------------------------------------------------
    for (TestClient* client : test_clients) {
        client->Disconnect();
        delete client;
    }
    if (started_game_server) {
        EventsManager::Instance().EndActive();
        GameModeManager::Instance().Stop();
    } else {
        EventsManager::Instance().EndActive();
    }
    if (launched_backend) {
        TerminateProcess(backend_pi.hProcess, 0);
        WaitForSingleObject(backend_pi.hProcess, 3000);
        CloseHandle(backend_pi.hProcess);
        if (backend_pi.hThread) CloseHandle(backend_pi.hThread);
    }

    result.StepsPassed = passed;
    result.StepsFailed = failed;
    result.StepsSkipped = skipped;
    result.Passed = failed == 0 && passed > 0;
    report << "Summary: " << passed << " passed, " << failed << " failed, " << skipped << " skipped -> "
           << (result.Passed ? "PASS" : "FAIL") << "\n";
    result.Report = report.str();
    return result;
}

} // namespace ProjectR::Server
