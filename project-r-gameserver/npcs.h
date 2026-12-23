#pragma once

// Talking NPCs, Gold-Bar vendors and hireable follower squad mates.
// Spawns AFortTandemCharacter / AFortAthenaAIBotController service NPCs at POI
// coordinates, handles ServerAttemptInteract, validates Gold Bars (WID_Athena_GoldBars)
// and runs the follower AI loop with squad ping commands.

#include "ue_reflection.h"

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

using ProjectR::UE::FVector;
using ProjectR::UE::FQuat;
using ProjectR::UE::FRotator;
using ProjectR::UE::FTransform;
using ProjectR::UE::UObject;

enum class NpcService {
    Vendor,
    Hire,
    Quest,
    Healing,
    Rift,
    Upgrade,
    Vehicle,
    Bounty,
};

enum class FollowerState {
    Idle,
    Following,
    Holding,
    MovingTo,
    Combat,
    Reviving,
    Dismissed,
};

struct ServiceNpcDef {
    std::string Id;
    std::string DisplayName;
    std::string TandemClass;
    std::string Poi;
    FVector Location{};
    NpcService Service = NpcService::Vendor;
    std::vector<std::string> Items;
    int GoldSellPrice = 0;
    int HireCost = 0;
    std::string HireAbility; // Combat, Medic, Supply, Scout
    std::string QuestId;
    std::string Era; // Chapter range where this NPC exists
};

struct SpawnedNpc {
    uint64_t Id = 0;
    std::string DefId;
    std::string DisplayName;
    NpcService Service = NpcService::Vendor;
    FVector Location{};
    FVector HomeLocation{};
    ProjectR::UE::UObject* Actor = nullptr;
    ProjectR::UE::UObject* Controller = nullptr;
    bool Hired = false;
    std::string OwnerAccount;
    int TeamIndex = 0;
    int SquadId = 0;
    FollowerState State = FollowerState::Idle;
    FVector FollowTarget{};
    FVector HoldLocation{};
    double NextTickIn = 0.0;
    double ReviveProgress = 0.0;
    int SupplyDropsUsed = 0;
};

class NpcManager {
public:
    static NpcManager& Instance();

    // Discovers tandem character classes and registers every service NPC / POI.
    void Initialize();
    void ResetForMatch();

    const std::vector<ServiceNpcDef>& Definitions() const;
    std::vector<std::string> DiscoveredTandemClasses() const;

    // Spawns service NPCs. Coordinates are offsets from origin (the map POIs).
    std::vector<uint64_t> SpawnServiceNpcsForPoi(const std::string& poi_name, const FVector& origin);
    size_t SpawnAllServiceNpcs(const FVector& origin);
    uint64_t SpawnServiceNpc(const std::string& def_id, const FVector& location);

    // ServerAttemptInteract hook: opens the NPC conversation/services for a player.
    bool HandleInteract(ProjectR::UE::UObject* player_controller, ProjectR::UE::UObject* npc_actor);
    // Gold-Bar purchase with WID_Athena_GoldBars validation and deduction.
    bool TryPurchase(ProjectR::UE::UObject* player_controller, const std::string& item_id, int gold_price);
    int GetGoldBars(ProjectR::UE::UObject* player_controller) const;
    bool AddGoldBars(ProjectR::UE::UObject* player_controller, int amount, int* out_balance = nullptr);

    // Hireable followers.
    // Sandbox helper: spawns a friendly follower next to the player already
    // contracted to the player's squad (no Gold Bars required).
    uint64_t SpawnHiredFollower(ProjectR::UE::UObject* player_controller, const std::string& archetype = "");
    bool TryHire(ProjectR::UE::UObject* player_controller, uint64_t npc_actor_id);
    bool DismissFollower(ProjectR::UE::UObject* player_controller);
    bool IssueSquadPing(ProjectR::UE::UObject* player_controller, const std::string& command);
    const SpawnedNpc* FindByActor(const ProjectR::UE::UObject* actor) const;
    std::vector<SpawnedNpc> Snapshot() const;
    size_t SpawnedCount() const;
    size_t HiredCount() const;

    void Tick(double delta_seconds);
    void TickFollowers(double delta_seconds);

    static int GoldBarPrice(const std::string& item_id);

private:
    NpcManager() = default;
    void TickFollower(SpawnedNpc& npc, double delta_seconds);
    void RunFollowerAi(SpawnedNpc& npc, double delta_seconds, ProjectR::UE::UObject* owner_pawn,
                       ProjectR::UE::UObject* owner_controller, const FVector& owner_location,
                       const FVector& owner_velocity);
    std::string AccountIdFor(ProjectR::UE::UObject* player_controller) const;
    void ReadPawnLocation(ProjectR::UE::UObject* controller, FVector& out_location, FVector* out_velocity) const;
    ProjectR::UE::UObject* SpawnNpcActor(const ServiceNpcDef& def, const FVector& location);
    void BuildCuratedDefinitions();

    mutable std::mutex Mutex_;
    std::vector<ServiceNpcDef> Defs_;
    std::vector<SpawnedNpc> Npcs_;
    std::vector<std::string> DiscoveredTandem_;
    uint64_t NextNpcId_ = 1;
    bool Initialized_ = false;
    std::vector<ProjectR::UE::UObject*> TandemClasses_;
};

} // namespace ProjectR::Server
