#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <ws2tcpip.h>

#include "gameserver_net.h"

#include "anticheat.h"
#include "bots.h"
#include "creative.h"
#include "display_name_roster.h"
#include "events.h"
#include "hardware_scaler.h"
#include "gameplay_modern.h"
#include "metaverse.h"
#include "npcs.h"
#include "playlist_registry.h"
#include "replays.h"
#include "sandbox.h"
#include "stw.h"
#include "ue_helpers.h"
#include "src/rpc/ProcessEventRpcBindings.h"
#include "src/security/SafetyHooks.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <sstream>

namespace ProjectR::Server {

namespace {

constexpr uint8_t kProtocolVersion = 1;
constexpr size_t kHeaderSize = 12; // 'P' 'R' + version + type + u32 sequence + u32 player_id

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

// Pushes the backend-verified display name into every live PlayerController /
// PlayerState for an account. Used on Hello/Login/Join, possession and spawn.
int HydrateControllersForAccount(const std::string& account_id, const std::string& display_name) {
    if (account_id.empty() || display_name.empty()) return 0;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized() && !r.InitializeRuntime()) return 0;
    const std::string wanted = Lower(account_id);
    int hydrated = 0;
    for (const char* cls_name : {"FortPlayerControllerAthena", "FortPlayerController"}) {
        for (ProjectR::UE::UObject* pc : r.FindObjectsByClass(cls_name, 128)) {
            if (!pc) continue;
            if (Lower(ProjectR::UE::ControllerAccountId(pc)) != wanted) continue;
            if (ProjectR::UE::HydratePlayerDisplayName(pc, display_name)) ++hydrated;
        }
    }
    return hydrated;
}

std::string Trim(const std::string& s) {
    size_t a = 0;
    size_t b = s.size();
    while (a < b && (s[a] == ' ' || s[a] == '\t' || s[a] == '\r' || s[a] == '\n')) ++a;
    while (b > a && (s[b - 1] == ' ' || s[b - 1] == '\t' || s[b - 1] == '\r' || s[b - 1] == '\n')) --b;
    return s.substr(a, b - a);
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

std::string FormatDouble(double v) {
    char buf[64]{};
    std::snprintf(buf, sizeof(buf), "%.4f", v);
    return buf;
}

// Append the same "%.4f" text directly into a reusable body buffer.
void AppendDouble(std::string& out, double v) {
    char buf[64]{};
    const int n = std::snprintf(buf, sizeof(buf), "%.4f", v);
    if (n > 0) out.append(buf, static_cast<size_t>(n < static_cast<int>(sizeof(buf)) ? n : static_cast<int>(sizeof(buf)) - 1));
}

uint32_t StableHash(const std::string& s) {
    uint32_t h = 2166136261u;
    for (unsigned char c : s) {
        h ^= c;
        h *= 16777619u;
    }
    return h;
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

double ElapsedNow() {
    return GameModeManager::Instance().Runtime().Elapsed;
}

ProjectR::Shield::Vec3 ToShieldVec(const FVector& v) {
    return ProjectR::Shield::Vec3{v.X, v.Y, v.Z};
}

FVector ServerRespawnLocation() {
    // Clients may request a respawn, but the server chooses the coordinates.
    return FVector(0.0, 0.0, 2500.0);
}

bool IsZeroEndpoint(const sockaddr_in& addr) {
    return addr.sin_addr.s_addr == 0 && addr.sin_port == 0;
}

// Bind a player account to its UDP endpoint (IP and port). In-process hook
// callers use an all-zero endpoint; a real network datagram never matches it.
bool SameEndpoint(const sockaddr_in& a, const sockaddr_in& b) {
    if (IsZeroEndpoint(a) || IsZeroEndpoint(b)) {
        return IsZeroEndpoint(a) && IsZeroEndpoint(b);
    }
    return a.sin_addr.s_addr == b.sin_addr.s_addr && a.sin_port == b.sin_port;
}

// Bounded JSON string escaping keeps a 99-bot roster inside one UDP datagram
// while preserving all cosmetic/loadout identifiers and display names.
std::string JsonEscape(const std::string& value, size_t max_len) {
    const size_t limit = std::min(value.size(), max_len);
    std::string out;
    out.reserve(limit + 8);
    for (size_t i = 0; i < limit; ++i) {
        const unsigned char c = static_cast<unsigned char>(value[i]);
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) {
                    char buf[8]{};
                    std::snprintf(buf, sizeof(buf), "\\u%04x", static_cast<unsigned int>(c));
                    out += buf;
                } else {
                    out.push_back(static_cast<char>(c));
                }
                break;
        }
    }
    return out;
}

std::string JsonStr(const std::string& value, size_t max_len) {
    return "\"" + JsonEscape(value, max_len) + "\"";
}

std::string BotWeaponId(const BotState& bot) {
    return bot.Cosmetics.WeaponId.empty() ? bot.WeaponId : bot.Cosmetics.WeaponId;
}

std::string BotToJson(const BotState& bot) {
    std::ostringstream os;
    os << "{\"id\":" << bot.Id
       << ",\"definition\":" << JsonStr(bot.Definition, 32)
       << ",\"displayName\":" << JsonStr(bot.DisplayName, 48)
       << ",\"team\":" << bot.TeamIndex
       << ",\"alive\":" << (bot.Alive ? "true" : "false")
       << ",\"health\":" << FormatDouble(bot.Health)
       << ",\"maxHealth\":" << FormatDouble(bot.MaxHealth)
       << ",\"x\":" << FormatDouble(bot.Location.X)
       << ",\"y\":" << FormatDouble(bot.Location.Y)
       << ",\"z\":" << FormatDouble(bot.Location.Z)
       << ",\"outfit\":" << JsonStr(bot.Cosmetics.OutfitId, 40)
       << ",\"backBling\":" << JsonStr(bot.Cosmetics.BackBlingId, 40)
       << ",\"pickaxe\":" << JsonStr(bot.Cosmetics.PickaxeId, 40)
       << ",\"glider\":" << JsonStr(bot.Cosmetics.GliderId, 40)
       << ",\"wrap\":" << JsonStr(bot.Cosmetics.WrapId, 40)
       << ",\"weapon\":" << JsonStr(BotWeaponId(bot), 48)
       << ",\"cosmeticRevision\":" << bot.CosmeticRevision
       << ",\"loadoutRevision\":" << bot.LoadoutRevision
       << ",\"alwaysRelevant\":" << (bot.AlwaysRelevant ? "true" : "false")
       << "}";
    return os.str();
}

std::string BotCosmeticUpdateJson(const BotState& bot) {
    std::ostringstream os;
    os << "{\"type\":\"BotCosmeticUpdate\",\"id\":" << bot.Id
       << ",\"displayName\":" << JsonStr(bot.DisplayName, 48)
       << ",\"outfit\":" << JsonStr(bot.Cosmetics.OutfitId, 48)
       << ",\"backBling\":" << JsonStr(bot.Cosmetics.BackBlingId, 48)
       << ",\"pickaxe\":" << JsonStr(bot.Cosmetics.PickaxeId, 48)
       << ",\"glider\":" << JsonStr(bot.Cosmetics.GliderId, 48)
       << ",\"wrap\":" << JsonStr(bot.Cosmetics.WrapId, 48)
       << ",\"weapon\":" << JsonStr(BotWeaponId(bot), 48)
       << ",\"cosmeticRevision\":" << bot.CosmeticRevision
       << ",\"loadoutRevision\":" << bot.LoadoutRevision
       << "}";
    return os.str();
}

std::string BotLoadoutUpdateJson(const BotState& bot) {
    std::ostringstream os;
    os << "{\"type\":\"BotLoadoutUpdate\",\"id\":" << bot.Id
       << ",\"displayName\":" << JsonStr(bot.DisplayName, 48)
       << ",\"weapon\":" << JsonStr(BotWeaponId(bot), 48)
       << ",\"outfit\":" << JsonStr(bot.Cosmetics.OutfitId, 48)
       << ",\"cosmeticRevision\":" << bot.CosmeticRevision
       << ",\"loadoutRevision\":" << bot.LoadoutRevision
       << "}";
    return os.str();
}

} // namespace

GameServerNet& GameServerNet::Instance() {
    static GameServerNet inst;
    return inst;
}

bool GameServerNet::Start(uint16_t udp_port) {
    const uint16_t port = udp_port ? udp_port : 7777;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Running_) return true;
    }
    WSADATA wsa{};
    if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) return false;
    const SOCKET sock = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (sock == INVALID_SOCKET) {
        WSACleanup();
        return false;
    }
    sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(INADDR_ANY); // loopback and private LAN clients
    if (bind(sock, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == SOCKET_ERROR) {
        closesocket(sock);
        WSACleanup();
        return false;
    }
    unsigned long nonblocking = 1;
    ioctlsocket(sock, FIONBIO, &nonblocking);
    char key[96]{};
    const DWORD key_len = GetEnvironmentVariableA("PROJECTR_MATCH_KEY", key, static_cast<DWORD>(sizeof(key)));
    bool duplicate_start = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Running_) {
            // Another Start call committed while this call was binding. Drop
            // this call's socket and WSA reference instead of leaking both.
            duplicate_start = true;
        } else {
            Port_ = port;
            Socket_ = sock;
            Running_ = true;
            Players_.clear();
            NextPlayerId_ = 1;
            DatagramsReceived_ = 0;
            DatagramsSent_ = 0;
            bot_replication_cache_.clear();
            bot_roster_seeded_ = false;
            last_elimination_key_.clear();
            last_elimination_time_ = -1000.0;
            victory_notified_ = false;
            if (key_len > 0 && key_len < static_cast<DWORD>(sizeof(key))) MatchKey_ = key;
        }
    }
    if (duplicate_start) {
        closesocket(sock);
        WSACleanup();
        return true;
    }
    InstallReflectionHooks();
    return true;
}

void GameServerNet::Stop() {
    SOCKET sock = INVALID_SOCKET;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!Running_) return;
        Running_ = false;
        sock = Socket_;
                    Socket_ = INVALID_SOCKET;
            Players_.clear();
            bot_replication_cache_.clear();
            bot_roster_seeded_ = false;
            last_elimination_key_.clear();
            last_elimination_time_ = -1000.0;
            victory_notified_ = false;
        }

    if (sock != INVALID_SOCKET) {
        closesocket(sock);
    }
    WSACleanup();
}

bool GameServerNet::IsRunning() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Running_;
}

uint16_t GameServerNet::Port() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Port_;
}

std::string GameServerNet::MatchKey() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return MatchKey_;
}

void GameServerNet::SetMatchKey(const std::string& key) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!key.empty()) MatchKey_ = key;
}

uint32_t GameServerNet::AllocatePlayerIdLocked() {
    return NextPlayerId_++;
}

NetPlayer* GameServerNet::FindPlayerLocked(uint32_t player_id) {
    for (auto& p : Players_) {
        if (p.PlayerId == player_id) return &p;
    }
    return nullptr;
}

bool GameServerNet::SendTo(const sockaddr_in& addr, const std::vector<uint8_t>& payload) {
    SOCKET sock = INVALID_SOCKET;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        sock = Socket_;
    }
    if (sock == INVALID_SOCKET) return false;
    const int sent = sendto(sock, reinterpret_cast<const char*>(payload.data()),
                            static_cast<int>(payload.size()), 0, reinterpret_cast<const sockaddr*>(&addr),
                            sizeof(addr));
    if (sent > 0) {
        std::lock_guard<std::mutex> lock(Mutex_);
        ++DatagramsSent_;
        return true;
    }
    return false;
}

void GameServerNet::SendMessage(NetPlayer& player, NetMessageType type, const std::string& body) {
    uint32_t sequence = 0;
    sockaddr_in addr = player.Addr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (NetPlayer* stored = FindPlayerLocked(player.PlayerId)) {
            sequence = ++stored->OutSequence;
            addr = stored->Addr;
        } else {
            sequence = ++player.OutSequence;
        }
    }
    std::vector<uint8_t> packet;
    packet.reserve(kHeaderSize + body.size());
    packet.push_back('P');
    packet.push_back('R');
    packet.push_back(kProtocolVersion);
    packet.push_back(static_cast<uint8_t>(type));
    AppendU32(packet, sequence);
    AppendU32(packet, player.PlayerId);
    packet.insert(packet.end(), body.begin(), body.end());
    SendTo(addr, packet);
}

void GameServerNet::Broadcast(NetMessageType type, const std::string& body, uint32_t except_player) {
    std::vector<NetPlayer> targets;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        targets.reserve(Players_.size());
        for (auto& p : Players_) {
            if (p.Connected && p.PlayerId != except_player) targets.push_back(p);
        }
    }
    for (auto& target : targets) {
        SendMessage(target, type, body);
    }
}

uint32_t GameServerNet::HandleHello(const std::string& account_id, const std::string& display_name,
                                    const std::string& custom_key, const sockaddr_in& from,
                                    const std::string& platform) {
    const std::string account = account_id.empty() ? ("guest_" + std::to_string(StableHash(display_name))) : account_id;
    const std::string platform_id = Trim(platform).empty() ? "windows_pc" : Trim(platform);
    uint32_t id = 0;
    NetPlayer welcome;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* existing = nullptr;
        for (auto& p : Players_) {
            if (p.AccountId == account) {
                existing = &p;
                break;
            }
        }
        const std::string verified_display = SanitizeDisplayName(display_name, account);
        if (existing) {
            // Never let a different source take over an existing account id.
            // Legitimate re-registration from the same IP and port still works.
            if (!SameEndpoint(existing->Addr, from)) {
                return 0;
            }
            existing->Connected = true;
            existing->LastPacketTime = ElapsedNow();
            existing->HasValidPosition = false;
            existing->LastMoveTime = 0.0;
            existing->LastShotTime = -10.0;
            existing->PlatformId = platform_id;
            if (!Trim(display_name).empty() && !verified_display.empty() && verified_display != account) {
                existing->DisplayName = verified_display;
            }
            if (!custom_key.empty()) existing->CustomKey = custom_key;
            id = existing->PlayerId;
            welcome = *existing;
        } else {
            NetPlayer player;
            player.PlayerId = AllocatePlayerIdLocked();
            player.AccountId = account;
            player.DisplayName = verified_display;
            player.CustomKey = custom_key;
            player.Addr = from;
            player.Connected = true;
            player.Authorized = false;
            player.Host = Players_.empty();
            player.PlatformId = platform_id;
            player.ConnectedAt = ElapsedNow();
            player.LastPacketTime = ElapsedNow();
            player.TeamIndex = static_cast<int>(player.PlayerId);
            player.SquadId = player.TeamIndex;
            Players_.push_back(player);
            id = player.PlayerId;
            welcome = player;
        }
        if (MatchKey_ == "DEFAULT" && !custom_key.empty()) MatchKey_ = custom_key;
    }
    // Tell the shield layer which platform (and translation layer) this client uses.
    ServerShield::Instance().SetClientPlatform(account, platform_id);
    // Register the live Shield validator for this account. The first State
    // packet establishes the join spawn baseline.
    ProjectR::Security::GlobalSafetyHooks().shield.RegisterPlayer(
        account, welcome.DisplayName, false, ToShieldVec(welcome.Location), welcome.ShieldTick);
    std::ostringstream os;
    os << "Welcome\n" << welcome.PlayerId << "\n" << MatchKey() << "\n"
       << GameModeManager::Instance().CurrentPlaylist() << "\n" << (welcome.Host ? 1 : 0) << "\n"
       << welcome.TeamIndex << "\n" << welcome.SquadId;
    SendMessage(welcome, NetMessageType::Welcome, os.str());
    SendBotRoster(welcome);
    // Party/lobby roster and any already-spawned controller receive the exact
    // verified custom name (for example "Carmiela Custom").
    HydrateControllersForAccount(account, welcome.DisplayName);
    BroadcastPartyRoster();
    return id;
}

bool GameServerNet::HandleLogin(uint32_t player_id, const std::string& access_token) {
    if (Trim(access_token).empty()) return false;
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        player->Authorized = true;
        player->LastPacketTime = ElapsedNow();
        copy = *player;
    }
    SendMessage(copy, NetMessageType::Ack, "Login\n" + std::to_string(player_id));
    SendBotRoster(copy);
    HydrateControllersForAccount(copy.AccountId, copy.DisplayName);
    BroadcastPartyRoster();
    return true;
}

bool GameServerNet::HandleJoin(uint32_t player_id, const std::string& playlist_id, const std::string& custom_key) {
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player || !player->Connected) return false;
        // A keyed match rejects every non-matching Join, including an empty key.
        if (MatchKey_ != "DEFAULT" && custom_key != MatchKey_) return false;
        if (!custom_key.empty()) {
            player->CustomKey = custom_key;
            if (MatchKey_ == "DEFAULT") {
                MatchKey_ = custom_key;
                // Every player in a custom match is a member of the same server instance.
            }
        }
        if (!playlist_id.empty()) player->SelectedPlaylist = playlist_id;
        // Party members share a team; solo players get a unique team.
        if (!player->PartyId.empty()) {
            player->TeamIndex = static_cast<int>((StableHash(player->PartyId) % 400) + 1);
            player->SquadId = player->TeamIndex;
        } else if (player->TeamIndex == 0) {
            player->TeamIndex = static_cast<int>(player->PlayerId);
            player->SquadId = player->TeamIndex;
        }
        copy = *player;
    }
    if (!playlist_id.empty()) {
        GameModeManager::Instance().SetPlaylist(playlist_id);
    }
    std::ostringstream os;
    os << "Join\n" << copy.PlayerId << "\n" << copy.TeamIndex << "\n" << copy.SquadId << "\n"
       << MatchKey() << "\n" << copy.SelectedPlaylist;
    SendMessage(copy, NetMessageType::Ack, os.str());
    SendBotRoster(copy);
    HydrateControllersForAccount(copy.AccountId, copy.DisplayName);
    BroadcastPartyRoster();
    return true;
}

bool GameServerNet::HandleDisconnect(uint32_t player_id) {
    std::string account;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = std::find_if(Players_.begin(), Players_.end(),
                               [player_id](const NetPlayer& p) { return p.PlayerId == player_id; });
        if (it == Players_.end()) return false;
        account = it->AccountId;
        Players_.erase(it);
    }
    if (!account.empty()) {
        ProjectR::Security::GlobalSafetyHooks().shield.UnregisterPlayer(account);
    }
    return true;
}

// Sends the connected-player roster (playerId|account|displayName) to every
// client so lobby, party chat, voice and scoreboard UIs share one name source.
void GameServerNet::BroadcastPartyRoster() {
    std::vector<NetPlayer> targets;
    std::string body = "Roster";
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& p : Players_) {
            if (!p.Connected) continue;
            body += "\n" + RosterLine(p.PlayerId, p.AccountId, p.DisplayName);
            targets.push_back(p);
        }
    }
    if (targets.empty()) return;
    for (auto& target : targets) {
        SendMessage(target, NetMessageType::PartySync, body);
    }
}

bool GameServerNet::ProcessIncomingDatagram(const uint8_t* data, size_t len, const sockaddr_in& from) {
    if (!data || len < kHeaderSize) return false;
    if (data[0] != 'P' || data[1] != 'R') return false;
    const uint8_t type = data[3];
    const uint32_t sequence = ReadU32(data + 4);
    const uint32_t player_id = ReadU32(data + 8);
    const std::string body(reinterpret_cast<const char*>(data + kHeaderSize), len - kHeaderSize);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        ++DatagramsReceived_;
    }
    const std::vector<std::string> lines = SplitLines(body);
    const double now = ElapsedNow();

    // Bind every post-Hello packet to the exact source IP and port that
    // registered the player. This blocks spoofed State/HostCommand packets
    // from other LAN devices and from other sockets on the same host.
    if (type != static_cast<uint8_t>(NetMessageType::Hello)) {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        if (!SameEndpoint(from, player->Addr)) return false;
    }

    switch (static_cast<NetMessageType>(type)) {
        case NetMessageType::Hello: {
            // Hello body lines: account, display name, custom key, platform id
            // (optional 4th line; older clients fall back to windows_pc).
            const std::string account = lines.size() > 0 ? lines[0] : "";
            const std::string display = lines.size() > 1 ? lines[1] : "";
            const std::string key = lines.size() > 2 ? lines[2] : "";
            const std::string platform = lines.size() > 3 ? lines[3] : "";
            return HandleHello(account, display, key, from, platform) != 0;
        }
        case NetMessageType::Login: {
            const std::string token = lines.size() > 1 ? lines[1] : (lines.empty() ? "" : lines[0]);
            return HandleLogin(player_id, token);
        }
        case NetMessageType::Join: {
            const std::string playlist = lines.size() > 1 ? lines[1] : "";
            const std::string key = lines.size() > 2 ? lines[2] : "";
            return HandleJoin(player_id, playlist, key);
        }
        case NetMessageType::State: {
            // State lines: x, y, z, qx, qy, qz, qw, vx, vy, vz
            if (lines.size() < 10) return false;
            FVector position(std::atof(lines[0].c_str()), std::atof(lines[1].c_str()),
                             std::atof(lines[2].c_str()));
            FQuat rotation{};
            rotation.X = std::atof(lines[3].c_str());
            rotation.Y = std::atof(lines[4].c_str());
            rotation.Z = std::atof(lines[5].c_str());
            rotation.W = std::atof(lines[6].c_str());
            FVector velocity(std::atof(lines[7].c_str()), std::atof(lines[8].c_str()),
                             std::atof(lines[9].c_str()));
            {
                std::lock_guard<std::mutex> lock(Mutex_);
                NetPlayer* player = FindPlayerLocked(player_id);
                if (!player || !player->Connected) return false;
                if (!player->HasValidPosition) {
                    // First State after Hello/spawn establishes the server baseline.
                    player->HasValidPosition = true;
                    player->Location = position;
                    player->Rotation = rotation;
                    player->Velocity = velocity;
                    player->LastMoveTime = now;
                    player->LastPacketTime = now;
                    player->LastSequence = sequence;
                    ++player->ShieldTick;
                    ProjectR::Security::GlobalSafetyHooks().shield.SetPlayerPosition(
                        player->AccountId, ToShieldVec(position), player->ShieldTick);
                    return true;
                }
                const double delta = std::max(0.001, now - player->LastMoveTime);
                if (!ServerShield::Instance().ValidatePlayerMovement(player->AccountId, player->Location,
                                                                     position, delta)) {
                    // Rejected by the anti-cheat layer: keep the previous position.
                    player->LastPacketTime = now;
                    return false;
                }
                ProjectR::Shield::Vec3 corrected{};
                const auto action = ProjectR::Security::GlobalSafetyHooks().shield.ValidateMovement(
                    player->AccountId, ToShieldVec(position), ProjectR::Shield::MovementState::Vehicle,
                    delta, ++player->ShieldTick, corrected);
                if (action != ProjectR::Shield::EnforcementAction::Allow) {
                    // CorrectPosition / FlagForReview / RejectAction / KickPlayer all
                    // reject this movement packet and keep the last valid position.
                    player->LastPacketTime = now;
                    return false;
                }
                player->Location = position;
                player->Rotation = rotation;
                player->Velocity = velocity;
                player->LastMoveTime = now;
                player->LastPacketTime = now;
                player->LastSequence = sequence;
            }
            return true;
        }
        case NetMessageType::Ack:
        case NetMessageType::Ping: {
            std::lock_guard<std::mutex> lock(Mutex_);
            NetPlayer* player = FindPlayerLocked(player_id);
            if (!player) return false;
            player->LastAckTime = now;
            player->LastPacketTime = now;
            return true;
        }
        case NetMessageType::Chat: {
            const std::string text = lines.size() > 1 ? lines[1] : (lines.empty() ? "" : lines[0]);
            // Delulu proximity chat: messages only reach players within the voice radius.
            NetPlayer copy;
            {
                std::lock_guard<std::mutex> lock(Mutex_);
                NetPlayer* player = FindPlayerLocked(player_id);
                if (!player) return false;
                copy = *player;
            }
            const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
            std::string chat = "Chat\n" + std::to_string(copy.PlayerId) + "\n" + copy.DisplayName + "\n" + text;
            if (rules.VoiceRadiusUnits > 0.0) {
                std::vector<NetPlayer> targets;
                {
                    std::lock_guard<std::mutex> lock(Mutex_);
                    targets.reserve(Players_.size());
                    for (auto& p : Players_) {
                        if (!p.Connected) continue;
                        if (p.PlayerId != copy.PlayerId &&
                            p.Location.Distance(copy.Location) > rules.VoiceRadiusUnits) {
                            continue;
                        }
                        targets.push_back(p);
                    }
                }
                for (auto& target : targets) SendMessage(target, NetMessageType::Chat, chat);
            } else {
                Broadcast(NetMessageType::Chat, chat);
            }
            return true;
        }
        case NetMessageType::Emote: {
            Broadcast(NetMessageType::Emote,
                      "Emote\n" + std::to_string(player_id) + "\n" + (lines.empty() ? "" : lines[0]),
                      player_id);
            return true;
        }
        case NetMessageType::HostCommand: {
            const std::string command = lines.size() > 1 ? lines[1] : "";
            const std::string argument = lines.size() > 2 ? lines[2] : "";
            return OnHostCommand(player_id, command, argument);
        }
        case NetMessageType::Spectate: {
            const bool enable = lines.size() > 0 && (lines[0] == "1" || Lower(lines[0]) == "true");
            SetSpectating(player_id, enable);
            return true;
        }
        case NetMessageType::Build: {
            if (lines.size() < 7) return false;
            FVector location(std::atof(lines[1].c_str()), std::atof(lines[2].c_str()),
                             std::atof(lines[3].c_str()));
            FRotator rotation{};
            rotation.Pitch = std::atof(lines[4].c_str());
            rotation.Yaw = std::atof(lines[5].c_str());
            rotation.Roll = std::atof(lines[6].c_str());
            return ReplicateBuild(player_id, lines[0], location, rotation);
        }
        case NetMessageType::Fire: {
            if (lines.size() < 7) return false;
            FVector origin(std::atof(lines[1].c_str()), std::atof(lines[2].c_str()),
                           std::atof(lines[3].c_str()));
            FVector direction(std::atof(lines[4].c_str()), std::atof(lines[5].c_str()),
                              std::atof(lines[6].c_str()));
            return ReplicateFire(player_id, origin, direction, lines[0]);
        }
        case NetMessageType::Respawn: {
            if (lines.size() < 3) return false;
            FVector location(std::atof(lines[0].c_str()), std::atof(lines[1].c_str()),
                             std::atof(lines[2].c_str()));
            return ReplicateRespawn(player_id, location);
        }
        case NetMessageType::Reboot: {
            return OnHostCommand(player_id, "reboot", "");
        }
        case NetMessageType::Disconnect: {
            return HandleDisconnect(player_id);
        }
        case NetMessageType::Welcome:
        case NetMessageType::Control:
        case NetMessageType::PartySync:
        case NetMessageType::BotRoster:
        case NetMessageType::BotCosmeticUpdate:
        case NetMessageType::BotLoadoutUpdate:
        case NetMessageType::ReplayMarker:
        default:
            return false;
    }
}

void GameServerNet::PumpSocket() {
    SOCKET sock = INVALID_SOCKET;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!Running_ || Socket_ == INVALID_SOCKET) return;
        sock = Socket_;
    }
    uint8_t buffer[2048];
    for (int i = 0; i < 64; ++i) {
        sockaddr_in from{};
        int from_len = static_cast<int>(sizeof(from));
        const int received = recvfrom(sock, reinterpret_cast<char*>(buffer), static_cast<int>(sizeof(buffer)),
                                      0, reinterpret_cast<sockaddr*>(&from), &from_len);
        if (received <= 0) break;
        if (!ProcessIncomingDatagram(buffer, static_cast<size_t>(received), from)) {
            // Malformed or unsupported datagram; ignore and continue draining.
            continue;
        }
    }
}

bool GameServerNet::ReadTransformFromController(ProjectR::UE::UObject* controller, FVector& location,
                                                FVector& velocity) const {
    ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(controller);
    if (!pawn) return false;
    bool ok = false;
    FVector loc{};
    if (ProjectR::UE::ReadActorLocation(pawn, loc)) {
        location = loc;
        ok = true;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    FVector vel{};
    if (r.GetVectorProperty(pawn, "Velocity", vel)) {
        velocity = vel;
        ok = true;
    }
    return ok;
}

void GameServerNet::InstallReflectionHooks() {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    std::lock_guard<std::mutex> lock(Mutex_);
    HooksInstalled_ = false;
    NetDriver_ = nullptr;
    NetDriverClassName_.clear();
    if (!r.IsInitialized()) return;
    for (const char* cls : {"IpNetDriver", "NetDriver", "DemoNetDriver"}) {
        const auto drivers = r.FindObjectsByClass(cls, 8);
        for (ProjectR::UE::UObject* driver : drivers) {
            const std::string name = r.GetObjectName(driver);
            if (name.empty() || name == cls || name.rfind("Default__", 0) == 0) continue;
            NetDriver_ = driver;
            NetDriverClassName_ = cls;
            break;
        }
        if (NetDriver_) break;
    }
    if (!NetDriver_) {
        ProjectR::UE::UObject* world = r.GetWorld();
        ProjectR::UE::UObject* driver = nullptr;
        if (world && r.GetObjectProperty(world, "NetDriver", driver) && driver) {
            NetDriver_ = driver;
            NetDriverClassName_ = r.GetClassName(driver);
        }
    }
    HooksInstalled_ = NetDriver_ != nullptr;
}

void GameServerNet::RunHookTick(double delta_seconds) {
    // GObjects/FName may become ready only after the engine finishes booting.
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    if (!reflection.IsInitialized()) {
        static auto last_probe = std::chrono::steady_clock::now() - std::chrono::seconds(5);
        const auto now = std::chrono::steady_clock::now();
        if (now - last_probe >= std::chrono::seconds(2)) {
            last_probe = now;
            if (reflection.InitializeRuntime()) InstallReflectionHooks();
        }
    }
    if (reflection.IsProcessEventValidated()) reflection.TickProcessEventVerification();
    HookAccumulator_ += delta_seconds;
    if (HookAccumulator_ < 0.05) return;
    const double step = HookAccumulator_;
    HookAccumulator_ = 0.0;

    ProjectR::UE::UObject* driver = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        driver = NetDriver_;
    }
    if (driver) HookNetDriverTickFlush(driver, step);

    // Refresh tracked player transforms from their live pawns before broadcasting.
    std::vector<uint32_t> ids;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& p : Players_) {
            if (p.Controller) ids.push_back(p.PlayerId);
        }
    }
    for (uint32_t id : ids) {
        ProjectR::UE::UObject* controller = nullptr;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            if (NetPlayer* p = FindPlayerLocked(id)) controller = p->Controller;
        }
        if (!controller) continue;
        FVector loc{};
        FVector vel{};
        if (!ReadTransformFromController(controller, loc, vel)) continue;
        std::lock_guard<std::mutex> lock(Mutex_);
        if (NetPlayer* p = FindPlayerLocked(id)) {
            p->Location = loc;
            p->Velocity = vel;
            p->HasValidPosition = true;
            ++p->ShieldTick;
            ProjectR::Security::GlobalSafetyHooks().shield.SetPlayerPosition(
                p->AccountId, ToShieldVec(loc), p->ShieldTick);
        }
    }
    BroadcastState(step);
    BroadcastBotReplication(step);
}

void GameServerNet::Tick(double delta_seconds) {
    if (!IsRunning()) return;
    PumpSocket();

    // Keep the hardware scaler in sync with the connected clients: the weakest
    // platform in the session (Steam Deck, PS4, Xbox One, ...) caps the profile.
    std::vector<std::string> platforms;
    int connected = 0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& p : Players_) {
            if (!p.Connected) continue;
            ++connected;
            if (!p.PlatformId.empty()) platforms.push_back(p.PlatformId);
        }
    }
    {
        static std::mutex sync_mtx;
        static std::vector<std::string> last_platforms;
        static int last_connected = -1;
        std::lock_guard<std::mutex> lock(sync_mtx);
        if (last_connected != connected || last_platforms != platforms) {
            auto& scaler = HardwareScaler::Instance();
            scaler.ClearClientPlatforms();
            for (const auto& id : platforms) scaler.RegisterClientPlatform(id);
            scaler.SetActivePlayerCount(connected);
            last_platforms = platforms;
            last_connected = connected;
        }
    }

    if (delta_seconds > 0.0) RunHookTick(delta_seconds);
}

void GameServerNet::BroadcastState(double delta_seconds) {
    (void)delta_seconds;
    std::vector<NetPlayer> snapshot;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& p : Players_) {
            if (p.Connected) snapshot.push_back(p);
        }
    }
    if (snapshot.empty()) return;

    auto& scaler = HardwareScaler::Instance();
    // One snapshot per broadcast: no mutex locks or string copies in the O(P^2) loop.
    const auto perf = scaler.Snapshot();
    const double cull_sq = perf->CullDistanceSquared;
    const int max_actors = std::max(1, perf->MaxReplicatedActors);
    struct Candidate {
        const NetPlayer* player;
        double dist_sq;
    };
    std::vector<Candidate> visible;
    visible.reserve(snapshot.size());
    std::string body;
    body.reserve(64 + snapshot.size() * 96);
    for (auto& receiver : snapshot) {
        visible.clear();
        for (const auto& other : snapshot) {
            if (other.PlayerId == receiver.PlayerId) continue;
            const double dx = other.Location.X - receiver.Location.X;
            const double dy = other.Location.Y - receiver.Location.Y;
            const double dz = other.Location.Z - receiver.Location.Z;
            const double dist_sq = dx * dx + dy * dy + dz * dz;
            // NetCullDistance-squared relevancy, with same-team actors always relevant.
            if (other.TeamIndex != receiver.TeamIndex && dist_sq > cull_sq) continue;
            visible.push_back({&other, dist_sq});
        }
        std::sort(visible.begin(), visible.end(),
                  [](const Candidate& a, const Candidate& b) { return a.dist_sq < b.dist_sq; });
        if (static_cast<int>(visible.size()) > max_actors) visible.resize(static_cast<size_t>(max_actors));
        body.clear();
        body += "State\n";
        body += std::to_string(visible.size());
        body.push_back('\n');
        for (const auto& c : visible) {
            const NetPlayer& other = *c.player;
            body += std::to_string(other.PlayerId);
            body.push_back('\n');
            AppendDouble(body, other.Location.X); body.push_back('\n');
            AppendDouble(body, other.Location.Y); body.push_back('\n');
            AppendDouble(body, other.Location.Z); body.push_back('\n');
            AppendDouble(body, other.Velocity.X); body.push_back('\n');
            AppendDouble(body, other.Velocity.Y); body.push_back('\n');
            AppendDouble(body, other.Velocity.Z); body.push_back('\n');
            body += std::to_string(other.TeamIndex);
            body.push_back('\n');
            body.push_back(other.Spectating ? '1' : '0');
            body.push_back('\n');
        }
        SendMessage(receiver, NetMessageType::State, body);
    }
}

std::string GameServerNet::BuildBotRosterJson() const {
    const std::vector<BotState> bots = BotManager::Instance().Snapshot();
    std::string body;
    body.reserve(64 + bots.size() * 560);
    body += "{\"type\":\"BotRoster\",\"count\":";
    body += std::to_string(bots.size());
    body += ",\"bots\":[";
    for (size_t i = 0; i < bots.size(); ++i) {
        if (i > 0) body.push_back(',');
        body += BotToJson(bots[i]);
    }
    body += "]}";
    return body;
}

void GameServerNet::SendBotRoster(const NetPlayer& player) {
    NetPlayer copy = player;
    SendMessage(copy, NetMessageType::BotRoster, BuildBotRosterJson());
}

void GameServerNet::BroadcastBotReplication(double delta_seconds) {
    (void)delta_seconds;
    const std::vector<BotState> bots = BotManager::Instance().Snapshot();
    std::vector<std::pair<NetMessageType, std::string>> outbound;
    bool send_full_roster = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (bots.empty()) {
            if (bot_roster_seeded_ || !bot_replication_cache_.empty()) {
                bot_replication_cache_.clear();
                bot_roster_seeded_ = true;
                send_full_roster = true;
            }
        } else {
            bool cache_matches_ids = bot_roster_seeded_ && !bot_replication_cache_.empty() &&
                                     bot_replication_cache_.size() == bots.size();
            if (cache_matches_ids) {
                for (const auto& bot : bots) {
                    auto it = bot_replication_cache_.find(bot.Id);
                    if (it == bot_replication_cache_.end() || it->second.Seed != bot.Cosmetics.Seed) {
                        cache_matches_ids = false;
                        break;
                    }
                }
            }
            if (!bot_roster_seeded_ || !cache_matches_ids) {
                bot_replication_cache_.clear();
                for (const auto& bot : bots) {
                    bot_replication_cache_[bot.Id] = {bot.CosmeticRevision, bot.LoadoutRevision,
                                                      bot.Cosmetics.Seed, BotWeaponId(bot)};
                }
                bot_roster_seeded_ = true;
                send_full_roster = true;
            } else {
                for (const auto& bot : bots) {
                    auto it = bot_replication_cache_.find(bot.Id);
                    if (it == bot_replication_cache_.end()) continue;
                    const std::string weapon = BotWeaponId(bot);
                    if (it->second.CosmeticRevision != bot.CosmeticRevision) {
                        outbound.emplace_back(NetMessageType::BotCosmeticUpdate,
                                              BotCosmeticUpdateJson(bot));
                    }
                    if (it->second.LoadoutRevision != bot.LoadoutRevision || it->second.Weapon != weapon) {
                        outbound.emplace_back(NetMessageType::BotLoadoutUpdate,
                                              BotLoadoutUpdateJson(bot));
                    }
                    it->second.CosmeticRevision = bot.CosmeticRevision;
                    it->second.LoadoutRevision = bot.LoadoutRevision;
                    it->second.Seed = bot.Cosmetics.Seed;
                    it->second.Weapon = weapon;
                }
            }
        }
    }
    if (send_full_roster) {
        Broadcast(NetMessageType::BotRoster, BuildBotRosterJson());
        return;
    }
    for (const auto& msg : outbound) {
        Broadcast(msg.first, msg.second);
    }
}

bool GameServerNet::SendChat(uint32_t player_id, const std::string& text) {
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        copy = *player;
    }
    Broadcast(NetMessageType::Chat, "Chat\n" + std::to_string(copy.PlayerId) + "\n" + copy.DisplayName + "\n" + text);
    return true;
}

bool GameServerNet::SendHostCommand(uint32_t player_id, const std::string& command) {
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        copy = *player;
    }
    SendMessage(copy, NetMessageType::HostCommand, "HostCommand\n" + command);
    return true;
}

bool GameServerNet::KickPlayer(uint32_t player_id, const std::string& reason) {
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        copy = *player;
        player->Connected = false;
    }
    SendMessage(copy, NetMessageType::Disconnect, "Kick\n" + reason);
    HandleDisconnect(player_id);
    return true;
}

bool GameServerNet::KickPlayerByName(const std::string& display_name, const std::string& reason) {
    const std::string target = Lower(Trim(display_name));
    uint32_t id = 0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& p : Players_) {
            if (Lower(p.DisplayName) == target || Lower(p.AccountId) == target ||
                std::to_string(p.PlayerId) == target) {
                id = p.PlayerId;
                break;
            }
        }
    }
    if (id == 0) return false;
    return KickPlayer(id, reason);
}

void GameServerNet::SetSpectating(uint32_t player_id, bool enable) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (NetPlayer* player = FindPlayerLocked(player_id)) player->Spectating = enable;
}

void GameServerNet::SharePartyTeams(const std::string& party_id, const std::vector<std::string>& accounts,
                                    int first_team) {
    if (party_id.empty()) return;
    std::lock_guard<std::mutex> lock(Mutex_);
    const int squad = static_cast<int>((StableHash(party_id) % 400) + 1);
    for (const auto& account : accounts) {
        for (auto& p : Players_) {
            if (p.AccountId != account) continue;
            p.PartyId = party_id;
            p.TeamIndex = first_team;
            p.SquadId = squad;
        }
    }
}

bool GameServerNet::ReplicateBuild(uint32_t player_id, const std::string& piece_id, const FVector& location,
                                   const FRotator& rotation, int build_cost) {
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player || !player->Connected || !player->Authorized) return false;
        copy = *player;
    }
    if (!GameplayModern::Instance().ValidateBuildPlacement(copy.AccountId, piece_id, location,
                                                           static_cast<double>(build_cost))) {
        SendHostCommand(player_id, "build_rejected");
        return false;
    }
    std::ostringstream os;
    os << "Build\n" << player_id << "\n" << piece_id << "\n" << FormatDouble(location.X) << "\n"
       << FormatDouble(location.Y) << "\n" << FormatDouble(location.Z) << "\n"
       << FormatDouble(rotation.Pitch) << "\n" << FormatDouble(rotation.Yaw) << "\n"
       << FormatDouble(rotation.Roll);
    Broadcast(NetMessageType::Build, os.str(), player_id);
    if (CreativeManager::Instance().PlacedCount() < 100000) {
        const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
        if (rules.Creative) {
            CreativeManager::Instance().RegisterBuildingActor(piece_id, location, rotation);
        }
    }
    return true;
}

bool GameServerNet::ReplicateFire(uint32_t player_id, const FVector& origin, const FVector& direction,
                                  const std::string& weapon_id) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player || !player->Connected || !player->Authorized) return false;
        const double now = ElapsedNow();
        // Live fire-rate enforcement: legacy platform-aware check plus the
        // ServerValidator suspicion/action path. The caller's weapon ID is
        // hashed to a stable numeric ID for the validator.
        constexpr double kMinFireIntervalSeconds = 0.06;
        if (!ServerShield::Instance().ValidateFireRate(player->AccountId, now - player->LastShotTime,
                                                       kMinFireIntervalSeconds)) {
            return false;
        }
        const uint32_t weapon_hash = StableHash(weapon_id.empty() ? std::string("default") : weapon_id);
        auto& safety = ProjectR::Security::GlobalSafetyHooks();
        safety.shield.SyncWeaponEquip(player->AccountId, weapon_hash, 1000000);
        const ProjectR::Shield::Vec3 origin_vec = ToShieldVec(origin);
        const auto action = safety.shield.ValidateWeaponFire(
            player->AccountId, weapon_hash, 16.0, 0.0, origin_vec, origin_vec, true, now);
        if (action != ProjectR::Shield::EnforcementAction::Allow) return false;
        player->LastShotTime = now;
    }
    std::ostringstream os;
    os << "Fire\n" << player_id << "\n" << weapon_id << "\n" << FormatDouble(origin.X) << "\n"
       << FormatDouble(origin.Y) << "\n" << FormatDouble(origin.Z) << "\n" << FormatDouble(direction.X)
       << "\n" << FormatDouble(direction.Y) << "\n" << FormatDouble(direction.Z);
    Broadcast(NetMessageType::Fire, os.str(), player_id);
    return true;
}

bool GameServerNet::ReplicateRespawn(uint32_t player_id, const FVector& location) {
    // Client-supplied respawn coordinates are not trusted. The server picks
    // the spawn point so a Respawn packet cannot be used as a teleport.
    (void)location;
    const FVector spawn = ServerRespawnLocation();
    NetPlayer copy;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player || !player->Connected || !player->Authorized) return false;
        player->Location = spawn;
        player->Velocity = FVector(0.0, 0.0, 0.0);
        player->HasValidPosition = true;
        player->LastMoveTime = ElapsedNow();
        player->LastShotTime = -10.0;
        ++player->ShieldTick;
        ServerShield::Instance().ApproveRespawn(player->AccountId, spawn);
        copy = *player;
    }
    ProjectR::Security::GlobalSafetyHooks().shield.SetPlayerPosition(
        copy.AccountId, ToShieldVec(spawn), copy.ShieldTick);
    std::ostringstream os;
    os << "Respawn\n" << player_id << "\n" << FormatDouble(spawn.X) << "\n" << FormatDouble(spawn.Y)
       << "\n" << FormatDouble(spawn.Z);
    Broadcast(NetMessageType::Respawn, os.str());
    SendMessage(copy, NetMessageType::Respawn, "RespawnSelf\n" + os.str());
    return true;
}

void GameServerNet::RebootMatch() {
    std::vector<NetPlayer> targets;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& p : Players_) {
            if (!p.Connected) continue;
            p.Connected = true;
            p.Authorized = true;
            p.Location = ServerRespawnLocation();
            p.Velocity = FVector(0.0, 0.0, 0.0);
            p.HasValidPosition = true;
            p.LastMoveTime = ElapsedNow();
            p.LastShotTime = -10.0;
            ++p.ShieldTick;
            ProjectR::Security::GlobalSafetyHooks().shield.SetPlayerPosition(
                p.AccountId, ToShieldVec(p.Location), p.ShieldTick);
            targets.push_back(p);
        }
    }
    for (auto& target : targets) {
        SendMessage(target, NetMessageType::Control, "Reboot\n" + MatchKey());
    }
    GameModeManager::Instance().ResetMatchRuntime();
}

bool GameServerNet::OnHostCommand(uint32_t player_id, const std::string& command, const std::string& argument) {
    NetPlayer copy;
    bool is_host = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* player = FindPlayerLocked(player_id);
        if (!player) return false;
        copy = *player;
        is_host = player->Host;
        if (!is_host) {
            // First connected player is host; allow the lowest player id as fallback host.
            is_host = Players_.size() == 1;
        }
    }
    if (!is_host) {
        SendMessage(copy, NetMessageType::Control, "Error\nHost only");
        return false;
    }
    std::string cmd = Lower(Trim(command));
    if (!cmd.empty() && cmd[0] == '!') cmd.erase(0, 1);
    auto& gm = GameModeManager::Instance();
    if (cmd == "start") {
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            victory_notified_ = false;
        }
        gm.StartMatch();
        Broadcast(NetMessageType::Control, "Start\n" + gm.CurrentPlaylist(), player_id);
        SendMessage(copy, NetMessageType::Control, "Start\n" + gm.CurrentPlaylist());
        return true;
    }
    if (cmd == "event") {
        const bool ok = EventsManager::Instance().Trigger(argument);
        Broadcast(NetMessageType::Control, "Event\n" + argument + "\n" + (ok ? "1" : "0"));
        SendMessage(copy, NetMessageType::Control, "Event\n" + argument + "\n" + (ok ? "1" : "0"));
        return ok;
    }
    if (cmd == "kick") {
        return KickPlayerByName(argument, "Kicked by host");
    }
    if (cmd == "reboot") {
        RebootMatch();
        return true;
    }
    if (cmd == "end") {
        const MatchRuntime runtime = gm.Runtime();
        if (!runtime.Winner.empty()) {
            bool emit_victory = false;
            {
                std::lock_guard<std::mutex> lock(Mutex_);
                if (!victory_notified_) {
                    victory_notified_ = true;
                    emit_victory = true;
                }
            }
            if (emit_victory) NotifyReplayVictory(runtime.Winner);
        }
        gm.EndMatch();
        Broadcast(NetMessageType::Control, "End");
        return true;
    }
    if (cmd == "spectate") {
        SetSpectating(player_id, argument != "0");
        return true;
    }
    if (cmd == "storm" || cmd == "gravity" || cmd == "bots") {
        const bool ok = gm.ApplyHostCommand(cmd, argument);
        Broadcast(NetMessageType::Control, "HostCommand\n" + cmd + "\n" + argument);
        return ok;
    }
    if (cmd == "give") {
        gm.ApplyHostCommand(cmd, argument);
        if (copy.Controller) {
            ProjectR::UE::GiveItemToController(copy.Controller, argument, 1, 0);
        }
        SendMessage(copy, NetMessageType::Control, "Given\n" + argument);
        return true;
    }
    // Sandbox commands (giveweapon, listassets, modweapon, spawnbot, spawnboss,
    // hirenpc, spawnsidekick, givewingsuit, toggleglide, spawnrebootvan,
    // spawnvehicle, giveselfrevive, god, infammo, instantreload, setgravity,
    // timescale, skiptostorm, botsfreeze, ping, cheatscript) route through
    // GameModeManager::ApplyHostCommand -> Sandbox::Execute.
    if (gm.ApplyHostCommand(cmd, argument)) {
        const std::string reply = "HostCommand\n" + cmd + "\n" + argument + "\n" +
                                  Sandbox::Instance().LastMessage();
        Broadcast(NetMessageType::Control, reply, player_id);
        SendMessage(copy, NetMessageType::Control, reply);
        return true;
    }
    if (Sandbox::Instance().IsCommand(cmd)) {
        const std::string reply = "Error\n" + Sandbox::Instance().LastMessage();
        SendMessage(copy, NetMessageType::Control, reply);
        return false;
    }
    SendMessage(copy, NetMessageType::Control, "Error\nUnknown host command: " + command);
    return false;
}

std::vector<NetPlayer> GameServerNet::Players() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Players_;
}

size_t GameServerNet::PlayerCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Players_.size();
}

const NetPlayer* GameServerNet::FindPlayer(uint32_t player_id) const {
    static thread_local NetPlayer copy;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& p : Players_) {
        if (p.PlayerId == player_id) {
            copy = p;
            return &copy;
        }
    }
    return nullptr;
}

const NetPlayer* GameServerNet::FindPlayerByAccount(const std::string& account_id) const {
    static thread_local NetPlayer copy;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& p : Players_) {
        if (p.AccountId == account_id) {
            copy = p;
            return &copy;
        }
    }
    return nullptr;
}

// ---------------------------------------------------------------------------
// NetDriver hooks
// ---------------------------------------------------------------------------

void GameServerNet::HookNetDriverTickFlush(ProjectR::UE::UObject* net_driver, double delta_seconds) {
    if (net_driver) {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetDriver_ = net_driver;
        if (NetDriverClassName_.empty()) {
            NetDriverClassName_ = ProjectR::UE::ReflectionResolver::Instance().GetClassName(net_driver);
        }
    }
    ++HookTicks_;
    (void)delta_seconds;
    // Replication itself runs from Tick() / RunHookTick() at 20 Hz so the hook is
    // safe to invoke from either the engine thread or the dedicated tick loop.
}

void GameServerNet::HookServerAcknowledgePossession(ProjectR::UE::UObject* player_controller,
                                                    ProjectR::UE::UObject* pawn) {
    if (!player_controller) return;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    const std::string account = ProjectR::UE::ControllerAccountId(player_controller);
    FVector location{};
    if (pawn) ProjectR::UE::ReadActorLocation(pawn, location);
    std::string display = account;
    NetPlayer roster_target;
    bool roster_ready = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        NetPlayer* existing = nullptr;
        for (auto& p : Players_) {
            if (p.AccountId == account) {
                existing = &p;
                break;
            }
        }
        if (!existing) {
            NetPlayer player;
            player.PlayerId = AllocatePlayerIdLocked();
            player.AccountId = account;
            player.DisplayName = account;
            player.Connected = true;
            player.Authorized = true;
            player.Host = Players_.empty();
            player.ConnectedAt = ElapsedNow();
            player.LastPacketTime = ElapsedNow();
            player.TeamIndex = static_cast<int>(player.PlayerId);
            player.SquadId = player.TeamIndex;
            Players_.push_back(player);
            existing = &Players_.back();
        }
        existing->Controller = player_controller;
        existing->Pawn = pawn;
        existing->Location = location;
        existing->Velocity = FVector(0.0, 0.0, 0.0);
        existing->HasValidPosition = true;
        existing->LastMoveTime = ElapsedNow();
        existing->LastShotTime = -10.0;
        ++existing->ShieldTick;
        existing->LastPacketTime = ElapsedNow();
        display = SanitizeDisplayName(existing->DisplayName, account);
        existing->DisplayName = display;
        roster_target = *existing;
        roster_ready = true;
    }
    if (roster_ready) {
        ServerShield::Instance().SetClientPlatform(account, roster_target.PlatformId);
        ProjectR::Security::GlobalSafetyHooks().shield.RegisterPlayer(
            account, roster_target.DisplayName, false, ToShieldVec(roster_target.Location), roster_target.ShieldTick);
        SendBotRoster(roster_target);
    }
    // PostLogin / possession: set PlayerState.PlayerNamePrivate and call
    // OnRep_PlayerName before the gameplay spawn hooks inspect the player.
    ProjectR::UE::HydratePlayerDisplayName(player_controller, display);
    HydrateControllersForAccount(account, display);
    GameplayModern::Instance().HookOnPlayerSpawned(player_controller);
    const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
    if (rules.Creative) {
        CreativeManager::Instance().GrantCreativePhone(player_controller);
    }
    if (!r.IsInitialized()) return;
}

void GameServerNet::HookHandleStartingNewPlayer(ProjectR::UE::UObject* player_controller) {
    if (!player_controller) return;
    const std::string account = ProjectR::UE::ControllerAccountId(player_controller);
    ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(player_controller);
    HookServerAcknowledgePossession(player_controller, pawn);
    std::string display = account;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (NetPlayer* player = FindPlayerLocked(
                [&]() {
                    for (const auto& p : Players_) {
                        if (p.AccountId == account) return p.PlayerId;
                    }
                    return 0u;
                }())) {
            player->Authorized = true;
            player->LastPacketTime = ElapsedNow();
            display = SanitizeDisplayName(player->DisplayName, account);
        }
    }
    ProjectR::UE::HydratePlayerDisplayName(player_controller, display);
    HydrateControllersForAccount(account, display);
    BroadcastPartyRoster();
    GameModeManager::Instance().StartMatch();
}

bool GameServerNet::HookNotifyControlMessage(ProjectR::UE::UObject* /*connection*/, uint8_t message_type,
                                             const void* data, size_t size) {
    const std::string payload = (data && size > 0) ? std::string(reinterpret_cast<const char*>(data), size) : "";
    std::vector<std::string> parts;
    {
        std::string current;
        for (char c : payload) {
            if (c == '|' || c == '\0' || c == '\n') {
                parts.push_back(current);
                current.clear();
            } else {
                current.push_back(c);
            }
        }
        if (!current.empty()) parts.push_back(current);
    }
    switch (static_cast<NetControlMessage>(message_type)) {
        case NetControlMessage::Hello: {
            // NMT_Hello: "account|displayName|customKey"
            sockaddr_in zero{};
            const std::string account = parts.size() > 0 ? parts[0] : "";
            const std::string display = parts.size() > 1 ? parts[1] : account;
            const std::string key = parts.size() > 2 ? parts[2] : "";
            return HandleHello(account, display, key, zero) != 0;
        }
        case NetControlMessage::Login: {
            // NMT_Login: "playerId|accessToken"
            const uint32_t id = parts.size() > 0 ? static_cast<uint32_t>(std::strtoul(parts[0].c_str(), nullptr, 10)) : 0;
            const std::string token = parts.size() > 1 ? parts[1] : "offline-token";
            return HandleLogin(id, token);
        }
        case NetControlMessage::Join: {
            // NMT_Join: "playerId|playlist|customKey"
            const uint32_t id = parts.size() > 0 ? static_cast<uint32_t>(std::strtoul(parts[0].c_str(), nullptr, 10)) : 0;
            const std::string playlist = parts.size() > 1 ? parts[1] : "";
            const std::string key = parts.size() > 2 ? parts[2] : "";
            return HandleJoin(id, playlist, key);
        }
        default:
            return false;
    }
}

bool GameServerNet::HookProcessEventRpc(ProjectR::UE::UObject* object, const std::string& function_name,
                                        const void* params, size_t params_size) {
    const std::string lower = Lower(function_name);
    const bool is_elimination =
        lower.find("eliminat") != std::string::npos || lower.find("playerkilled") != std::string::npos ||
        lower.find("playerdied") != std::string::npos || lower == "serverkillplayer" ||
        lower == "killplayer" || lower == "serverdie" || lower == "serverplayerdied";
    if (is_elimination && object) {
        std::string victim = ProjectR::UE::ControllerAccountId(object);
        if (victim.empty()) victim = "Player";
        std::string display = victim;
        if (const NetPlayer* player = FindPlayerByAccount(victim)) {
            if (!player->DisplayName.empty()) display = player->DisplayName;
        }
        const double now = ElapsedNow();
        bool emit = false;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            const std::string key = victim + "|" + lower;
            if (key != last_elimination_key_ || now - last_elimination_time_ > 1.5) {
                last_elimination_key_ = key;
                last_elimination_time_ = now;
                emit = true;
            }
        }
        if (emit) NotifyReplayElimination("Unknown", display, "", false, 0, false);
    }
    return ProjectR::Rpc::DispatchIncomingProcessEventRpc(function_name, object, params, params_size);
}

bool GameServerNet::HooksInstalled() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return HooksInstalled_;
}

std::string GameServerNet::NetDriverClassName() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return NetDriverClassName_;
}

} // namespace ProjectR::Server
