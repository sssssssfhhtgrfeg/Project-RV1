#pragma once

// Boss, guard, henchman and combat bot AI. Definitions are discovered at
// runtime from the mounted build; drops cover Mythics, Vault Keycards,
// Medallions, Sprites and Boons across Chapter 1 - Chapter 7+.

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

enum class BotTier {
    Combat,
    Guard,
    Henchman,
    Boss,
    MiniBoss,
    Husk,
    MistMonster,
};

// Per-match cosmetic and weapon loadout replicated for every bot so replay
// playback renders each of the 99 Late Game bots with its true skin/loadout.
struct BotCosmetics {
    std::string OutfitId;
    std::string BackBlingId;
    std::string PickaxeId;
    std::string GliderId;
    std::string WrapId;
    std::string WeaponId;
    uint64_t Seed = 0;
    uint64_t Revision = 0;
};

struct BotSpawnRequest {
    std::string DefinitionName;
    FVector Location{};
    int TeamIndex = 100;
    BotTier Tier = BotTier::Combat;
    std::string DisplayName;
    double MaxHealth = 100.0;
    // Optional auto-updated manifest selections applied at spawn time.
    std::string CosmeticId;
    std::string WeaponId;
    // Empty cosmetic fields are randomized per match in SpawnBot().
    BotCosmetics Cosmetics;
};

struct BotState {
    uint32_t Id = 0;
    std::string Definition;
    std::string DisplayName;
    BotTier Tier = BotTier::Combat;
    FVector Location{};
    FVector HomeLocation{};
    FVector FocalPoint{};
    int TeamIndex = 100;
    bool Alive = true;
    bool Firing = false;
    double Health = 100.0;
    double MaxHealth = 100.0;
    double NextThinkIn = 0.0;
    double RespawnAt = 0.0;
    ProjectR::UE::UObject* Controller = nullptr;
    ProjectR::UE::UObject* Pawn = nullptr;
    ProjectR::UE::UObject* PlayerState = nullptr;
    std::vector<std::string> DropItems;
    std::string CosmeticId;
    std::string WeaponId;
    std::string MedallionId;
    std::string BoonId;
    std::string SpriteId;
    BotCosmetics Cosmetics;
    uint64_t CosmeticRevision = 0;
    uint64_t LoadoutRevision = 0;
    bool AlwaysRelevant = true;
    double NextLoadoutSwitchIn = 20.0;
};

class BotManager {
public:
    static BotManager& Instance();

    void ConfigureBotFill(uint32_t count);
    uint32_t ConfiguredBotFill() const;
    uint32_t ActiveBotCount() const;
    uint32_t AliveBotCount() const;

    // Discovers UFottAthenaAIBotCustomizationData / AI classes in GObjects.
    void ScanBotDefinitions();
    size_t DefinitionCount() const;
    std::vector<std::string> AllDefinitions() const;
    std::vector<std::string> BossDefinitions() const;

    // Spawns the configured bot fill around the player spawn area.
    void SpawnBotsForMatch();
    void SpawnBotsForMatch(const std::vector<uint32_t>& player_team_indices);
    void ResetForMatch();

    // Spawns one reflected AI controller + pawn. Returns the bot id (0 on failure).
    uint32_t SpawnBot(const BotSpawnRequest& request);
    uint32_t SpawnBoss(const std::string& boss_id, const FVector& location, int team_index);
    void SpawnHuskWave(int count, int power_level, const std::string& type_name);
    bool KillBot(uint32_t bot_id, ProjectR::UE::UObject* killer_controller = nullptr);
    void OnBotKilled(uint32_t bot_id, ProjectR::UE::UObject* killer_controller);

    // Mid-match weapon/loadout switch: updates the bot, applies the weapon to
    // its controller/pawn/PlayerState, bumps LoadoutRevision, forces a network
    // update and records a replay loadout marker.
    bool SetBotWeapon(uint32_t bot_id, const std::string& weapon_id);
    bool SetBotLoadout(uint32_t bot_id, const std::string& weapon_id);

    void TickBots(double delta_seconds);
    std::vector<BotState> Snapshot() const;

    // 2.0 ms per-tick distance-bucketed AI scheduler diagnostics.
    static constexpr double AiTickBudgetMs = 2.0;
    double LastAiTickMs() const;
    uint32_t DeferredAiUpdates() const;

    // Drops: Mythics, Vault Keycards, Medallions (Ch4-5) and Sprites/Boons (Ch6-7).
    static std::vector<std::string> DropsForBot(const std::string& definition, BotTier tier);
    static BotTier TierForDefinition(const std::string& definition);

private:
    BotManager() = default;
    void RunAiThink(BotState& bot, double delta_seconds, ProjectR::UE::UObject* closest_player);
    ProjectR::UE::UObject* FindClosestPlayer(const FVector& location, FVector* out_location = nullptr) const;
    ProjectR::UE::UObject* SpawnReflectedActor(const std::string& class_name, const FVector& location);

    mutable std::mutex Mutex_;
    std::vector<BotState> Bots_;
    std::vector<std::string> Definitions_;
    std::vector<std::string> BossDefinitions_;
    ProjectR::UE::UObject* DefaultControllerClass_ = nullptr;
    ProjectR::UE::UObject* DefaultPawnClass_ = nullptr;
    uint32_t NextBotId_ = 1;
};

} // namespace ProjectR::Server
