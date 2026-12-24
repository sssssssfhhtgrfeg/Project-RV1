#pragma once

// Dedicated server networking: UDP client sessions, custom match keys,
// multi-client replication state, host commands and NetDriver hooks
// (UIpNetDriver::TickFlush, ServerAcknowledgePossession, HandleStartingNewPlayer,
// UWorld::NotifyControlMessage for NMT_Hello / NMT_Login / NMT_Join).

// Winsock must come before <windows.h> (which ue_reflection.h includes).
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <ws2tcpip.h>

#include "ue_reflection.h"
#include "gamemodes.h"

#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

namespace ProjectR::Server {

using ProjectR::UE::FVector;
using ProjectR::UE::FQuat;
using ProjectR::UE::FRotator;
using ProjectR::UE::FTransform;
using ProjectR::UE::UObject;

enum class NetMessageType : uint8_t {
    Hello = 1,
    Welcome = 2,
    Login = 3,
    Join = 4,
    State = 5,
    Ack = 6,
    Chat = 7,
    Emote = 8,
    Ping = 9,
    Control = 10,
    Disconnect = 11,
    HostCommand = 12,
    Spectate = 13,
    PartySync = 14,
    Build = 15,
    Fire = 16,
    Respawn = 17,
    Reboot = 18,
    BotRoster = 19,
    BotCosmeticUpdate = 20,
    BotLoadoutUpdate = 21,
    ReplayMarker = 22,
};

// UE control channel message types used by UWorld::NotifyControlMessage.
enum class NetControlMessage : uint8_t {
    Hello = 0,
    Welcome = 1,
    Upgrade = 2,
    Challenge = 3,
    NetSpeed = 4,
    Login = 5,
    Failure = 6,
    Join = 7,
    JoinSplit = 8,
    Skip = 9,
    Abort = 10,
    PCSwap = 11,
    ActorChannelFailure = 12,
    Debug = 13,
    NetGUIDCacheFull = 14,
    SecurityViolation = 15,
    GameSpecific = 16,
};

struct NetPlayer {
    uint32_t PlayerId = 0;
    std::string AccountId;
    std::string DisplayName;
    std::string CustomKey;
    std::string PartyId;
    sockaddr_in Addr{};
    bool Connected = false;
    bool Authorized = false;
    bool Host = false;
    bool Spectating = false;
    bool Bot = false;
    FVector Location{};
    FQuat Rotation{};
    FVector Velocity{};
    int TeamIndex = 0;
    int SquadId = 0;
    double LastPacketTime = 0.0;
    double LastAckTime = 0.0;
    double LastMoveTime = 0.0;
    double LastShotTime = -10.0;
    double ConnectedAt = 0.0;
    bool HasValidPosition = false;
    uint64_t ShieldTick = 0;
    uint32_t LastSequence = 0;
    uint32_t OutSequence = 0;
    uint32_t AcksSent = 0;
    std::string SelectedPlaylist;
    std::string PlatformId; // windows_pc, linux_steam_deck, mac_apple_silicon, xbox_series, ps5, ...
    ProjectR::UE::UObject* Controller = nullptr;
    ProjectR::UE::UObject* Pawn = nullptr;
};

class GameServerNet {
public:
    static GameServerNet& Instance();

    bool Start(uint16_t udp_port);
    void Stop();
    bool IsRunning() const;
    uint16_t Port() const;
    std::string MatchKey() const;
    void SetMatchKey(const std::string& key);

    // Client session handling (also reachable for offline tests).
    uint32_t HandleHello(const std::string& account_id, const std::string& display_name,
                         const std::string& custom_key, const sockaddr_in& from,
                         const std::string& platform = "");
    bool HandleLogin(uint32_t player_id, const std::string& access_token);
    bool HandleJoin(uint32_t player_id, const std::string& playlist_id, const std::string& custom_key);
    bool HandleDisconnect(uint32_t player_id);
    bool ProcessIncomingDatagram(const uint8_t* data, size_t len, const sockaddr_in& from);
    void Tick(double delta_seconds);

    // Replication.
    void BroadcastState(double delta_seconds);
    bool SendChat(uint32_t player_id, const std::string& text);
    bool SendHostCommand(uint32_t player_id, const std::string& command);
    bool KickPlayer(uint32_t player_id, const std::string& reason);
    bool KickPlayerByName(const std::string& display_name, const std::string& reason);
    void SetSpectating(uint32_t player_id, bool enable);
    void SharePartyTeams(const std::string& party_id, const std::vector<std::string>& accounts, int first_team);
    bool ReplicateBuild(uint32_t player_id, const std::string& piece_id, const FVector& location,
                        const FRotator& rotation, int build_cost = 10);
    bool ReplicateFire(uint32_t player_id, const FVector& origin, const FVector& direction,
                       const std::string& weapon_id);
    bool ReplicateRespawn(uint32_t player_id, const FVector& location);
    void RebootMatch();

    // Host actions: !start, !kick, !storm, !gravity, !give, !bots, !event, !end.
    bool OnHostCommand(uint32_t player_id, const std::string& command, const std::string& argument);

    std::vector<NetPlayer> Players() const;
    size_t PlayerCount() const;
    const NetPlayer* FindPlayer(uint32_t player_id) const;
    const NetPlayer* FindPlayerByAccount(const std::string& account_id) const;

    // ----- Bot cosmetic/loadout replication (100-player / 99-bot) -----
    // Compact JSON roster with every bot's full cosmetic loadout and current
    // weapon; sent to late joiners and broadcast when bots respawn/reset.
    std::string BuildBotRosterJson() const;
    void SendBotRoster(const NetPlayer& player);
    // Diffs BotManager snapshots and broadcasts BotCosmeticUpdate /
    // BotLoadoutUpdate for every changed bot to all connected clients.
    void BroadcastBotReplication(double delta_seconds = 0.0);

    // ----- NetDriver hooks -----
    struct BotReplicationRecord {
        uint64_t CosmeticRevision = 0;
        uint64_t LoadoutRevision = 0;
        uint64_t Seed = 0;
        std::string Weapon;
    };

    void InstallReflectionHooks();
    void HookNetDriverTickFlush(ProjectR::UE::UObject* net_driver, double delta_seconds);
    void HookServerAcknowledgePossession(ProjectR::UE::UObject* player_controller, ProjectR::UE::UObject* pawn);
    void HookHandleStartingNewPlayer(ProjectR::UE::UObject* player_controller);
    bool HookNotifyControlMessage(ProjectR::UE::UObject* connection, uint8_t message_type, const void* data,
                                  size_t size);
    bool HookProcessEventRpc(ProjectR::UE::UObject* object, const std::string& function_name, const void* params,
                             size_t params_size);
    bool HooksInstalled() const;
    std::string NetDriverClassName() const;

private:
    GameServerNet() = default;

    bool SendTo(const sockaddr_in& addr, const std::vector<uint8_t>& payload);
    void SendMessage(NetPlayer& player, NetMessageType type, const std::string& body);
    void Broadcast(NetMessageType type, const std::string& body, uint32_t except_player = 0);
    NetPlayer* FindPlayerLocked(uint32_t player_id);
    uint32_t AllocatePlayerIdLocked();
    bool ReadTransformFromController(ProjectR::UE::UObject* controller, FVector& location,
                                     FVector& velocity) const;
    void PumpSocket();
    void RunHookTick(double delta_seconds);
    void BroadcastPartyRoster();

    mutable std::mutex Mutex_;
    bool Running_ = false;
    uint16_t Port_ = 7777;
    SOCKET Socket_ = INVALID_SOCKET;
    std::string MatchKey_ = "DEFAULT";
    std::vector<NetPlayer> Players_;
    uint32_t NextPlayerId_ = 1;
    uint64_t DatagramsReceived_ = 0;
    uint64_t DatagramsSent_ = 0;

    // NetDriver hook state.
    bool HooksInstalled_ = false;
    std::string NetDriverClassName_;
    ProjectR::UE::UObject* NetDriver_ = nullptr;
    double HookAccumulator_ = 0.0;
    uint64_t HookTicks_ = 0;

    // Bot replication diff cache and elimination dedup, guarded by Mutex_.
    std::unordered_map<uint32_t, BotReplicationRecord> bot_replication_cache_;
    bool bot_roster_seeded_ = false;
    std::string last_elimination_key_;
    double last_elimination_time_ = -1000.0;
    bool victory_notified_ = false;
};

} // namespace ProjectR::Server
