#include "stw.h"

#include "bots.h"
#include "gamemodes.h"
#include "playlist_registry.h"
#include "rewards.h"
#include "ue_helpers.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <sstream>

namespace ProjectR::Server {

namespace {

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

const char* MissionTypeName(StwMissionType type) {
    switch (type) {
        case StwMissionType::Atlas: return "atlas";
        case StwMissionType::RideTheLightning: return "ride_the_lightning";
        case StwMissionType::RetrieveTheData: return "retrieve_the_data";
        case StwMissionType::Encampments: return "encampments";
        case StwMissionType::Survivors: return "survivors";
        case StwMissionType::StormShieldDefense: return "storm_shield_defense";
        case StwMissionType::StormKing: return "storm_king";
        case StwMissionType::Dungeons: return "dungeons";
        case StwMissionType::Frostnite: return "frostnite";
        case StwMissionType::SurviveTheHorde: return "survive_the_horde";
        case StwMissionType::HitTheRoad: return "hit_the_road";
        case StwMissionType::Ventures: return "ventures";
    }
    return "atlas";
}

const char* ZoneName(StwZone zone) {
    switch (zone) {
        case StwZone::Stonewood: return "Stonewood";
        case StwZone::Plankerton: return "Plankerton";
        case StwZone::CannyValley: return "CannyValley";
        case StwZone::TwinePeaks: return "TwinePeaks";
    }
    return "Stonewood";
}

const char* StormKingDrops[] = {
    "Schematic_Mythic_Scourge",
    "Schematic_Mythic_Ravager",
    "Schematic_Mythic_Onslaught",
    "Schematic_Mythic_Fury",
    "WID_Mythic_StormKing_Horn",
};

std::mutex g_crystal_mutex;
std::vector<double> g_crystal_hp;

} // namespace

StwManager& StwManager::Instance() {
    static StwManager inst;
    return inst;
}

void StwManager::Initialize() {
    std::vector<std::string> themes;
    for (const std::string& name : PlaylistRegistry::Instance().AssetsByKind("FortZoneTheme")) {
        if (std::find(themes.begin(), themes.end(), name) == themes.end()) themes.push_back(name);
    }
    std::lock_guard<std::mutex> lock(Mutex_);
    DiscoveredZoneThemes_ = std::move(themes);
    AbilityCooldowns_.clear();
    Initialized_ = true;
}

std::vector<StwHeroAbilityDef> StwManager::HeroAbilities() {
    return {
        {"Teddy", "Outlander", "Deploys a bear that fires at husks for 15 seconds.", 60.0, 50.0, 40.0, 400.0, 15.0},
        {"Shockwave", "Soldier", "Stuns and knocks back enemies in a ring.", 12.0, 30.0, 120.0, 600.0, 0.0},
        {"Dragon Slash", "Ninja", "Dashes forward with a fiery slash.", 10.0, 25.0, 180.0, 0.0, 0.0},
        {"Going Commando", "Soldier", "Fires a minigun barrage for 10 seconds.", 45.0, 50.0, 60.0, 0.0, 10.0},
        {"BASE", "Constructor", "Repairs and boosts nearby structures for 12 seconds.", 30.0, 40.0, 0.0, 800.0, 12.0},
        {"Bull Rush", "Constructor", "Charges forward, knocking husks aside.", 14.0, 25.0, 90.0, 0.0, 0.0},
        {"Crescent Kick", "Ninja", "Launches enemies into the air with a spinning kick.", 8.0, 20.0, 70.0, 0.0, 0.0},
        {"Shock Tower", "Constructor", "Places a tower that stuns nearby husks.", 40.0, 35.0, 25.0, 500.0, 8.0},
    };
}

const StwHeroAbilityDef* StwManager::FindAbility(const std::string& name) {
    static const std::vector<StwHeroAbilityDef> abilities = HeroAbilities();
    const std::string lower = Lower(name);
    for (const auto& ability : abilities) {
        if (Lower(ability.Name) == lower) return &ability;
    }
    return nullptr;
}

bool StwManager::StartMission(const std::string& playlist_id, const std::string& mission_id, int power_level) {
    const std::string lower = Lower(playlist_id);
    if (lower.find("stormking") != std::string::npos) return StartStormKing();
    if (lower.find("dungeon") != std::string::npos) return StartDungeon(0);
    if (lower.find("frostnite") != std::string::npos) return StartFrostnite(2400.0, std::max(1, power_level));
    if (lower.find("venture") != std::string::npos) return StartVenture(1, std::max(1, power_level));

    StwZone zone = StwZone::Stonewood;
    int base_power = 1;
    if (lower.find("plankerton") != std::string::npos) {
        zone = StwZone::Plankerton;
        base_power = 20;
    } else if (lower.find("canny") != std::string::npos) {
        zone = StwZone::CannyValley;
        base_power = 50;
    } else if (lower.find("twine") != std::string::npos) {
        zone = StwZone::TwinePeaks;
        base_power = 80;
    }

    // Pick the mission objective from the mission id hash so every classic
    // mission type is reachable (ATLAS, Ride the Lightning, Retrieve the Data,
    // Encampments, Survivors, Storm Shield Defense 1-10).
    const size_t hash = std::hash<std::string>{}(mission_id);
    const StwMissionType rotation[6] = {
        StwMissionType::Atlas, StwMissionType::RideTheLightning, StwMissionType::RetrieveTheData,
        StwMissionType::Encampments, StwMissionType::Survivors, StwMissionType::StormShieldDefense,
    };
    StwMissionType type = rotation[hash % 6];

    std::lock_guard<std::mutex> lock(Mutex_);
    State_ = StwMissionState{};
    State_.Active = true;
    State_.Type = type;
    State_.Zone = zone;
    State_.MissionId = mission_id.empty() ? ("mission_" + std::to_string(hash % 100000)) : mission_id;
    State_.PowerLevel = std::clamp(power_level > 0 ? power_level : base_power, 1, 200);
    State_.WaveCount = type == StwMissionType::StormShieldDefense ? 10 : 3;
    State_.TimeLimit = 1800.0;
    State_.TimeRemaining = State_.TimeLimit;
    switch (type) {
        case StwMissionType::Atlas: State_.ObjectiveTarget = 3.0; break;
        case StwMissionType::RideTheLightning: State_.ObjectiveTarget = 2.0; break;
        case StwMissionType::RetrieveTheData: State_.ObjectiveTarget = 1.0; break;
        case StwMissionType::Encampments: State_.ObjectiveTarget = 5.0; break;
        case StwMissionType::Survivors: State_.ObjectiveTarget = 6.0; break;
        case StwMissionType::StormShieldDefense: State_.ObjectiveTarget = 10.0; break;
        default: State_.ObjectiveTarget = 1.0; break;
    }
    return true;
}

bool StwManager::StartStormKing() {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_ = StwMissionState{};
        State_.Active = true;
        State_.Type = StwMissionType::StormKing;
        State_.Zone = StwZone::TwinePeaks;
        State_.MissionId = "MythicStormKing";
        State_.PowerLevel = 140;
        State_.CrystalCount = 6;
        State_.CrystalsDestroyed = 0;
        State_.StormKingPhase = 0;
        State_.StormKingMaxHealth = 100000.0;
        State_.StormKingHealth = 100000.0;
        State_.HornHealth = 40000.0;
        State_.StormKingDefeated = false;
        State_.WaveCount = 0;
        State_.TimeLimit = 1800.0;
        State_.TimeRemaining = State_.TimeLimit;
    }
    {
        std::lock_guard<std::mutex> lock(g_crystal_mutex);
        g_crystal_hp.assign(6, 3000.0);
    }
    BotManager::Instance().SpawnBoss("Boss_StormKing", FVector(0.0, 0.0, 300.0), 100);
    BotManager::Instance().SpawnHuskWave(8, 140, "Husk_Default");
    return true;
}

void StwManager::InitDungeonState(int dungeon_index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    State_ = StwMissionState{};
    State_.Active = true;
    State_.Type = StwMissionType::Dungeons;
    State_.Zone = StwZone::CannyValley;
    State_.MissionId = "Dungeon_" + std::to_string(dungeon_index);
    State_.PowerLevel = 70 + dungeon_index * 10;
    State_.DungeonIndex = dungeon_index;
    State_.DungeonKeys.assign(4, false);
    State_.DungeonUrns.assign(6, false);
    State_.DungeonMonolithActive = false;
    State_.DungeonMiniBossDefeated = false;
    State_.ObjectiveTarget = 1.0;
    State_.TimeLimit = 1800.0;
    State_.TimeRemaining = State_.TimeLimit;
}

bool StwManager::StartDungeon(int dungeon_index) {
    InitDungeonState(std::clamp(dungeon_index, 0, 3));
    BotManager::Instance().SpawnHuskWave(8, 70 + dungeon_index * 10, "Husk_Default");
    return true;
}

bool StwManager::StartFrostnite(double duration_seconds, int level) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_ = StwMissionState{};
        State_.Active = true;
        State_.Type = StwMissionType::Frostnite;
        State_.Zone = StwZone::CannyValley;
        State_.MissionId = "Frostnite";
        State_.PowerLevel = std::clamp(level > 0 ? level : 10, 1, 200);
        State_.TimeLimit = duration_seconds > 0.0 ? duration_seconds : 2400.0;
        State_.TimeRemaining = State_.TimeLimit;
        State_.WaveCount = 20;
        State_.Wave = 0;
        State_.FrostniteLevel = level;
        State_.FrostniteBurnSeconds = 0.0;
        State_.FrostniteRewards = {"Schematic_Frostnite_Blizzard", "WID_Athena_GoldBars", "Voucher_Frostnite"};
        State_.ObjectiveTarget = 20.0;
    }
    BotManager::Instance().SpawnHuskWave(10, level, "Husk_Default");
    return true;
}

bool StwManager::StartVenture(int season, int level) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_ = StwMissionState{};
        State_.Active = true;
        State_.Type = StwMissionType::Ventures;
        State_.Zone = StwZone::Stonewood;
        State_.MissionId = "Ventures_S" + std::to_string(season);
        State_.PowerLevel = std::clamp(level > 0 ? level : 1, 1, 200);
        State_.VentureSeason = season;
        State_.VentureLevel = level;
        State_.SuperchargerAwarded = false;
        State_.ObjectiveTarget = 5.0;
        State_.WaveCount = 3;
        State_.TimeLimit = 1800.0;
        State_.TimeRemaining = State_.TimeLimit;
    }
    BotManager::Instance().SpawnHuskWave(6, level, "Husk_Default");
    return true;
}

bool StwManager::StartSurviveTheHorde() {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_ = StwMissionState{};
        State_.Active = true;
        State_.Type = StwMissionType::SurviveTheHorde;
        State_.Zone = StwZone::TwinePeaks;
        State_.MissionId = "SurviveTheHorde";
        State_.PowerLevel = 100;
        State_.WaveCount = 10;
        State_.ObjectiveTarget = 10.0;
        State_.TimeLimit = 2400.0;
        State_.TimeRemaining = State_.TimeLimit;
    }
    BotManager::Instance().SpawnHuskWave(10, 100, "Husk_Default");
    return true;
}

bool StwManager::StartHitTheRoad() {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_ = StwMissionState{};
        State_.Active = true;
        State_.Type = StwMissionType::HitTheRoad;
        State_.Zone = StwZone::CannyValley;
        State_.MissionId = "HitTheRoad";
        State_.PowerLevel = 90;
        State_.WaveCount = 4;
        State_.ObjectiveTarget = 4.0;
        State_.TimeLimit = 1800.0;
        State_.TimeRemaining = State_.TimeLimit;
    }
    BotManager::Instance().SpawnHuskWave(8, 90, "Husk_Default");
    return true;
}

void StwManager::EndMission() {
    std::lock_guard<std::mutex> lock(Mutex_);
    State_.Active = false;
}

double StwManager::AbilityCooldownRemaining(const std::string& ability_name) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& [name, cooldown] : AbilityCooldowns_) {
        if (Lower(name) == Lower(ability_name)) return std::max(0.0, cooldown);
    }
    return 0.0;
}

bool StwManager::GrantHeroAbility(ProjectR::UE::UObject* controller, const std::string& ability_name) {
    const StwHeroAbilityDef* ability = FindAbility(ability_name);
    if (!ability) return false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& [name, cooldown] : AbilityCooldowns_) {
            if (Lower(name) == Lower(ability->Name) && cooldown > 0.0) return false;
        }
        bool updated = false;
        for (auto& [name, cooldown] : AbilityCooldowns_) {
            if (Lower(name) == Lower(ability->Name)) {
                cooldown = ability->Cooldown;
                updated = true;
                break;
            }
        }
        if (!updated) AbilityCooldowns_.push_back({ability->Name, ability->Cooldown});
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized() && controller) {
        ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(controller);
        const std::wstring wide = ProjectR::UE::WidenAscii(ability->Name);
        ProjectR::UE::FString name = ProjectR::UE::TempFString(wide);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("AbilityName", &name, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("Controller", controller));
        args.push_back(ProjectR::UE::FunctionArg::Float("EnergyCost", ability->EnergyCost));
        r.CallFunction(controller, "ServerUseAbility", args);
        r.CallFunction(controller, "ActivateAbility", args);
        r.CallFunction(controller, "GrantAbility", args);
        if (pawn) {
            r.CallFunction(pawn, "ServerActivateAbility", args);
            if (Lower(ability->Name) == "teddy") r.CallFunction(pawn, "ServerDeployTeddy", args);
            else if (Lower(ability->Name) == "shockwave") r.CallFunction(pawn, "ServerShockwave", args);
            else if (Lower(ability->Name) == "dragon slash") r.CallFunction(pawn, "ServerDragonSlash", args);
            else if (Lower(ability->Name) == "going commando") r.CallFunction(pawn, "ServerGoingCommando", args);
            else if (Lower(ability->Name) == "base") r.CallFunction(pawn, "ServerDeployBASE", args);
        }
    }
    return true;
}

bool StwManager::CraftSchematic(ProjectR::UE::UObject* controller, const std::string& schematic_id, int level) {
    if (schematic_id.empty()) return false;
    const int clamped = std::clamp(level <= 0 ? 1 : level, 1, 50);
    CraftedItem item;
    item.SchematicId = schematic_id;
    item.ItemName = schematic_id;
    const size_t underscore = item.ItemName.rfind("Schematic_");
    if (underscore == 0) item.ItemName.erase(0, 10);
    item.Level = clamped;
    item.PowerLevel = clamped * 5 + 1;
    item.Durability = 100.0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_.Crafted.push_back(item);
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized() && controller) {
        const std::wstring wide = ProjectR::UE::WidenAscii(schematic_id);
        ProjectR::UE::FString id = ProjectR::UE::TempFString(wide);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("SchematicId", &id, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Raw("Schematic", &id, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Int("Level", clamped));
        args.push_back(ProjectR::UE::FunctionArg::Int("CraftLevel", clamped));
        r.CallFunction(controller, "ServerCraftSchematic", args);
        r.CallFunction(controller, "CraftSchematic", args);
    }
    return true;
}

ProjectR::UE::UObject* StwManager::SpawnStwActor(const std::string& class_name, const FVector& location,
                                                 const FRotator& rotation) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = r.GetWorld();
    if (!world) return nullptr;
    ProjectR::UE::UObject* cls = r.FindClass(class_name);
    if (!cls) return nullptr;
    return ProjectR::UE::SpawnActorThroughWorld(world, cls, location, rotation);
}

ProjectR::UE::UObject* StwManager::PlaceTrap(const std::string& trap_id, const std::string& schematic_id,
                                             const FVector& location, const FRotator& rotation, int level) {
    if (trap_id.empty()) return nullptr;
    PlacedTrap trap;
    trap.TrapId = trap_id;
    trap.SchematicId = schematic_id;
    trap.Location = location;
    trap.Rotation = rotation;
    trap.Level = std::clamp(level <= 0 ? 1 : level, 1, 50);
    trap.Health = 300.0 + trap.Level * 40.0;
    trap.Armed = true;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_.Traps.push_back(trap);
    }
    return SpawnStwActor("BuildingTrap", location, rotation);
}

void StwManager::TickTraps(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& trap : State_.Traps) {
        if (!trap.Armed) continue;
        trap.Cooldown -= delta_seconds;
        if (trap.Cooldown <= 0.0) {
            // Trap fires at nearby husks; the fire interval scales with level.
            trap.Cooldown = std::max(0.25, 1.5 - trap.Level * 0.02);
        }
    }
}

size_t StwManager::TrapCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return State_.Traps.size();
}

bool StwManager::SpawnDefenderPost(const FVector& location, const std::string& defender_id, int level) {
    if (defender_id.empty()) return false;
    DefenderPost post;
    post.DefenderId = defender_id;
    post.Location = location;
    post.Level = std::clamp(level <= 0 ? 1 : level, 1, 50);
    post.Occupied = true;
    post.LastAttackTime = 0.0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_.DefenderPosts.push_back(post);
    }
    SpawnStwActor("FortAIDefender", location, FRotator{});
    return true;
}

void StwManager::TickDefenderPosts(double delta_seconds) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& post : State_.DefenderPosts) {
        if (!post.Occupied) continue;
        post.LastAttackTime = std::max(0.0, post.LastAttackTime - delta_seconds);
    }
}

int StwManager::CollectBluGlo(int amount) {
    if (amount <= 0) return 0;
    std::lock_guard<std::mutex> lock(Mutex_);
    State_.BluGloCollected += amount;
    return State_.BluGloCollected;
}

bool StwManager::AdvanceObjective(const std::string& objective_id, double amount) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || amount <= 0.0) return false;
    State_.ObjectiveProgress += amount;
    if (State_.ObjectiveTarget <= 0.0) State_.ObjectiveTarget = 1.0;
    if (State_.ObjectiveProgress >= State_.ObjectiveTarget) {
        State_.ObjectiveProgress = State_.ObjectiveTarget;
        if (!State_.ObjectiveComplete) {
            State_.ObjectiveComplete = true;
            if (!objective_id.empty()) State_.ObjectivesCompleted.push_back(objective_id);
        }
        // Objective-driven missions complete when their target is reached.
        switch (State_.Type) {
            case StwMissionType::Atlas:
            case StwMissionType::RideTheLightning:
            case StwMissionType::RetrieveTheData:
            case StwMissionType::Encampments:
            case StwMissionType::Survivors:
            case StwMissionType::Ventures:
                State_.MissionComplete = true;
                break;
            default:
                break;
        }
    }
    return true;
}

void StwManager::SpawnHusksAroundObjective(int count, int power_level, const std::string& type_name) {
    BotManager::Instance().SpawnHuskWave(count, power_level, type_name.empty() ? "Husk_Default" : type_name);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_.EnemiesRemaining += count;
    }
}

int StwManager::SpawnHuskWave(int count, int power_level, const std::string& type_name) {
    const int n = std::clamp(count, 1, 60);
    SpawnHusksAroundObjective(n, power_level, type_name);
    return n;
}

bool StwManager::DamageStormKingCrystal(int crystal_index, double damage) {
    if (damage <= 0.0) return false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!State_.Active || State_.Type != StwMissionType::StormKing) return false;
        if (State_.StormKingPhase != 0) return false;
        if (crystal_index < 0 || crystal_index >= State_.CrystalCount) return false;
    }
    bool destroyed = false;
    {
        std::lock_guard<std::mutex> lock(g_crystal_mutex);
        if (crystal_index >= static_cast<int>(g_crystal_hp.size())) return false;
        if (g_crystal_hp[crystal_index] <= 0.0) return false;
        g_crystal_hp[crystal_index] -= damage;
        if (g_crystal_hp[crystal_index] <= 0.0) {
            g_crystal_hp[crystal_index] = 0.0;
            destroyed = true;
        }
    }
    if (destroyed) {
        std::lock_guard<std::mutex> lock(Mutex_);
        State_.CrystalsDestroyed++;
        State_.StormKingHealth = std::max(0.0, State_.StormKingHealth - State_.StormKingMaxHealth / State_.CrystalCount);
        if (State_.CrystalsDestroyed >= State_.CrystalCount) {
            // All crystals broken: the horn phase starts.
            State_.StormKingPhase = 1;
        }
    }
    return true;
}

bool StwManager::StrikeStormKingCrystal(int crystal_index) {
    return DamageStormKingCrystal(crystal_index, 1'000'000.0);
}

bool StwManager::DamageStormKingHorn(double damage) {
    if (damage <= 0.0) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || State_.Type != StwMissionType::StormKing) return false;
    if (State_.StormKingPhase != 1) return false;
    State_.HornHealth = std::max(0.0, State_.HornHealth - damage);
    if (State_.HornHealth <= 0.0) {
        State_.StormKingPhase = 2;
        State_.StormKingDefeated = true;
        State_.StormKingHealth = 0.0;
        State_.MissionComplete = true;
        State_.ObjectiveComplete = true;
        State_.StormKingDrops.clear();
        for (const char* drop : StormKingDrops) State_.StormKingDrops.emplace_back(drop);
    }
    return true;
}

std::vector<std::string> StwManager::CompleteStormKing() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.StormKingDefeated) {
        if (State_.StormKingPhase == 1) {
            State_.HornHealth = 0.0;
            State_.StormKingPhase = 2;
            State_.StormKingDefeated = true;
            State_.StormKingHealth = 0.0;
            State_.MissionComplete = true;
        } else {
            return {};
        }
    }
    if (State_.StormKingDrops.empty()) {
        for (const char* drop : StormKingDrops) State_.StormKingDrops.emplace_back(drop);
    }
    return State_.StormKingDrops;
}

bool StwManager::CollectDungeonKey(int index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || State_.Type != StwMissionType::Dungeons) return false;
    if (index < 0 || index >= static_cast<int>(State_.DungeonKeys.size())) return false;
    if (State_.DungeonKeys[index]) return false;
    State_.DungeonKeys[index] = true;
    State_.BluGloCollected += 5;
    return true;
}

bool StwManager::SmashDungeonUrn(int index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || State_.Type != StwMissionType::Dungeons) return false;
    if (index < 0 || index >= static_cast<int>(State_.DungeonUrns.size())) return false;
    if (State_.DungeonUrns[index]) return false;
    State_.DungeonUrns[index] = true;
    State_.BluGloCollected += 2;
    return true;
}

bool StwManager::ActivateDungeonMonolith() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || State_.Type != StwMissionType::Dungeons) return false;
    for (bool key : State_.DungeonKeys) {
        if (!key) return false;
    }
    int urns = 0;
    for (bool urn : State_.DungeonUrns) {
        if (urn) ++urns;
    }
    if (urns < 3) return false;
    State_.DungeonMonolithActive = true;
    return true;
}

bool StwManager::DefeatDungeonMiniBoss() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!State_.Active || State_.Type != StwMissionType::Dungeons) return false;
    if (!State_.DungeonMonolithActive) return false;
    State_.DungeonMiniBossDefeated = true;
    State_.ObjectiveComplete = true;
    State_.MissionComplete = true;
    State_.ObjectiveProgress = State_.ObjectiveTarget;
    return true;
}

bool StwManager::AdvanceFrostniteWave() {
    int husks = 0;
    int level = 1;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!State_.Active || (State_.Type != StwMissionType::Frostnite &&
                               State_.Type != StwMissionType::SurviveTheHorde &&
                               State_.Type != StwMissionType::HitTheRoad)) {
            return false;
        }
        if (State_.Wave >= State_.WaveCount) {
            State_.MissionComplete = true;
            return false;
        }
        State_.Wave++;
        State_.ObjectiveProgress = State_.Wave;
        State_.ObjectiveComplete = State_.ObjectiveProgress >= State_.ObjectiveTarget;
        if (State_.Wave >= State_.WaveCount) State_.MissionComplete = true;
        husks = 6 + State_.Wave;
        level = State_.PowerLevel;
    }
    SpawnHusksAroundObjective(husks, level, State_.Wave > 10 ? "Husk_Smasher" : "Husk_Default");
    return true;
}

void StwManager::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    std::vector<std::string> messages;
    int husks_to_spawn = 0;
    int husk_level = 1;
    bool frostnite_wave = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& [name, cooldown] : AbilityCooldowns_) {
            if (cooldown > 0.0) cooldown = std::max(0.0, cooldown - delta_seconds);
        }
        if (!State_.Active) return;
        State_.Elapsed += delta_seconds;
        if (State_.TimeLimit > 0.0) {
            State_.TimeRemaining = std::max(0.0, State_.TimeLimit - State_.Elapsed);
        }
        // Traps.
        for (auto& trap : State_.Traps) {
            if (!trap.Armed) continue;
            trap.Cooldown -= delta_seconds;
            if (trap.Cooldown <= 0.0) {
                trap.Cooldown = std::max(0.25, 1.5 - trap.Level * 0.02);
            }
        }
        // Defenders.
        for (auto& post : State_.DefenderPosts) {
            if (!post.Occupied) continue;
            post.LastAttackTime = std::max(0.0, post.LastAttackTime - delta_seconds);
        }

        switch (State_.Type) {
            case StwMissionType::Frostnite:
            case StwMissionType::SurviveTheHorde:
            case StwMissionType::HitTheRoad: {
                State_.FrostniteBurnSeconds += delta_seconds;
                if (State_.Type == StwMissionType::Frostnite) {
                    // One wave every 45 seconds; reward tier escalates with survival time.
                    const int expected_wave = static_cast<int>(State_.FrostniteBurnSeconds / 45.0);
                    if (expected_wave > State_.Wave && State_.Wave < State_.WaveCount) {
                        frostnite_wave = true;
                    }
                    State_.FrostniteLevel = std::max(State_.FrostniteLevel, 1 + State_.Wave / 3);
                }
                if (State_.TimeLimit > 0.0 && State_.TimeRemaining <= 0.0) {
                    State_.MissionComplete = true;
                    State_.ObjectiveComplete = true;
                }
                break;
            }
            case StwMissionType::StormKing: {
                // Escort husks during both phases; the horn phase adds a second wave.
                if (State_.StormKingPhase < 2) {
                    const int tick = static_cast<int>(State_.Elapsed / 30.0);
                    if (tick > State_.Wave) {
                        State_.Wave = tick;
                        husks_to_spawn = 4;
                        husk_level = 140;
                    }
                }
                if (State_.StormKingPhase == 0 && State_.CrystalsDestroyed >= State_.CrystalCount) {
                    State_.StormKingPhase = 1;
                }
                break;
            }
            case StwMissionType::Dungeons: {
                break;
            }
            default:
                break;
        }
    }
    if (frostnite_wave) AdvanceFrostniteWave();
    if (husks_to_spawn > 0) SpawnHusksAroundObjective(husks_to_spawn, husk_level, "Husk_Default");
    (void)messages;
}

std::string StwManager::BuildRewardJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream os;
    os << "{\"missionId\":\"" << JsonEscape(State_.MissionId) << "\",\"missionType\":\""
       << MissionTypeName(State_.Type) << "\",\"zone\":\"" << ZoneName(State_.Zone)
       << "\",\"powerLevel\":" << State_.PowerLevel << ",\"completed\":"
       << (State_.MissionComplete ? "true" : "false") << ",\"waves\":" << State_.Wave << "/"
       << State_.WaveCount << ",\"bluGlo\":" << State_.BluGloCollected << ",\"objectiveProgress\":"
       << State_.ObjectiveProgress << ",\"objectiveTarget\":" << State_.ObjectiveTarget
       << ",\"crystalsDestroyed\":" << State_.CrystalsDestroyed << ",\"stormKingPhase\":"
       << State_.StormKingPhase << ",\"stormKingDefeated\":" << (State_.StormKingDefeated ? "true" : "false")
       << ",\"ventureSeason\":" << State_.VentureSeason << ",\"ventureLevel\":" << State_.VentureLevel
       << ",\"superchargerAwarded\":" << (State_.SuperchargerAwarded ? "true" : "false") << ",\"rewards\":[";
    bool first = true;
    auto add_reward = [&](const std::string& value) {
        if (!first) os << ",";
        first = false;
        os << "\"" << JsonEscape(value) << "\"";
    };
    for (const auto& drop : State_.StormKingDrops) add_reward(drop);
    for (const auto& reward : State_.FrostniteRewards) {
        if (State_.MissionComplete) add_reward(reward);
    }
    if (State_.Type == StwMissionType::Dungeons && State_.MissionComplete) {
        add_reward("Schematic_Dungeon_Gold");
        add_reward("WID_Athena_GoldBars");
    }
    os << "]}";
    return os.str();
}

bool StwManager::GrantMissionRewards(ProjectR::UE::UObject* controller) {
    std::vector<std::string> rewards;
    std::string body;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!State_.MissionComplete) return false;
        for (const auto& drop : State_.StormKingDrops) rewards.push_back(drop);
        if (State_.Type == StwMissionType::Dungeons) {
            rewards.emplace_back("Schematic_Dungeon_Gold");
            rewards.emplace_back("WID_Athena_GoldBars");
        }
        if (State_.Type == StwMissionType::Frostnite || State_.Type == StwMissionType::SurviveTheHorde ||
            State_.Type == StwMissionType::HitTheRoad) {
            rewards.insert(rewards.end(), State_.FrostniteRewards.begin(), State_.FrostniteRewards.end());
        }
        if (State_.Type == StwMissionType::Ventures && !State_.SuperchargerAwarded) {
            State_.SuperchargerAwarded = true;
            rewards.emplace_back("Supercharger_Venture");
        }
        if (rewards.empty()) rewards.emplace_back("Schematic_ProjectR_Reward");
    }
    if (controller) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        for (const auto& reward : rewards) {
            ProjectR::UE::GiveItemToController(controller, reward, 1, 0);
        }
        if (r.IsInitialized()) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Int("Completed", 1));
            r.CallFunction(controller, "ServerGrantMissionRewards", args);
            r.CallFunction(controller, "GrantMissionRewards", args);
        }
    }
    body = BuildRewardJson();
    (void)body;
    const StwMissionState snapshot = Snapshot();
    MatchRewardPayload payload;
    payload.mode = "save_the_world";
    payload.is_bot = false;
    payload.playlist_id = "SaveTheWorld";
    payload.stw_mission_completed = true;
    payload.reward_source = "stw_mission_completion";
    payload.stw_mission_id = snapshot.MissionId;
    if (controller) {
        payload.account_id = ProjectR::UE::ControllerAccountId(controller);
    }
    if (payload.account_id.empty()) payload.account_id = "ProjectR_OfflineUser";
    payload.hero_xp = 500 + static_cast<uint64_t>(std::max(1, snapshot.PowerLevel)) * 5;
    if (snapshot.Type == StwMissionType::Ventures) payload.venture_xp = 1500;
    for (const auto& reward : rewards) {
        if (Lower(reward).find("schematic") != std::string::npos) {
            payload.schematics.push_back(reward);
        }
    }
    if (payload.schematics.empty()) payload.schematics.push_back("Schematic_ProjectR_Reward");
    RewardReporter::Instance().PostMatchReward(payload);
    return true;
}

StwMissionState StwManager::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return State_;
}

} // namespace ProjectR::Server
