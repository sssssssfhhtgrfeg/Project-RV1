#pragma once

// Mode families, per-playlist rules and match runtime for every Fortnite mode
// from Chapter 1 through Chapter 7+, Save the World and the metaverse modes.

#include "ue_reflection.h"

#include <cstdint>
#include <string>
#include <vector>

namespace ProjectR::Server {

using ProjectR::UE::FVector;
using ProjectR::UE::FQuat;
using ProjectR::UE::FRotator;
using ProjectR::UE::FTransform;
using ProjectR::UE::UObject;

enum class GamePlaylistMode {
    BattleRoyale,
    ZeroBuild,
    Reload,
    PartyRoyale,
    Creative,
    SaveTheWorld,
    OG,
    Blitz,
    RespawnRumble,
    Boxfights,
    Delulu,
    LargeTeam,
    PveBoss,
    Specialty,
    Impostors,
    LEGO,
    Festival,
    Ballistic,
    RocketRacing,
};

enum class PlaylistFamily {
    Unknown = 0,
    BattleRoyale,
    Ranked,
    OG,
    ZeroBuild,
    Reload,
    Blitz,
    LargeTeam,
    RespawnRumble,
    Boxfights,
    Delulu,
    PveBoss,
    Specialty,
    PartyRoyale,
    Impostors,
    Creative,
    SaveTheWorld,
    LEGO_Odyssey,
    LEGO_BrickLife,
    Festival,
    Ballistic,
    RocketRacing,
};

struct MatchRewardPayload {
    std::string mode;
    std::string account_id = "ProjectR_OfflineUser";
    uint32_t eliminations = 0;
    bool victory_royale = false;
    uint32_t creative_minutes = 0;
    bool stw_mission_completed = false;
    uint64_t xp_earned = 0;
    uint64_t hero_xp = 0;
    uint64_t venture_xp = 0;
    std::vector<std::string> schematics;
    std::string stw_mission_id;
    std::string reward_source;
    bool msk_mythic_cache = false;
    // Human-only competitive commit metadata. AI/bot payloads are blocked at
    // C++ before any HTTP request and again by Rust `commit_match` (403).
    bool is_bot = false;
    uint32_t placement = 0;
    std::string event_id;
    std::string playlist_id;
    std::string stage;
    uint32_t game_index = 0;
    std::string target; // arena, ranked, cup, fncs
};

// Complete rule set for one playlist. Built from the family classifier plus
// per-playlist tuning, so any playlist discovered in any build gets sane rules.
struct PlaylistRules {
    std::string PlaylistId;
    std::string DisplayName;
    PlaylistFamily Family = PlaylistFamily::Unknown;
    GamePlaylistMode Mode = GamePlaylistMode::BattleRoyale;
    std::vector<std::string> Tags;

    // Teams and population
    int MaxPlayers = 100;
    int TeamSize = 1;
    int MaxTeams = 100;
    int BotFillCap = 99;
    bool AllowBots = true;
    double LobbyCountdownSeconds = 35.0;
    bool AutoBotBackfill = true;

    // Building
    bool AllowBuilding = true;
    bool AllowEditing = true;
    bool TurboBuild = true;
    bool SimpleBuilding = true;
    bool BuildsResetOnRound = false;
    int MaterialsStart = 500;
    int WoodMaterialCap = 500;
    int StoneMaterialCap = 500;
    int MetalMaterialCap = 500;

    // Health, shields, DBNO
    bool OvershieldEnabled = false;
    double OvershieldMax = 0.0;
    double OvershieldRegenDelay = 0.0;
    double StartingHealth = 100.0;
    double StartingShield = 0.0;
    double DownedBleedOut = 100.0;
    bool SelfRevive = true;
    bool DbnoSprint = true;
    bool RollTumble = true;

    // Respawn, reboot, storm, bus
    bool RespawnEnabled = false;
    bool RespawnOnTeamWipe = false;
    double RespawnTimerSeconds = 0.0;
    bool DisableRespawnLate = true;
    bool RespawnDisabledLateCircle = false;
    bool RebootVans = true;
    bool RebootVansDrivable = true;
    double StormSpeedMultiplier = 1.0;
    int StormPhases = 9;
    bool BattleBus = true;
    double ElimSiphonPercent = 0.0;
    bool StormSurgeEnabled = false;
    double StormSurgeThreshold = 150.0;

    // Loot
    bool ClassicLoot = false;
    std::string LootPool = "br_standard";
    std::vector<std::string> StartingWeapons;
    int StartingGoldBars = 0;
    int MinWeaponTier = 1;
    int MaxWeaponTier = 6;
    std::vector<std::string> AllowedWeaponCategories;
    bool AutoSwapOnElim = false;
    std::vector<std::string> DowngradeChain;
    int ShieldDrops = 0;
    double HarvestMultiplier = 1.0;
    double LootSpawnMultiplier = 1.0;
    double WeaponDamageMultiplier = 1.0;

    // Traversal
    bool Wingsuit = false;
    bool LedgeJump = true;
    bool Sidekicks = true;
    double VoiceRadiusUnits = 0.0;
    bool TruceBetrayal = false;
    bool InstantLoadoutRespawn = false;
    bool InventoryRetentionOnRespawn = false;
    bool GliderRedeploy = false;
    double GravityScale = 1.0;
    bool SmallZone = false;

    // Scoring and rounds
    bool RoundBased = false;
    int RoundCount = 0;
    int EliminationGoal = 0;
    int ScoreLimit = 0;
    double ScorePerElim = 1.0;
    double BoxRadius = 1200.0;

    // LTM specifics
    bool BarrierEnabled = false;
    int MascotCount = 0;
    int CapturePoints = 0;
    bool RisingLava = false;
    double LavaRiseSpeed = 0.0;
    bool MaterialRegen = false;
    bool SkyRings = false;
    bool JewelSafes = false;
    int JewelCount = 0;
    int EscapeVans = 0;
    int SkyRingCount = 0;
    bool ImpostorRoles = false;
    int ImpostorTaskCount = 0;
    bool FirstPersonOnly = false;
    bool BuyPhaseEnabled = false;
    int StartingCredits = 800;
    bool BotGrenades = false;
    bool CustomMatchSettings = false;

    // Creative / Save the World / Metaverse
    bool Creative = false;
    bool CreativePhone = false;
    bool Stw = false;
    std::string StwMission;
    std::string StwZone;
    std::string MetaverseKind; // lego_odyssey, lego_brick_life, festival, ballistic, rocket_racing
    bool SocialHub = false;
    bool RankedPoints = false;
    int RankedHypePerElim = 0;

    std::vector<std::string> Notes;
};

struct MatchRuntime {
    bool Running = false;
    double Elapsed = 0.0;
    double TimeScale = 1.0;
    double GravityScale = 1.0;
    uint64_t Tick = 0;

    // Lobby countdown and automatic AI backfill.
    bool LobbyCountdownActive = false;
    double LobbyCountdownRemaining = 0.0;
    bool BotBackfillPending = false;
    bool BotBackfillDone = false;
    int HumanPlayersAtStart = 0;

    // Storm
    int StormPhase = 0;
    int StormMaxPhases = 9;
    double StormRadius = 250000.0;
    double StormTargetRadius = 250000.0;
    FVector StormCenter{};
    double StormNextMoveIn = 60.0;
    bool LateCircle = false;
    bool StormEnded = false;

    // LTM runtime
    double LavaHeight = 0.0;
    double NextRespawnCheckIn = 0.0;
    int AliveTeams = 0;
    int AlivePlayers = 0;
    int RoundIndex = 0;
    int RoundsWon[8] = {0, 0, 0, 0, 0, 0, 0, 0};
    int Score[2] = {0, 0};
    int CapturePointsOwned = 0;
    int JewelsSecured = 0;
    int SkyRingsCleared = 0;
    int MascotsAlive = 0;
    int ImpostorMeetings = 0;
    int InventoryGoldBars = 0;
    int EliminationsTotal = 0;
    double RangeToSafeZone = 0.0;
    std::string Winner;
    std::vector<std::string> GrantedWeapons;
    std::vector<std::string> ActiveMutators;
};

class GameModeManager {
public:
    static GameModeManager& Instance();

    bool Start(uint16_t udp_port, uint32_t tick_rate_hz);
    void Stop();
    bool IsRunning() const;

    void SetPlaylist(const std::string& playlist_id);
    void SetBuildVersion(const std::string& version);
    std::string CurrentBuildVersion() const;
    std::string CurrentPlaylist() const;
    bool PlaylistExplicit() const;
    GamePlaylistMode CurrentMode() const;
    PlaylistRules CurrentRules() const;
    MatchRuntime Runtime() const;
    void ResetMatchRuntime();
    void SetTimeScale(double scale);
    uint32_t TickRate() const;
    uint64_t TickCount() const;

    // Host controls. Called by the UDP net layer when a host sends a command.
    bool ApplyHostCommand(const std::string& command, const std::string& argument);
    // Live event modifier applied to the runtime (low_gravity, storm_surge, ...).
    void ApplyEventModifier(const std::string& modifier, const std::string& event_id);
    void StartMatch();
    void EndMatch();
    // Re-applies Siphon, 500/500/500 mat caps and Storm Surge through runtime
    // UObject/FProperty reflection (safe fallback when UE is not attached).
    bool ApplyCompetitiveReflectionNow();
    // Spawns the automatic AI backfill once the lobby countdown reaches zero.
    void ApplyPendingBotBackfill();

    // Runs one simulation step. Also exposed for offline tests.
    void TickOnce(double delta_seconds);

private:
    GameModeManager() = default;
    void TickLoop();
    void TickRules(double dt);
};

// Family helpers shared with the playlist registry and tests.
PlaylistFamily ClassifyPlaylistFamily(const std::string& raw_id);
const char* FamilyName(PlaylistFamily family);
GamePlaylistMode ModeForFamily(PlaylistFamily family);
PlaylistRules BuildRulesForPlaylist(const std::string& playlist_id);
// Applies playlist loot overrides (Solid Gold legendary-only, sniper-only, etc.).
bool LootPoolAllowsWeapon(const PlaylistRules& rules, const std::string& weapon_id);
std::string LootPoolDefaultWeapon(const PlaylistRules& rules);
std::vector<std::string> FilterLootDrops(const PlaylistRules& rules,
                                         const std::vector<std::string>& drops);

} // namespace ProjectR::Server
