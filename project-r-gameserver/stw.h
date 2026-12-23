#pragma once

// Save the World gameplay: heroes and abilities, schematic crafting, traps,
// defender posts, BluGlo, mission objectives, husk waves, Mythic Storm King,
// Dungeons, Frostnite, Survive the Horde, Hit the Road and Ventures.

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

enum class StwZone {
    Stonewood,
    Plankerton,
    CannyValley,
    TwinePeaks,
};

enum class StwMissionType {
    Atlas,
    RideTheLightning,
    RetrieveTheData,
    Encampments,
    Survivors,
    StormShieldDefense,
    StormKing,
    Dungeons,
    Frostnite,
    SurviveTheHorde,
    HitTheRoad,
    Ventures,
};

struct StwHeroAbilityDef {
    std::string Name;
    std::string HeroClass;
    std::string Description;
    double Cooldown = 10.0;
    double EnergyCost = 30.0;
    double Damage = 0.0;
    double Radius = 0.0;
    double Duration = 0.0;
};

struct CraftedItem {
    std::string SchematicId;
    std::string ItemName;
    int Level = 1;
    int PowerLevel = 1;
    double Durability = 100.0;
};

struct PlacedTrap {
    std::string TrapId;
    std::string SchematicId;
    FVector Location{};
    FRotator Rotation{};
    double Health = 300.0;
    double Cooldown = 0.0;
    int Level = 1;
    bool Armed = true;
};

struct DefenderPost {
    std::string DefenderId;
    FVector Location{};
    FVector Rotation{};
    bool Occupied = false;
    int Level = 1;
    double LastAttackTime = 0.0;
};

struct StwMissionState {
    bool Active = false;
    StwMissionType Type = StwMissionType::Atlas;
    StwZone Zone = StwZone::Stonewood;
    std::string MissionId;
    int PowerLevel = 1;
    double Elapsed = 0.0;
    double TimeLimit = 0.0;
    double TimeRemaining = 0.0;
    int Wave = 0;
    int WaveCount = 0;
    int EnemiesRemaining = 0;
    double ObjectiveProgress = 0.0;
    double ObjectiveTarget = 0.0;
    int BluGloCollected = 0;
    bool ObjectiveComplete = false;
    bool MissionComplete = false;
    std::vector<CraftedItem> Crafted;
    std::vector<PlacedTrap> Traps;
    std::vector<DefenderPost> DefenderPosts;

    // Mythic Storm King state
    int StormKingPhase = 0; // 0 crystals, 1 horn, 2 downed/defeated
    double StormKingHealth = 100000.0;
    double StormKingMaxHealth = 100000.0;
    double HornHealth = 40000.0;
    int CrystalsDestroyed = 0;
    int CrystalCount = 6;
    bool StormKingDefeated = false;
    std::vector<std::string> StormKingDrops;

    // Dungeon state
    int DungeonIndex = 0;
    std::vector<bool> DungeonKeys;
    std::vector<bool> DungeonUrns;
    bool DungeonMonolithActive = false;
    bool DungeonMiniBossDefeated = false;

    // Frostnite / Survive the Horde / Hit the Road
    double FrostniteBurnSeconds = 0.0;
    int FrostniteLevel = 0;
    std::vector<std::string> FrostniteRewards;
    std::vector<std::string> ObjectivesCompleted;

    // Ventures
    int VentureSeason = 0;
    int VentureLevel = 0;
    bool SuperchargerAwarded = false;
};

class StwManager {
public:
    static StwManager& Instance();

    void Initialize();

    // Mission lifecycle (reads playlist family when playlist_id names an STW mode).
    bool StartMission(const std::string& playlist_id, const std::string& mission_id, int power_level);
    bool StartStormKing();
    bool StartDungeon(int dungeon_index);
    bool StartFrostnite(double duration_seconds, int level);
    bool StartVenture(int season, int level);
    bool StartSurviveTheHorde();
    bool StartHitTheRoad();
    void EndMission();
    void Tick(double delta_seconds);

    // Hero abilities.
    static std::vector<StwHeroAbilityDef> HeroAbilities();
    static const StwHeroAbilityDef* FindAbility(const std::string& name);
    bool GrantHeroAbility(ProjectR::UE::UObject* controller, const std::string& ability_name);
    double AbilityCooldownRemaining(const std::string& ability_name) const;

    // Crafting and traps.
    bool CraftSchematic(ProjectR::UE::UObject* controller, const std::string& schematic_id, int level);
    ProjectR::UE::UObject* PlaceTrap(const std::string& trap_id, const std::string& schematic_id,
                                     const FVector& location, const FRotator& rotation, int level);
    void TickTraps(double delta_seconds);
    size_t TrapCount() const;

    // Defenders, BluGlo, objectives, husks.
    bool SpawnDefenderPost(const FVector& location, const std::string& defender_id, int level = 1);
    void TickDefenderPosts(double delta_seconds);
    int CollectBluGlo(int amount);
    bool AdvanceObjective(const std::string& objective_id, double amount);
    int SpawnHuskWave(int count, int power_level, const std::string& type_name);

    // Endgame actions.
    bool DamageStormKingCrystal(int crystal_index, double damage);
    bool DamageStormKingHorn(double damage);
    bool StrikeStormKingCrystal(int crystal_index); // convenience wrapper: destroys one crystal
    std::vector<std::string> CompleteStormKing();
    bool CollectDungeonKey(int index);
    bool SmashDungeonUrn(int index);
    bool ActivateDungeonMonolith();
    bool DefeatDungeonMiniBoss();
    bool AdvanceFrostniteWave();

    // Rewards.
    std::string BuildRewardJson() const;
    bool GrantMissionRewards(ProjectR::UE::UObject* controller);
    StwMissionState Snapshot() const;

private:
    StwManager() = default;
    void InitDungeonState(int dungeon_index);
    void SpawnHusksAroundObjective(int count, int power_level, const std::string& type_name);
    ProjectR::UE::UObject* SpawnStwActor(const std::string& class_name, const FVector& location,
                                         const FRotator& rotation);

    mutable std::mutex Mutex_;
    StwMissionState State_;
    bool Initialized_ = false;
    std::vector<std::pair<std::string, double>> AbilityCooldowns_;
    std::vector<std::string> DiscoveredZoneThemes_;
};

} // namespace ProjectR::Server
