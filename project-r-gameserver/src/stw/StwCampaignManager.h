#pragma once
#include <cstdint>
#include <string>
#include <vector>
#include <unordered_map>

namespace ProjectR::STW {

enum class StwZone : uint8_t {
    Stonewood = 1,
    Plankerton = 2,
    CannyValley = 3,
    TwinePeaks = 4,
    Ventures = 5,
    Dungeons = 6,
    MythicStormKing = 7
};

enum class MissionObjectiveType : uint8_t {
    StormShieldDefense,
    FightTheStormAtlas,
    RetrieveTheData,
    RescueTheSurvivors,
    DungeonCrypt,
    MythicStormKingBoss
};

enum class MskPhase : uint8_t {
    MiniBossWave,
    WeakpointCrystals,
    HornDamageWindow,
    FinalEnrage,
    Victory
};

struct HeroLoadout {
    std::string commander_id;
    std::string team_perk_id;
    std::vector<std::string> support_heroes;
};

struct StwMissionState {
    StwZone zone = StwZone::Stonewood;
    MissionObjectiveType objective = MissionObjectiveType::StormShieldDefense;
    int ssd_level = 1;
    int current_wave = 0;
    int total_waves = 5;
    float objective_health = 10000.0f;
    float wave_timer_sec = 0.0f;
    MskPhase msk_phase = MskPhase::MiniBossWave;
    int msk_crystals_destroyed = 0;
    int msk_horns_broken = 0;
    bool active = false;
};

class StwCampaignManager {
public:
    static StwCampaignManager& Get();

    bool IsAllowedStwTemplate(const std::string& template_id) const;
    void StartMission(StwZone zone, MissionObjectiveType objective, int ssd_level = 1);
    void Tick(float delta_seconds);
    void OnEnemyKilled(const std::string& enemy_class, bool is_miniboss);
    void OnMskCrystalDestroyed();
    void OnMskHornBroken();
    bool CraftSchematic(void* player_controller, const std::string& schematic_id, int tier);
    bool CraftWorldItem(void* player_controller, const std::string& schematic_id, int tier);
    void ApplyHeroLoadout(void* player_controller, const HeroLoadout& loadout);
    void SetPlayerAccount(const std::string& account_id);
    const std::string& PlayerAccount() const { return player_account_; }
    void CompleteMission();
    void GrantMskMythicCache();

    const StwMissionState& GetState() const { return state_; }

private:
    StwCampaignManager() = default;
    void SpawnWaveDirector(float delta_seconds);
    void SendReward(bool msk_cache);

    StwMissionState state_{};
    float spawn_accumulator_ = 0.0f;
    std::string player_account_ = "ProjectR_OfflineUser";
    bool msk_reward_sent_ = false;
    bool mission_reward_sent_ = false;
};

} // namespace ProjectR::STW
