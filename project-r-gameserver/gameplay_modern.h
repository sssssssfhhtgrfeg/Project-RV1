#pragma once

// Modern gameplay mechanics with feature-flag fallback for old builds:
// Sidekicks, DBNO/Reboot overhaul (self revive, DBNO sprint, roll & tumble,
// drivable Reboot Vans), Simple Building, Wingsuits, Ledge Jump/Wall Kick and
// the complete modern locker + 4-pass progression (Battle, OG, Music, LEGO).

#include "ue_reflection.h"

#include <array>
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

enum class PassKind : int {
    Battle = 0,
    OG = 1,
    Music = 2,
    LEGO = 3,
    Count = 4,
};

struct LockerLoadout {
    std::string Character;
    std::string Backpack;
    std::string Pickaxe;
    std::string Glider;
    std::string SkyDiveContrail;
    std::string Kicks;
    std::string Sidekick;
    std::string JamTrack;
    std::string Instrument;
    std::string Vehicle;
    std::string LegoKit;
};

struct SidekickCompanion {
    std::string OwnerAccount;
    std::string SidekickId;
    ProjectR::UE::UObject* Actor = nullptr;
    FVector Location{};
    int State = 0; // 0 following, 1 idle/emoting, 2 hidden
    double EmoteTimer = 0.0;
    double NextTickIn = 0.0;
};

struct RebootVanState {
    FVector Location{};
    FVector Velocity{};
    double Health = 800.0;
    bool Drivable = true;
    bool Activated = false;
    std::string DriverAccount;
    uint32_t Seats = 4;
    ProjectR::UE::UObject* Actor = nullptr;
};

struct PassProgress {
    int Tier = 0;
    int Xp = 0;
    int XpIntoCurrentTier = 0;
    int TiersPerLevel = 10000;
    int MaxTier = 100;
    int ClaimedTier = -1;
    bool Gold = false;
};

struct PlayerModernState {
    std::string AccountId;
    LockerLoadout Loadout;
    bool Dbno = false;
    bool Downed = false;
    bool SelfReviving = false;
    bool DbnoSprinting = false;
    bool RollTumbling = false;
    bool SimpleBuilding = true;
    bool TurboBuilding = true;
    bool WingsuitDeployed = false;
    bool AllowBuilding = true;
    bool AllowSelfRevive = true;
    bool AllowDbnoSprint = true;
    bool AllowRollTumble = true;
    bool AllowWingsuit = false;
    bool SelfReviveDeviceGranted = false;
    bool AllowLedgeJump = true;
    bool AllowSidekicks = true;
    bool OvershieldEnabled = false;
    double OvershieldRegenDelay = 5.0;
    double BleedOutRemaining = 0.0;
    double BleedOutMax = 100.0;
    double SelfReviveProgress = 0.0;
    double SelfReviveSeconds = 10.0;
    double Stamina = 100.0;
    double Health = 100.0;
    double MaxHealth = 100.0;
    double Overshield = 0.0;
    double OvershieldMax = 0.0;
    double LastDamageTime = -1000.0;
    double RollTumbleTime = 0.0;
    double WingsuitAltitude = 0.0;
    int Eliminations = 0;
    int Wins = 0;
    int Materials = 500;
    double ElimSiphonPercent = 0.0;
    bool HiddenInStealth = false;
    ProjectR::UE::UObject* Controller = nullptr;
    ProjectR::UE::UObject* Pawn = nullptr;
    // Verified backend custom display name (for example "Carmiela Custom"),
    // applied to PlayerState on spawn and refreshed before elimination/scoreboard events.
    std::string DisplayName;
    FVector LastLocation{};
    SidekickCompanion Sidekick;
    std::array<PassProgress, static_cast<size_t>(PassKind::Count) > Passes{};
    int GoldBars = 0;
};

class GameplayModern {
public:
    static GameplayModern& Instance();

    void Initialize();
    void ResetMatch();
    void Tick(double delta_seconds);

    // Per-player state (created on first access).
    PlayerModernState GetPlayer(const std::string& account_id) const;
    bool SetPlaylistRulesForPlayer(const std::string& account_id, bool allow_building, bool simple_building,
                                   double overshield_max, double overshield_regen_delay,
                                   bool self_revive, bool dbno_sprint, bool roll_tumble, bool wingsuit,
                                   bool ledge_jump, bool sidekicks, double bleed_out);

    // ----- Sidekicks -----
    bool RegisterSidekick(const std::string& account, const std::string& sidekick_id);
    bool SpawnSidekickActor(const std::string& account);
    bool UpdateSidekickCosmetic(const std::string& account, const std::string& sidekick_id);
    bool SetWingsuitAllowed(const std::string& account, bool allowed);
    void OnElimination(const std::string& account, bool was_win = false);
    bool SetStealth(const std::string& account, bool hidden);
    void TickSidekicks(double dt);
    SidekickCompanion SidekickOf(const std::string& account) const;

    // ----- DBNO & Reboot overhaul -----
    bool ApplyDBNO(const std::string& account, double bleed_out_seconds = 100.0);
    bool GrantSelfRevive(const std::string& account); // Athena_SelfRevive device + solo DBNO
    bool IsSelfReviveGranted(const std::string& account) const;
    bool StartSelfRevive(const std::string& account); // WID_SelfRevive, 10s channel
    bool SelfReviveTick(const std::string& account, double dt);
    bool CancelSelfRevive(const std::string& account);
    bool StartDBNOSprint(const std::string& account);
    void StopDBNOSprint(const std::string& account);
    bool ApplyRollTumble(const std::string& account, double fall_height);
    bool ApplyDamage(const std::string& account, double amount, double overshield_regen_delay = 5.0);
    bool RevivePlayer(const std::string& account);
    bool TickDBNO(const std::string& account, double dt);
    bool SpawnRebootVan(const FVector& location);
    // Registers an already-spawned vehicle actor (auto-updated vehicle classes)
    // with the drivable offline vehicle table.
    size_t RegisterVehicleActor(const FVector& location, ProjectR::UE::UObject* actor, bool reboot_van = false);
    bool BoardRebootVan(const std::string& account, size_t van_index);
    void ExitRebootVan(const std::string& account);
    bool DriveRebootVan(const std::string& account, double dt, double throttle, double steer);
    void TickRebootVans(double dt);
    std::vector<RebootVanState> RebootVans() const;
    size_t RebootVanCount() const;

    // ----- Traversal & building -----
    bool ToggleSimpleBuilding(const std::string& account, bool enabled);
    bool ToggleTurboBuilding(const std::string& account, bool enabled);
    bool ValidateBuildPlacement(const std::string& account, const std::string& piece_id, const FVector& location,
                                double build_cost = 10.0);
    bool DeployWingsuit(const std::string& account, double altitude);
    bool EndWingsuit(const std::string& account);
    bool TryLedgeJump(const std::string& account, const FVector& from, const FVector& to, bool wall_kick,
                      double* out_stamina = nullptr);

    // ----- Complete locker -----
    static std::vector<std::string> LockerSlotNames();
    bool UpdateLoadoutSlot(const std::string& account, const std::string& slot, const std::string& value);
    LockerLoadout LoadoutOf(const std::string& account) const;
    std::string LoadoutJson(const std::string& account) const;

    // ----- 4-pass progression -----
    static const char* PassName(PassKind kind);
    void AddPassXp(const std::string& account, const std::string& source_mode, int amount,
                   std::array<PassProgress, 4>* out_passes = nullptr);
    bool ClaimPassTier(const std::string& account, PassKind kind, int tier);
    PassProgress CurrentPass(const std::string& account, PassKind kind) const;
    bool AddGoldBars(const std::string& account, int amount);
    bool SpendGoldBars(const std::string& account, int amount);

    // ----- Engine hooks -----
    void HookOnPlayerSpawned(ProjectR::UE::UObject* controller);
    void HookOnPlayerEliminated(ProjectR::UE::UObject* controller, const std::string& mode);

private:
    GameplayModern() = default;
    ProjectR::UE::UObject* SpawnFollowerActor(const std::string& class_name, const FVector& location);
    void ApplyPassXpLocked(PlayerModernState& state, PassKind kind, int amount);

    mutable std::mutex Mutex_;
    std::unordered_map<std::string, PlayerModernState> Players_;
    std::vector<SidekickCompanion> Sidekicks_;
    std::vector<RebootVanState> RebootVans_;
    std::unordered_map<std::string, size_t> DrivingVan_;
    bool Initialized_ = false;
};

} // namespace ProjectR::Server
