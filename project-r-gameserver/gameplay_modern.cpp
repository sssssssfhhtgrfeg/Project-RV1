#include "gameplay_modern.h"

#include "gamemodes.h"
#include "sandbox.h"
#include "ue_helpers.h"

#include <algorithm>
#include <cmath>
#include <sstream>

namespace ProjectR::Server {

namespace {

constexpr int kXpPerTier = 10000;
constexpr int kMaxTier = 100;
constexpr const char* kPassNames[4] = {"Battle Pass", "OG Pass", "Music Pass", "LEGO Pass"};
constexpr double kSelfReviveSeconds = 10.0;
constexpr double kMeleeFollowDistance = 5000.0;

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string JsonEscape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (unsigned char c : s) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) out += ' ';
                else out.push_back(static_cast<char>(c));
        }
    }
    return out;
}

FVector ReadPawnLocationOrZero(const PlayerModernState& state) {
    if (!state.Pawn) return state.LastLocation;
    FVector loc{};
    if (ProjectR::UE::ReadActorLocation(state.Pawn, loc)) return loc;
    return state.LastLocation;
}

} // namespace

GameplayModern& GameplayModern::Instance() {
    static GameplayModern inst;
    return inst;
}

void GameplayModern::Initialize() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Initialized_) return;
    Initialized_ = true;
    Players_.clear();
    Sidekicks_.clear();
    RebootVans_.clear();
    DrivingVan_.clear();
}

void GameplayModern::ResetMatch() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Players_.clear();
    Sidekicks_.clear();
    RebootVans_.clear();
    DrivingVan_.clear();
}

const char* GameplayModern::PassName(PassKind kind) {
    const int idx = static_cast<int>(kind);
    if (idx < 0 || idx >= 4) return "Pass";
    return kPassNames[idx];
}

std::vector<std::string> GameplayModern::LockerSlotNames() {
    return {"Character", "Backpack", "Pickaxe", "Glider", "SkyDiveContrail", "Dance", "ItemWrap",
            "Kicks", "Sidekick", "JamTrack", "Instrument", "Vehicle", "LegoKit"};
}

PlayerModernState GameplayModern::GetPlayer(const std::string& account_id) const {
    const std::string account = account_id.empty() ? "ProjectR_OfflineUser" : account_id;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account);
    if (it != Players_.end()) return it->second;
    PlayerModernState fresh;
    fresh.AccountId = account;
    for (int i = 0; i < static_cast<int>(PassKind::Count); ++i) {
        fresh.Passes[static_cast<size_t>(i)].TiersPerLevel = kXpPerTier;
        fresh.Passes[static_cast<size_t>(i)].MaxTier = kMaxTier;
    }
    return fresh;
}

bool GameplayModern::SetPlaylistRulesForPlayer(const std::string& account_id, bool allow_building,
                                               bool simple_building, double overshield_max,
                                               double overshield_regen_delay, bool self_revive, bool dbno_sprint,
                                               bool roll_tumble, bool wingsuit, bool ledge_jump, bool sidekicks,
                                               double bleed_out) {
    const std::string account = account_id.empty() ? "ProjectR_OfflineUser" : account_id;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto& player = Players_[account];
    if (player.AccountId.empty()) player.AccountId = account;
    for (int i = 0; i < static_cast<int>(PassKind::Count); ++i) {
        if (player.Passes[static_cast<size_t>(i)].TiersPerLevel == 0) {
            player.Passes[static_cast<size_t>(i)].TiersPerLevel = kXpPerTier;
            player.Passes[static_cast<size_t>(i)].MaxTier = kMaxTier;
        }
    }
    player.AllowBuilding = allow_building;
    player.SimpleBuilding = simple_building && allow_building;
    player.TurboBuilding = allow_building;
    player.OvershieldEnabled = overshield_max > 0.0;
    player.OvershieldMax = std::max(0.0, overshield_max);
    player.Overshield = std::min(player.Overshield, player.OvershieldMax);
    player.OvershieldRegenDelay = std::max(0.0, overshield_regen_delay);
    player.AllowSelfRevive = self_revive;
    player.AllowDbnoSprint = dbno_sprint;
    player.AllowRollTumble = roll_tumble;
    player.AllowWingsuit = wingsuit;
    player.AllowLedgeJump = ledge_jump;
    player.AllowSidekicks = sidekicks;
    if (bleed_out > 0.0) player.BleedOutMax = bleed_out;
    const PlaylistRules active = GameModeManager::Instance().CurrentRules();
    if (active.StartingHealth > 0.0) {
        const bool health_cap_changed = player.MaxHealth != active.StartingHealth;
        player.MaxHealth = active.StartingHealth;
        if (player.Health <= 0.0 || player.Health > player.MaxHealth || health_cap_changed) {
            player.Health = player.MaxHealth;
        }
    }
    return true;
}

// ---------------------------------------------------------------------------
// Sidekicks
// ---------------------------------------------------------------------------

ProjectR::UE::UObject* GameplayModern::SpawnFollowerActor(const std::string& class_name,
                                                         const FVector& location) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = r.GetWorld();
    if (!world) return nullptr;
    ProjectR::UE::UObject* cls = r.FindClass(class_name);
    if (!cls) return nullptr;
    return ProjectR::UE::SpawnActorThroughWorld(world, cls, location, FRotator{});
}

bool GameplayModern::RegisterSidekick(const std::string& account, const std::string& sidekick_id) {
    if (sidekick_id.empty()) return false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[account.empty() ? "ProjectR_OfflineUser" : account];
        if (player.AccountId.empty()) player.AccountId = account.empty() ? "ProjectR_OfflineUser" : account;
        player.Loadout.Sidekick = sidekick_id;
        player.Sidekick.OwnerAccount = player.AccountId;
        player.Sidekick.SidekickId = sidekick_id;
        if (player.Sidekick.State == 2) player.Sidekick.State = 0;
        const std::string owner = player.AccountId;
        bool exists = false;
        for (auto& s : Sidekicks_) {
            if (s.OwnerAccount == owner) {
                s.SidekickId = sidekick_id;
                exists = true;
                break;
            }
        }
        if (!exists) {
            SidekickCompanion comp;
            comp.OwnerAccount = owner;
            comp.SidekickId = sidekick_id;
            comp.Location = player.LastLocation;
            Sidekicks_.push_back(comp);
        }
    }
    SpawnSidekickActor(account);
    return true;
}

bool GameplayModern::SpawnSidekickActor(const std::string& account) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::string sidekick_id;
    FVector location{};
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(owner);
        if (it == Players_.end() || it->second.Loadout.Sidekick.empty()) return false;
        sidekick_id = it->second.Loadout.Sidekick;
        location = ReadPawnLocationOrZero(it->second);
    }
    ProjectR::UE::UObject* actor = SpawnFollowerActor("FortSidekick", location);
    if (!actor) actor = SpawnFollowerActor("AthenaSidekick", location);
    if (!actor) actor = SpawnFollowerActor("FortPawn", location);
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& s : Sidekicks_) {
        if (s.OwnerAccount != owner) continue;
        s.SidekickId = sidekick_id;
        s.Actor = actor;
        s.Location = location;
        if (auto it = Players_.find(owner); it != Players_.end()) it->second.Sidekick = s;
        return true;
    }
    SidekickCompanion comp;
    comp.OwnerAccount = owner;
    comp.SidekickId = sidekick_id;
    comp.Actor = actor;
    comp.Location = location;
    Sidekicks_.push_back(comp);
    if (auto it = Players_.find(owner); it != Players_.end()) it->second.Sidekick = comp;
    return true;
}

bool GameplayModern::UpdateSidekickCosmetic(const std::string& account, const std::string& sidekick_id) {
    return RegisterSidekick(account, sidekick_id);
}

bool GameplayModern::SetWingsuitAllowed(const std::string& account, bool allowed) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto& player = Players_[owner];
    if (player.AccountId.empty()) player.AccountId = owner;
    player.AllowWingsuit = allowed;
    return true;
}

bool GameplayModern::GrantSelfRevive(const std::string& account) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[owner];
        if (player.AccountId.empty()) player.AccountId = owner;
        player.AllowSelfRevive = true;
        player.SelfReviveDeviceGranted = true;
        if (player.MaxHealth <= 0.0) player.MaxHealth = 100.0;
        if (!player.Dbno) player.Health = player.MaxHealth;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bHasSelfRevive", true);
        r.SetBoolProperty(pawn, "bSelfReviveAvailable", true);
        r.SetIntProperty(pawn, "SelfReviveCharges", 1);
    }
    return true;
}

bool GameplayModern::IsSelfReviveGranted(const std::string& account) const {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(owner);
    return it != Players_.end() && it->second.SelfReviveDeviceGranted;
}

void GameplayModern::OnElimination(const std::string& account, bool was_win) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* actor = nullptr;
    FVector location{};
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[owner];
        if (player.AccountId.empty()) player.AccountId = owner;
        player.Eliminations++;
        if (was_win) player.Wins++;
        player.Sidekick.EmoteTimer = 2.5;
        player.Sidekick.State = 1;
        actor = player.Sidekick.Actor;
        location = ReadPawnLocationOrZero(player);
        for (auto& s : Sidekicks_) {
            if (s.OwnerAccount == owner) {
                s.EmoteTimer = 2.5;
                s.State = 1;
                s.Actor = actor ? actor : s.Actor;
            }
        }
    }
    // Refresh the PlayerState display name before the elimination feed and
    // scoreboard callbacks run so custom names never fall back to IDs.
    {
        ProjectR::UE::UObject* controller = nullptr;
        std::string display_name;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = Players_.find(owner);
            if (it != Players_.end()) {
                controller = it->second.Controller;
                display_name = it->second.DisplayName;
            }
        }
        if (controller && !display_name.empty()) {
            ProjectR::UE::HydratePlayerDisplayName(controller, display_name);
            for (const char* fn : {"OnScoreChanged", "UpdateScoreboard", "RefreshScoreboard"}) {
                if (ProjectR::UE::ReflectionResolver::Instance().HasFunction(controller, fn)) {
                    ProjectR::UE::ReflectionResolver::Instance().CallFunction(controller, fn);
                }
            }
        }
    }
    if (actor) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        std::wstring wide = ProjectR::UE::WidenAscii(was_win ? "Emote_Victory" : "Emote_Elimination");
        ProjectR::UE::FString emote = ProjectR::UE::TempFString(wide);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("EmoteId", &emote, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Raw("Emote", &emote, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Bool("bIsWin", was_win));
        r.CallFunction(actor, "PlayEmote", args);
        r.CallFunction(actor, was_win ? "OnVictoryEmote" : "OnEliminationEmote", args);
    }
    (void)location;
}

bool GameplayModern::SetStealth(const std::string& account, bool hidden) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* actor = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[owner];
        if (player.AccountId.empty()) player.AccountId = owner;
        player.HiddenInStealth = hidden;
        player.Sidekick.State = hidden ? 2 : 0;
        actor = player.Sidekick.Actor;
        for (auto& s : Sidekicks_) {
            if (s.OwnerAccount == owner) {
                s.State = hidden ? 2 : 0;
                if (!actor) actor = s.Actor;
            }
        }
    }
    if (actor) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Bool("bNewHidden", hidden));
        r.CallFunction(actor, "SetActorHiddenInGame", args);
        r.CallFunction(actor, "SetHidden", args);
    }
    return true;
}

void GameplayModern::TickSidekicks(double dt) {
    struct Move {
        ProjectR::UE::UObject* Actor;
        FVector Target;
        bool Hidden;
        bool HasTarget;
    };
    std::vector<Move> moves;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& s : Sidekicks_) {
            auto pit = Players_.find(s.OwnerAccount);
            if (pit == Players_.end()) continue;
            PlayerModernState& player = pit->second;
            if (s.EmoteTimer > 0.0) {
                s.EmoteTimer -= dt;
                if (s.EmoteTimer <= 0.0 && s.State == 1) s.State = 0;
            }
            if (s.State == 2 || player.HiddenInStealth) {
                s.State = 2;
                if (s.Actor) moves.push_back({s.Actor, s.Location, true, false});
                if (s.Actor) s.Actor = s.Actor; // actor stays hidden until stealth ends
                continue;
            }
            const FVector owner_loc = ReadPawnLocationOrZero(player);
            // Follow behind and to the right of the owner.
            const FVector target(owner_loc.X - 120.0, owner_loc.Y + 90.0, owner_loc.Z);
            const FVector delta = target - s.Location;
            const double dist = delta.Size();
            if (dist > 40.0) {
                const double step = std::min(dist, 420.0 * dt + dist * 0.05);
                s.Location = s.Location + delta * (step / dist);
            }
            player.Sidekick.Location = s.Location;
            player.Sidekick.State = s.State;
            if (s.Actor) {
                moves.push_back({s.Actor, s.Location, false, true});
                // Teleport catch-up if the sidekick falls too far behind.
                if (dist > kMeleeFollowDistance) {
                    s.Location = target;
                    moves.back().Target = target;
                }
            }
        }
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    for (const auto& move : moves) {
        if (!move.Actor) continue;
        std::vector<ProjectR::UE::FunctionArg> hidden_args;
        hidden_args.push_back(ProjectR::UE::FunctionArg::Bool("bNewHidden", move.Hidden));
        r.CallFunction(move.Actor, "SetActorHiddenInGame", hidden_args);
        if (move.HasTarget) {
            FVector loc = move.Target;
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Raw("NewLocation", &loc, sizeof(FVector)));
            args.push_back(ProjectR::UE::FunctionArg::Raw("Location", &loc, sizeof(FVector)));
            args.push_back(ProjectR::UE::FunctionArg::Bool("bSweep", false));
            args.push_back(ProjectR::UE::FunctionArg::Bool("bTeleport", true));
            r.CallFunction(move.Actor, "K2_SetActorLocation", args);
            r.CallFunction(move.Actor, "SetActorLocation", args);
        }
    }
}

SidekickCompanion GameplayModern::SidekickOf(const std::string& account) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it == Players_.end()) return SidekickCompanion{};
    return it->second.Sidekick;
}

// ---------------------------------------------------------------------------
// DBNO & Reboot overhaul
// ---------------------------------------------------------------------------

bool GameplayModern::ApplyDBNO(const std::string& account, double bleed_out_seconds) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[owner];
        if (player.AccountId.empty()) player.AccountId = owner;
        if (player.Dbno) return false;
        player.Dbno = true;
        player.Downed = true;
        player.SelfReviving = false;
        player.DbnoSprinting = false;
        player.RollTumbling = false;
        player.SelfReviveProgress = 0.0;
        player.BleedOutMax = bleed_out_seconds > 0.0 ? bleed_out_seconds : player.BleedOutMax;
        player.BleedOutRemaining = player.BleedOutMax;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bIsDBNO", true);
        r.SetBoolProperty(pawn, "bIsDowned", true);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Float("BleedOutTime", bleed_out_seconds));
        r.CallFunction(pawn, "OnDBNO", args);
        r.CallFunction(pawn, "TriggerDBNO", args);
    }
    return true;
}

bool GameplayModern::StartSelfRevive(const std::string& account) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(owner);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.Dbno || !player.AllowSelfRevive || player.SelfReviving) return false;
        player.SelfReviving = true;
        player.DbnoSprinting = false;
        player.SelfReviveProgress = 0.0;
        player.SelfReviveSeconds = kSelfReviveSeconds;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bIsSelfReviving", true);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Float("ReviveTime", kSelfReviveSeconds));
        r.CallFunction(pawn, "ServerSelfRevive", args);
    }
    return true;
}

bool GameplayModern::SelfReviveTick(const std::string& account, double dt) {
    ProjectR::UE::UObject* pawn = nullptr;
    bool completed = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end() || !it->second.SelfReviving) return false;
        it->second.SelfReviveProgress += std::max(0.0, dt);
        if (it->second.SelfReviveProgress >= kSelfReviveSeconds) {
            completed = true;
            pawn = it->second.Pawn;
        }
    }
    if (completed) RevivePlayer(account);
    (void)pawn;
    return completed;
}

bool GameplayModern::CancelSelfRevive(const std::string& account) {
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end() || !it->second.SelfReviving) return false;
        it->second.SelfReviving = false;
        it->second.SelfReviveProgress = 0.0;
        pawn = it->second.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) r.SetBoolProperty(pawn, "bIsSelfReviving", false);
    return true;
}

bool GameplayModern::StartDBNOSprint(const std::string& account) {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it == Players_.end()) return false;
    PlayerModernState& player = it->second;
    if (!player.Dbno || !player.AllowDbnoSprint) return false;
    if (player.SelfReviving) {
        player.SelfReviving = false;
        player.SelfReviveProgress = 0.0;
    }
    player.DbnoSprinting = true;
    return true;
}

void GameplayModern::StopDBNOSprint(const std::string& account) {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it != Players_.end()) it->second.DbnoSprinting = false;
}

bool GameplayModern::ApplyRollTumble(const std::string& account, double fall_height) {
    if (fall_height < 250.0) return false;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.AllowRollTumble || player.Stamina < 10.0) return false;
        player.RollTumbling = true;
        player.RollTumbleTime = 0.6;
        player.Stamina -= 10.0;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bIsRolling", true);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Float("FallHeight", fall_height));
        r.CallFunction(pawn, "PlayRollTumble", args);
    }
    return true;
}

bool GameplayModern::ApplyDamage(const std::string& account, double amount, double overshield_regen_delay) {
    if (amount <= 0.0) return false;
    if (Sandbox::Instance().IsGodMode()) return true;
    const PlaylistRules active_rules = GameModeManager::Instance().CurrentRules();
    if (active_rules.WeaponDamageMultiplier <= 0.0) return true;
    amount *= active_rules.WeaponDamageMultiplier;
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* pawn = nullptr;
    bool enter_dbno = false;
    double bleed_out = 100.0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(owner);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        player.OvershieldRegenDelay = std::max(0.0, overshield_regen_delay);
        player.LastDamageTime = GameModeManager::Instance().Runtime().Elapsed;
        if (player.Overshield > 0.0) {
            const double absorbed = std::min(player.Overshield, amount);
            player.Overshield -= absorbed;
            amount -= absorbed;
        }
        pawn = player.Pawn;
        if (amount > 0.0) {
            if (player.Dbno) {
                player.BleedOutRemaining = std::max(0.0, player.BleedOutRemaining - amount * 0.05);
                return true;
            }
            if (player.MaxHealth <= 0.0) player.MaxHealth = 100.0;
            player.Health = std::max(0.0, player.Health - amount);
            if (player.Health <= 0.0 && player.AllowSelfRevive && player.SelfReviveDeviceGranted) {
                // Solo players enter DBNO instead of dying instantly so the
                // granted Self-Revive device can finish its 10s channel.
                enter_dbno = true;
                bleed_out = player.BleedOutMax > 0.0 ? player.BleedOutMax : 100.0;
            }
        }
    }
    if (enter_dbno) {
        return ApplyDBNO(owner, bleed_out);
    }
    if (amount > 0.0) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        if (pawn && r.IsInitialized()) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Float("Damage", amount));
            r.CallFunction(pawn, "ApplyDamage", args);
        }
    }
    return true;
}

bool GameplayModern::RevivePlayer(const std::string& account) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(owner);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.Dbno) return false;
        player.Dbno = false;
        player.Downed = false;
        player.SelfReviving = false;
        player.DbnoSprinting = false;
        player.SelfReviveProgress = 0.0;
        player.BleedOutRemaining = 0.0;
        player.Stamina = 100.0;
        if (player.MaxHealth <= 0.0) player.MaxHealth = 100.0;
        player.Health = player.MaxHealth;
        if (player.OvershieldEnabled) player.Overshield = player.OvershieldMax;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bIsDBNO", false);
        r.SetBoolProperty(pawn, "bIsDowned", false);
        r.SetBoolProperty(pawn, "bIsSelfReviving", false);
        r.SetBoolProperty(pawn, "bIsRolling", false);
    }
    return true;
}

bool GameplayModern::TickDBNO(const std::string& account, double dt) {
    if (dt <= 0.0) return false;
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    bool bled_out = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(owner);
        if (it == Players_.end() || !it->second.Dbno) return false;
        PlayerModernState& player = it->second;
        if (player.SelfReviving) {
            player.SelfReviveProgress += dt;
            if (player.SelfReviveProgress >= kSelfReviveSeconds) {
                // Completed revive handled outside the lock below.
            } else {
                return false;
            }
        } else {
            const double rate = player.DbnoSprinting ? 2.0 : 1.0;
            player.BleedOutRemaining -= dt * rate;
            if (player.BleedOutRemaining <= 0.0) {
                player.BleedOutRemaining = 0.0;
                player.Dbno = false;
                player.Downed = false;
                player.DbnoSprinting = false;
                player.SelfReviving = false;
                bled_out = true;
            } else {
                return false;
            }
        }
    }
    if (bled_out) return true;
    RevivePlayer(owner);
    return false;
}

bool GameplayModern::SpawnRebootVan(const FVector& location) {
    RebootVanState van;
    van.Location = location;
    van.Drivable = true;
    van.Health = 800.0;
    van.Seats = 4;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        van.Actor = SpawnFollowerActor("BuildingGameplayActorSpawnMachine", location);
        if (!van.Actor) van.Actor = SpawnFollowerActor("FortAthenaVehicle", location);
        if (!van.Actor) van.Actor = SpawnFollowerActor("RebootVan", location);
        if (van.Actor) {
            r.SetBoolProperty(van.Actor, "bDrivable", true);
            r.SetBoolProperty(van.Actor, "bRebootVan", true);
            r.SetBoolProperty(van.Actor, "bInteractionEnabled", true);
            r.SetBoolProperty(van.Actor, "bEnabled", true);
            r.CallFunction(van.Actor, "SetRebootVanEnabled", {ProjectR::UE::FunctionArg::Bool("bEnabled", true)});
            r.CallFunction(van.Actor, "EnableRebootVan");
            r.CallFunction(van.Actor, "SetCanBeDriven", {ProjectR::UE::FunctionArg::Bool("bCanBeDriven", true)});
        }
    }
    std::lock_guard<std::mutex> lock(Mutex_);
    RebootVans_.push_back(van);
    return true;
}

size_t GameplayModern::RegisterVehicleActor(const FVector& location, ProjectR::UE::UObject* actor, bool reboot_van) {
    RebootVanState van;
    van.Location = location;
    van.Actor = actor;
    van.Drivable = true;
    van.Health = reboot_van ? 800.0 : 1500.0;
    van.Seats = 4;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (actor && r.IsInitialized()) {
        r.SetBoolProperty(actor, "bDrivable", true);
        r.SetBoolProperty(actor, "bCanBeDriven", true);
        r.SetBoolProperty(actor, "bInteractionEnabled", true);
        r.SetBoolProperty(actor, "bRebootVan", reboot_van);
        if (reboot_van) {
            r.CallFunction(actor, "SetRebootVanEnabled", {ProjectR::UE::FunctionArg::Bool("bEnabled", true)});
            r.CallFunction(actor, "EnableRebootVan");
        }
        r.CallFunction(actor, "SetCanBeDriven", {ProjectR::UE::FunctionArg::Bool("bCanBeDriven", true)});
    }
    std::lock_guard<std::mutex> lock(Mutex_);
    RebootVans_.push_back(van);
    return RebootVans_.size() - 1;
}

bool GameplayModern::BoardRebootVan(const std::string& account, size_t van_index) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (van_index >= RebootVans_.size()) return false;
    RebootVanState& van = RebootVans_[van_index];
    if (!van.Drivable || van.Health <= 0.0) return false;
    if (!van.DriverAccount.empty() && van.DriverAccount != owner) return false;
    if (DrivingVan_.count(owner) && DrivingVan_[owner] != van_index) {
        RebootVans_[DrivingVan_[owner]].DriverAccount.clear();
    }
    van.DriverAccount = owner;
    DrivingVan_[owner] = van_index;
    return true;
}

void GameplayModern::ExitRebootVan(const std::string& account) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = DrivingVan_.find(owner);
    if (it == DrivingVan_.end()) return;
    if (it->second < RebootVans_.size()) RebootVans_[it->second].DriverAccount.clear();
    DrivingVan_.erase(it);
}

bool GameplayModern::DriveRebootVan(const std::string& account, double dt, double throttle, double steer) {
    if (dt <= 0.0) return false;
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    ProjectR::UE::UObject* actor = nullptr;
    FVector new_location{};
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = DrivingVan_.find(owner);
        if (it == DrivingVan_.end() || it->second >= RebootVans_.size()) return false;
        RebootVanState& van = RebootVans_[it->second];
        if (!van.Drivable || van.DriverAccount != owner) return false;
        const double clamped_throttle = std::clamp(throttle, -1.0, 1.0);
        const double clamped_steer = std::clamp(steer, -1.0, 1.0);
        const double speed = van.Velocity.Size();
        if (speed > 1.0) {
            // Steering rotates velocity (arcade drift).
            van.Velocity.X += clamped_steer * speed * 0.6 * dt;
            van.Velocity.Y += clamped_steer * speed * 0.35 * dt;
            van.Velocity = van.Velocity * std::max(0.0, 1.0 - 0.8 * dt);
        }
        van.Velocity.X += clamped_throttle * 1800.0 * dt;
        van.Velocity.Y += clamped_throttle * 900.0 * dt;
        const double max_speed = 2400.0;
        if (van.Velocity.Size() > max_speed) {
            van.Velocity = van.Velocity * (max_speed / van.Velocity.Size());
        }
        van.Location = van.Location + van.Velocity * dt;
        van.Activated = true;
        actor = van.Actor;
        new_location = van.Location;
    }
    if (actor) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("NewLocation", &new_location, sizeof(FVector)));
        args.push_back(ProjectR::UE::FunctionArg::Bool("bSweep", false));
        r.CallFunction(actor, "K2_SetActorLocation", args);
    }
    return true;
}

void GameplayModern::TickRebootVans(double dt) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& van : RebootVans_) {
        if (van.DriverAccount.empty()) {
            // Parking brake.
            van.Velocity = van.Velocity * std::max(0.0, 1.0 - 3.0 * dt);
        }
        if (van.Health <= 0.0) {
            van.Drivable = false;
            van.DriverAccount.clear();
        }
    }
}

std::vector<RebootVanState> GameplayModern::RebootVans() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return RebootVans_;
}

size_t GameplayModern::RebootVanCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return RebootVans_.size();
}

// ---------------------------------------------------------------------------
// Traversal & building
// ---------------------------------------------------------------------------

bool GameplayModern::ToggleSimpleBuilding(const std::string& account, bool enabled) {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it == Players_.end()) return false;
    if (enabled && !it->second.AllowBuilding) return false;
    it->second.SimpleBuilding = enabled;
    return true;
}

bool GameplayModern::ToggleTurboBuilding(const std::string& account, bool enabled) {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it == Players_.end()) return false;
    if (enabled && !it->second.AllowBuilding) return false;
    it->second.TurboBuilding = enabled;
    return true;
}

bool GameplayModern::ValidateBuildPlacement(const std::string& account, const std::string& piece_id,
                                            const FVector& location, double build_cost) {
    if (piece_id.empty()) return false;
    ProjectR::UE::UObject* pawn = nullptr;
    bool ok = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.AllowBuilding) return false;
        if (!player.SimpleBuilding && !player.TurboBuilding) return false;
        const int cost = std::max(0, static_cast<int>(build_cost));
        if (player.Materials < cost) return false;
        player.Materials -= cost;
        player.Stamina = std::min(100.0, player.Stamina + 1.0);
        pawn = player.Pawn;
        ok = true;
    }
    if (ok && pawn) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        if (r.IsInitialized()) {
            FVector loc = location;
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Raw("BuildLocation", &loc, sizeof(FVector)));
            args.push_back(ProjectR::UE::FunctionArg::Bool("bSimpleBuilding", true));
            r.CallFunction(pawn, "ServerTryBuilding", args);
        }
    }
    return ok;
}

bool GameplayModern::DeployWingsuit(const std::string& account, double altitude) {
    if (altitude < 300.0) return false;
    ProjectR::UE::UObject* pawn = nullptr;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.AllowWingsuit || player.WingsuitDeployed) return false;
        player.WingsuitDeployed = true;
        player.WingsuitAltitude = altitude;
        pawn = player.Pawn;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (pawn && r.IsInitialized()) {
        r.SetBoolProperty(pawn, "bIsWingsuiting", true);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Float("Altitude", altitude));
        r.CallFunction(pawn, "DeployWingsuit", args);
    }
    return true;
}

bool GameplayModern::EndWingsuit(const std::string& account) {
    ProjectR::UE::UObject* pawn = nullptr;
    bool was = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end() || !it->second.WingsuitDeployed) return false;
        it->second.WingsuitDeployed = false;
        it->second.WingsuitAltitude = 0.0;
        pawn = it->second.Pawn;
        was = true;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (was && pawn && r.IsInitialized()) r.SetBoolProperty(pawn, "bIsWingsuiting", false);
    return was;
}

bool GameplayModern::TryLedgeJump(const std::string& account, const FVector& from, const FVector& to,
                                  bool wall_kick, double* out_stamina) {
    const double horizontal = FVector(to.X - from.X, to.Y - from.Y, 0.0).Size();
    const double vertical = to.Z - from.Z;
    if (horizontal < 60.0 || horizontal > 900.0) return false;
    if (vertical > 450.0 || vertical < -1200.0) return false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
        if (it == Players_.end()) return false;
        PlayerModernState& player = it->second;
        if (!player.AllowLedgeJump) return false;
        const double cost = wall_kick ? 25.0 : 18.0;
        if (player.Stamina < cost) {
            if (out_stamina) *out_stamina = player.Stamina;
            return false;
        }
        player.Stamina -= cost;
        if (out_stamina) *out_stamina = player.Stamina;
    }
    return true;
}

// ---------------------------------------------------------------------------
// Complete locker
// ---------------------------------------------------------------------------

bool GameplayModern::UpdateLoadoutSlot(const std::string& account, const std::string& slot,
                                       const std::string& value) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    const std::string key = Lower(slot);
    bool sidekick_changed = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[owner];
        if (player.AccountId.empty()) player.AccountId = owner;
        LockerLoadout& l = player.Loadout;
        if (key == "character" || key == "skin") l.Character = value;
        else if (key == "backpack" || key == "backbling") l.Backpack = value;
        else if (key == "pickaxe" || key == "harvestingtool") l.Pickaxe = value;
        else if (key == "glider") l.Glider = value;
        else if (key == "skydivecontrail" || key == "contrail") l.SkyDiveContrail = value;
        else if (key == "kicks" || key == "shoes") l.Kicks = value;
        else if (key == "sidekick" || key == "companion") {
            l.Sidekick = value;
            player.Sidekick.SidekickId = value;
            sidekick_changed = true;
        } else if (key == "jamtrack" || key == "music") l.JamTrack = value;
        else if (key == "instrument" || key == "guitar") l.Instrument = value;
        else if (key == "vehicle" || key == "car" || key == "suv") l.Vehicle = value;
        else if (key == "legokit" || key == "lego") l.LegoKit = value;
        else return false;
    }
    if (sidekick_changed && !value.empty()) {
        SpawnSidekickActor(owner);
    }
    return true;
}

LockerLoadout GameplayModern::LoadoutOf(const std::string& account) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(account.empty() ? "ProjectR_OfflineUser" : account);
    if (it == Players_.end()) return LockerLoadout{};
    return it->second.Loadout;
}

std::string GameplayModern::LoadoutJson(const std::string& account) const {
    const LockerLoadout l = LoadoutOf(account);
    std::ostringstream os;
    os << "{\"Character\":\"" << JsonEscape(l.Character) << "\",\"Backpack\":\"" << JsonEscape(l.Backpack)
       << "\",\"Pickaxe\":\"" << JsonEscape(l.Pickaxe) << "\",\"Glider\":\"" << JsonEscape(l.Glider)
       << "\",\"SkyDiveContrail\":\"" << JsonEscape(l.SkyDiveContrail) << "\",\"Kicks\":\""
       << JsonEscape(l.Kicks) << "\",\"Sidekick\":\"" << JsonEscape(l.Sidekick) << "\",\"JamTrack\":\""
       << JsonEscape(l.JamTrack) << "\",\"Instrument\":\"" << JsonEscape(l.Instrument)
       << "\",\"Vehicle\":\"" << JsonEscape(l.Vehicle) << "\",\"LegoKit\":\"" << JsonEscape(l.LegoKit)
       << "\"}";
    return os.str();
}

// ---------------------------------------------------------------------------
// 4-pass progression (Battle, OG, Music, LEGO)
// ---------------------------------------------------------------------------

void GameplayModern::ApplyPassXpLocked(PlayerModernState& state, PassKind kind, int amount) {
    const int idx = static_cast<int>(kind);
    if (idx < 0 || idx >= static_cast<int>(PassKind::Count)) return;
    PassProgress& pass = state.Passes[static_cast<size_t>(idx)];
    if (pass.TiersPerLevel <= 0) pass.TiersPerLevel = kXpPerTier;
    if (pass.MaxTier <= 0) pass.MaxTier = kMaxTier;
    if (amount <= 0) return;
    const int max_xp = pass.MaxTier * pass.TiersPerLevel;
    pass.Xp = std::min(max_xp, pass.Xp + amount);
    pass.Tier = std::min(pass.MaxTier, pass.Xp / pass.TiersPerLevel);
    pass.XpIntoCurrentTier = pass.Xp % pass.TiersPerLevel;
}

void GameplayModern::AddPassXp(const std::string& account, const std::string& source_mode, int amount,
                               std::array<PassProgress, 4>* out_passes) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    const std::string source = Lower(source_mode);
    // Every played mode grants XP to all four passes. Festival and LEGO modes
    // add a lane bonus on top of the shared match XP.
    const int base_xp = std::max(0, amount);
    const int music_bonus = source.find("festival") != std::string::npos ? base_xp / 2 : 0;
    const int lego_bonus = source.find("lego") != std::string::npos || source.find("juno") != std::string::npos
                               ? base_xp / 2
                               : 0;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto& player = Players_[owner];
    if (player.AccountId.empty()) player.AccountId = owner;
    for (int i = 0; i < static_cast<int>(PassKind::Count); ++i) {
        if (player.Passes[static_cast<size_t>(i)].TiersPerLevel == 0) {
            player.Passes[static_cast<size_t>(i)].TiersPerLevel = kXpPerTier;
            player.Passes[static_cast<size_t>(i)].MaxTier = kMaxTier;
        }
    }
    ApplyPassXpLocked(player, PassKind::Battle, base_xp);
    ApplyPassXpLocked(player, PassKind::OG, base_xp);
    ApplyPassXpLocked(player, PassKind::Music, base_xp + music_bonus);
    ApplyPassXpLocked(player, PassKind::LEGO, base_xp + lego_bonus);
    if (out_passes) *out_passes = player.Passes;
}

bool GameplayModern::ClaimPassTier(const std::string& account, PassKind kind, int tier) {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    const int idx = static_cast<int>(kind);
    if (idx < 0 || idx >= static_cast<int>(PassKind::Count)) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto& player = Players_[owner];
    if (player.AccountId.empty()) player.AccountId = owner;
    PassProgress& pass = player.Passes[static_cast<size_t>(idx)];
    if (pass.TiersPerLevel <= 0) pass.TiersPerLevel = kXpPerTier;
    if (pass.MaxTier <= 0) pass.MaxTier = kMaxTier;
    if (tier <= 0 || tier > pass.MaxTier) return false;
    if (tier > pass.Tier || tier <= pass.ClaimedTier) return false;
    pass.ClaimedTier = tier;
    return true;
}

PassProgress GameplayModern::CurrentPass(const std::string& account, PassKind kind) const {
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    const int idx = static_cast<int>(kind);
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(owner);
    if (it == Players_.end() || idx < 0 || idx >= static_cast<int>(PassKind::Count)) {
        PassProgress fresh;
        fresh.TiersPerLevel = kXpPerTier;
        fresh.MaxTier = kMaxTier;
        return fresh;
    }
    return it->second.Passes[static_cast<size_t>(idx)];
}

bool GameplayModern::AddGoldBars(const std::string& account, int amount) {
    if (amount <= 0) return false;
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto& player = Players_[owner];
    if (player.AccountId.empty()) player.AccountId = owner;
    player.GoldBars += amount;
    return true;
}

bool GameplayModern::SpendGoldBars(const std::string& account, int amount) {
    if (amount < 0) return false;
    const std::string owner = account.empty() ? "ProjectR_OfflineUser" : account;
    std::lock_guard<std::mutex> lock(Mutex_);
    auto it = Players_.find(owner);
    if (it == Players_.end() || it->second.GoldBars < amount) return false;
    it->second.GoldBars -= amount;
    return true;
}

// ---------------------------------------------------------------------------
// Tick and engine hooks
// ---------------------------------------------------------------------------

void GameplayModern::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    // Storm / group reboots, overshield regeneration, DBNO timers, roll tumble recovery.
    struct Revive { std::string Account; };
    std::vector<std::string> to_revive;
    const double now = GameModeManager::Instance().Runtime().Elapsed;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& [account, player] : Players_) {
            if (player.OvershieldEnabled && !player.Dbno) {
                const double since_damage = now - player.LastDamageTime;
                if (since_damage >= player.OvershieldRegenDelay && player.Overshield < player.OvershieldMax) {
                    player.Overshield = std::min(player.OvershieldMax,
                                                 player.Overshield + 12.0 * delta_seconds);
                }
            }
            if (player.Stamina < 100.0) {
                player.Stamina = std::min(100.0, player.Stamina + 14.0 * delta_seconds);
            }
            if (player.RollTumbling) {
                player.RollTumbleTime -= delta_seconds;
                if (player.RollTumbleTime <= 0.0) player.RollTumbling = false;
            }
            if (player.Dbno) {
                if (player.SelfReviving) {
                    player.SelfReviveProgress += delta_seconds;
                    if (player.SelfReviveProgress >= kSelfReviveSeconds) to_revive.push_back(account);
                } else {
                    const double rate = player.DbnoSprinting ? 2.0 : 1.0;
                    player.BleedOutRemaining -= delta_seconds * rate;
                    if (player.BleedOutRemaining <= 0.0) {
                        player.BleedOutRemaining = 0.0;
                        player.Dbno = false;
                        player.Downed = false;
                        player.DbnoSprinting = false;
                    }
                }
            }
            if (player.Pawn) {
                FVector loc{};
                if (ProjectR::UE::ReadActorLocation(player.Pawn, loc)) player.LastLocation = loc;
            }
        }
    }
    for (const std::string& account : to_revive) RevivePlayer(account);
    TickSidekicks(delta_seconds);
    TickRebootVans(delta_seconds);
}

void GameplayModern::HookOnPlayerSpawned(ProjectR::UE::UObject* controller) {
    if (!controller) return;
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(controller);
    FVector loc{};
    if (pawn) ProjectR::UE::ReadActorLocation(pawn, loc);
    std::string sidekick_id;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        auto& player = Players_[account];
        if (player.AccountId.empty()) player.AccountId = account;
        for (int i = 0; i < static_cast<int>(PassKind::Count); ++i) {
            if (player.Passes[static_cast<size_t>(i)].TiersPerLevel == 0) {
                player.Passes[static_cast<size_t>(i)].TiersPerLevel = kXpPerTier;
                player.Passes[static_cast<size_t>(i)].MaxTier = kMaxTier;
            }
        }
        player.Controller = controller;
        player.Pawn = pawn;
        player.LastLocation = loc;
        player.Sidekick.OwnerAccount = account;
        sidekick_id = player.Loadout.Sidekick;
        // Capture the already-hydrated PlayerState name (set in the login hook).
        std::string name;
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        ProjectR::UE::UObject* player_state = nullptr;
        if (!r.GetObjectProperty(controller, "PlayerState", player_state) || !player_state) {
            r.GetObjectProperty(controller, "MyPlayerState", player_state);
        }
        for (ProjectR::UE::UObject* target : {player_state, controller}) {
            if (!target) continue;
            for (const char* prop : {"PlayerNamePrivate", "PlayerName"}) {
                if (r.GetStringProperty(target, prop, name) && !name.empty()) break;
            }
            if (!name.empty()) break;
        }
        if (!name.empty()) player.DisplayName = name;
    }
    {
        std::string display_name;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = Players_.find(account);
            if (it != Players_.end()) display_name = it->second.DisplayName;
        }
        if (!display_name.empty()) ProjectR::UE::HydratePlayerDisplayName(controller, display_name);
    }
    if (!sidekick_id.empty()) SpawnSidekickActor(account);

    // Apply the active playlist's feature flags to this player.
    const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
    SetPlaylistRulesForPlayer(account, rules.AllowBuilding, rules.SimpleBuilding, rules.OvershieldMax,
                              rules.OvershieldRegenDelay, rules.SelfRevive, rules.DbnoSprint, rules.RollTumble,
                              rules.Wingsuit, rules.LedgeJump, rules.Sidekicks, rules.DownedBleedOut);
}

void GameplayModern::HookOnPlayerEliminated(ProjectR::UE::UObject* controller, const std::string& mode) {
    const std::string account = controller ? ProjectR::UE::ControllerAccountId(controller)
                                           : "ProjectR_OfflineUser";
    OnElimination(account, mode == "victory");
    AddPassXp(account, mode.empty() ? GameModeManager::Instance().CurrentPlaylist() : mode,
              mode == "victory" ? 2000 : 150);
}

} // namespace ProjectR::Server
