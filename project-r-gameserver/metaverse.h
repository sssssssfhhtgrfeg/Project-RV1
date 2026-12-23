#pragma once

// Metaverse and first-person modes: LEGO Fortnite Odyssey/Brick Life,
// Fortnite Festival, Ballistic 5v5 and Rocket Racing. Active whenever the
// mounted build contains the matching playlists/assets.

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

enum class MetaverseExperience {
    None,
    LEGO_Odyssey,
    LEGO_BrickLife,
    FestivalMainStage,
    FestivalJamStage,
    FestivalBattleStage,
    Ballistic,
    RocketRacing,
};

struct LegoVillager {
    std::string Name;
    std::string Job;
    std::string Home;
    double Happiness = 50.0;
};

struct LegoCraftingStation {
    std::string Type;
    FVector Location{};
    bool Active = true;
};

struct LegoWorldState {
    int64_t Bricks = 0;
    double Hunger = 100.0;
    double Temperature = 37.0;
    int Level = 1;
    int64_t Xp = 0;
    std::vector<LegoVillager> Villagers;
    std::vector<LegoCraftingStation> Stations;
    std::vector<std::string> PlacedBlueprints;
    std::vector<std::string> Jobs;
    std::vector<std::string> Housing;
    int CreatureCount = 0;
};

struct FestivalState {
    std::string Stage;
    std::string CurrentSong;
    int Score = 0;
    int Combo = 0;
    int MaxCombo = 0;
    double SongTime = 0.0;
    double SongLength = 180.0;
    int NotesHit = 0;
    int NotesMissed = 0;
    std::string Difficulty = "Medium";
    bool Playing = false;
    std::vector<std::string> JamLoop;
};

struct BallisticState {
    int RoundsPlayed = 0;
    int ScoreTeam0 = 0;
    int ScoreTeam1 = 0;
    int Credits = 800;
    bool BuyPhase = true;
    double PhaseTimeRemaining = 20.0;
    int RiftPointTeam = -1; // -1 unattacked, 0/1 planting team
    double PlantProgress = 0.0;
    double DefuseProgress = 0.0;
    bool RiftPointPlanted = false;
    bool FirstPersonViewmodel = true;
    std::vector<std::string> Team0Loadout;
    std::vector<std::string> Team1Loadout;
};

struct RaceCarState {
    std::string CarId;
    double Speed = 0.0;
    double Boost = 100.0;
    double DriftCharge = 0.0;
    int Lap = 1;
    int TotalLaps = 3;
    int NextCheckpoint = 0;
    double RaceTime = 0.0;
    double LastLapTime = 0.0;
    double BestLapTime = 0.0;
    bool Finished = false;
    bool Drifting = false;
    int CheckpointsHit = 0;
    int WrongWayCount = 0;
};

class MetaverseManager {
public:
    static MetaverseManager& Instance();

    void Initialize();
    void Reset();
    void Tick(double delta_seconds);
    MetaverseExperience Active() const;
    bool IsActive(MetaverseExperience exp) const;
    bool StartExperience(MetaverseExperience exp, int player_count);
    bool StartFromPlaylist(const std::string& playlist_id);
    static MetaverseExperience ExperienceForPlaylist(const std::string& playlist_id);
    static const char* ExperienceName(MetaverseExperience exp);

    // ----- LEGO Fortnite -----
    LegoWorldState Lego() const;
    int64_t AddBricks(int64_t amount);
    int64_t CraftLegoItem(const std::string& recipe);
    bool PlaceBlueprint(const std::string& piece, const FVector& location, FVector& out_snapped);
    bool AddVillager(const std::string& name, const std::string& job, const std::string& home = "");
    bool AssignJob(const std::string& villager_name, const std::string& job);
    bool AssignHome(const std::string& villager_name, const std::string& home);
    bool BuildCraftingStation(const std::string& type, const FVector& location);
    static std::vector<std::string> LegoRecipes();
    void TickLego(double delta_seconds);
    std::string SerializeLegoState() const;
    bool PersistLegoState(); // POST /api/projectr/stw/campaign/... style world save via backend

    // ----- Fortnite Festival -----
    FestivalState Festival() const;
    std::vector<std::string> SongCatalog() const;
    std::vector<std::string> JamLoopCatalog() const;
    bool StartSong(const std::string& song, const std::string& stage);
    int ScoreRhythmNote(int lane, int quality); // quality 0 miss, 1 ok, 2 good, 3 perfect
    void TickFestival(double delta_seconds);

    // ----- Ballistic -----
    BallisticState Ballistic() const;
    bool StartBuyPhase();
    bool BuyWeapon(int team_index, const std::string& weapon_id, int cost);
    void EndBuyPhase();
    int PlantRiftPoint(int team_index);
    int DefuseRiftPoint(int team_index);
    bool SetFirstPersonViewmodel(bool enabled);
    int RoundScore(int team_index) const;
    void TickBallistic(double delta_seconds);

    // ----- Rocket Racing -----
    std::vector<RaceCarState> RaceCars() const;
    bool RegisterRaceCar(const std::string& car_id, int total_laps = 3);
    bool TriggerBoost(const std::string& car_id);
    bool TriggerDrift(const std::string& car_id, bool start, double delta_seconds);
    bool RegisterCheckpoint(const std::string& car_id, int checkpoint_index);
    void TickRace(double delta_seconds);

private:
    MetaverseManager() = default;

    mutable std::mutex Mutex_;
    MetaverseExperience Active_ = MetaverseExperience::None;
    bool Initialized_ = false;
    LegoWorldState Lego_{};
    FestivalState Festival_{};
    BallisticState Ballistic_{};
    std::vector<RaceCarState> Cars_;
};

} // namespace ProjectR::Server
