#include "npcs.h"

#include "bots.h"
#include "gameplay_modern.h"
#include "playlist_registry.h"
#include "ue_helpers.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <unordered_map>

namespace ProjectR::Server {

namespace {

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::mutex g_gold_mutex;
std::unordered_map<std::string, int> g_gold_ledger;

struct CuratedNpc {
    const char* Name;
    const char* Poi;
    double X;
    double Y;
    double Z;
    NpcService Service;
    const char* HireAbility;
    const char* Era;
    int GoldPrice;
};

const CuratedNpc kCuratedNpcs[] = {
    {"Tilted Towers Vendor", "Tilted Towers", -900, 1400, 150, NpcService::Vendor, "", "Chapter 1 - Chapter 7", 75},
    {"Salty Springs Medic", "Salty Springs", 300, -600, 120, NpcService::Healing, "Medic", "Chapter 1 - Chapter 7", 60},
    {"Pleasant Park Hireling", "Pleasant Park", -1500, 400, 110, NpcService::Hire, "Combat", "Chapter 1 - Chapter 7", 200},
    {"Lazy Lake Rift Operator", "Lazy Lake", 1800, -2200, 130, NpcService::Rift, "Scout", "Chapter 1 - Chapter 7", 150},
    {"Sweaty Sands Scout", "Sweaty Sands", -2600, -1800, 90, NpcService::Hire, "Scout", "Chapter 2 - Chapter 3", 200},
    {"Retail Row Blacksmith", "Retail Row", 900, 2400, 140, NpcService::Upgrade, "", "Chapter 1 - Chapter 7", 120},
    {"Mega City Hireling", "Mega City", -3200, 900, 180, NpcService::Hire, "Combat", "Chapter 4", 250},
    {"Lavish Lair Bounty Board", "Lavish Lair", 3200, 1200, 200, NpcService::Bounty, "", "Chapter 4", 0},
    {"Creeky Compound Healer", "Creeky Compound", -1100, -3900, 140, NpcService::Healing, "Medic", "Chapter 4", 60},
    {"Rebel's Roost Scout", "Rebel's Roost", 2500, -800, 420, NpcService::Hire, "Scout", "Chapter 4", 200},
    {"Brawler's Battleground Vendor", "Brawler's Battleground", -2800, 2800, 160, NpcService::Vendor, "", "Chapter 4", 100},
    {"Classy Courts Vehicle Dealer", "Classy Courts", 1500, 3200, 130, NpcService::Vehicle, "", "Chapter 4", 300},
    {"Mount Olympus Upgrade Bench", "Mount Olympus", -600, 4500, 700, NpcService::Upgrade, "Combat", "Chapter 5", 150},
    {"Grim Gate Bounty Board", "Grim Gate", -4800, -1200, 220, NpcService::Bounty, "Combat", "Chapter 5", 0},
    {"Doomstadt Vendor", "Doomstadt", 4800, 3600, 240, NpcService::Vendor, "", "Chapter 5", 100},
    {"Nitrodrome Vehicle Dealer", "Nitrodrome", 900, -5200, 150, NpcService::Vehicle, "Combat", "Chapter 5", 300},
    {"Restored Reels Medic", "Restored Reels", 5300, 3900, 160, NpcService::Healing, "Medic", "Chapter 5", 60},
    {"Grand Glacier Hireling", "Grand Glacier", -4700, 4900, 380, NpcService::Hire, "Supply", "Chapter 5", 250},
    {"Whiffy Wharf Quest Giver", "Whiffy Wharf", 3300, -4000, 120, NpcService::Quest, "", "Chapter 6", 0},
    {"Hopeful Heights Vendor", "Hopeful Heights", -3900, -3200, 140, NpcService::Vendor, "", "Chapter 6", 90},
    {"Seaport City Vendor", "Seaport City", 4200, -800, 130, NpcService::Vendor, "", "Chapter 6", 95},
    {"Kappa Kappa Factory Vendor", "Kappa Kappa Factory", -2200, 5200, 210, NpcService::Vendor, "", "Chapter 6", 100},
    {"Lost Lake Hireling", "Lost Lake", 1900, 5200, 140, NpcService::Hire, "Supply", "Chapter 6", 220},
    {"Shining Span Upgrade Bench", "Shining Span", -5200, 1000, 190, NpcService::Upgrade, "", "Chapter 6", 120},
    {"Masked Meadows Medic", "Masked Meadows", 800, 5900, 170, NpcService::Healing, "Medic", "Chapter 6", 65},
    {"Brutal Boxcars Bounty Board", "Brutal Boxcars", -1800, -5300, 150, NpcService::Bounty, "", "Chapter 6", 0},
    {"Outlaw Oasis Vendor", "Outlaw Oasis", 5900, 2400, 140, NpcService::Vendor, "", "Chapter 6", 100},
    {"Canyon Crossing Scout", "Canyon Crossing", -5700, -3900, 230, NpcService::Hire, "Scout", "Chapter 6", 210},
    {"Puddle Palace Healer", "Puddle Palace", 2800, 600, 150, NpcService::Healing, "Medic", "Chapter 6", 65},
    {"Demon's Dojo Hireling", "Demon's Dojo", -3000, 1900, 260, NpcService::Hire, "Combat", "Chapter 7", 260},
};

const char* ServiceName(NpcService s) {
    switch (s) {
        case NpcService::Vendor: return "vendor";
        case NpcService::Hire: return "hire";
        case NpcService::Quest: return "quest";
        case NpcService::Healing: return "healing";
        case NpcService::Rift: return "rift";
        case NpcService::Upgrade: return "upgrade";
        case NpcService::Vehicle: return "vehicle";
        case NpcService::Bounty: return "bounty";
    }
    return "vendor";
}

void SetActorLocationReflected(ProjectR::UE::UObject* actor, const FVector& location) {
    if (!actor) return;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    FVector loc = location;
    std::vector<ProjectR::UE::FunctionArg> args;
    args.push_back(ProjectR::UE::FunctionArg::Raw("NewLocation", &loc, sizeof(FVector)));
    args.push_back(ProjectR::UE::FunctionArg::Raw("Location", &loc, sizeof(FVector)));
    args.push_back(ProjectR::UE::FunctionArg::Bool("bSweep", false));
    args.push_back(ProjectR::UE::FunctionArg::Bool("bTeleport", true));
    r.CallFunction(actor, "K2_SetActorLocation", args);
    r.CallFunction(actor, "SetActorLocation", args);
}

} // namespace

int NpcManager::GoldBarPrice(const std::string& item_id) {
    const std::string lower = Lower(item_id);
    if (lower.find("medkit") != std::string::npos) return 75;
    if (lower.find("shieldlarge") != std::string::npos) return 100;
    if (lower.find("shields") != std::string::npos) return 50;
    if (lower.find("bandage") != std::string::npos) return 25;
    if (lower.find("grappler") != std::string::npos) return 150;
    if (lower.find("goldbars") != std::string::npos) return 0;
    return 100;
}

NpcManager& NpcManager::Instance() {
    static NpcManager inst;
    return inst;
}

void NpcManager::BuildCuratedDefinitions() {
    Defs_.clear();
    int index = 0;
    for (const auto& npc : kCuratedNpcs) {
        ServiceNpcDef def;
        def.Id = "npc_" + std::to_string(++index);
        def.DisplayName = npc.Name;
        def.TandemClass = "FortTandemCharacter";
        def.Poi = npc.Poi;
        def.Location = FVector(npc.X, npc.Y, npc.Z);
        def.Service = npc.Service;
        def.HireAbility = npc.HireAbility;
        def.Era = npc.Era;
        def.GoldSellPrice = npc.GoldPrice;
        def.HireCost = npc.Service == NpcService::Hire ? 200 : 0;
        def.QuestId = npc.Service == NpcService::Quest ? ("Quest_" + std::string(npc.Poi)) : "";
        if (npc.Service == NpcService::Vendor || npc.Service == NpcService::Healing ||
            npc.Service == NpcService::Upgrade || npc.Service == NpcService::Rift) {
            def.Items = {"WID_Athena_MedKit", "WID_Athena_ShieldSmall", "WID_Athena_ShieldLarge",
                         "WID_Athena_Bandage"};
            if (npc.Service == NpcService::Upgrade) def.Items.push_back("WID_Athena_WeaponUpgrade");
            if (npc.Service == NpcService::Rift) def.Items.push_back("WID_Athena_Grappler");
        } else if (npc.Service == NpcService::Vehicle) {
            def.Items = {"WID_Athena_Vehicle_SUV", "WID_Athena_Vehicle_SportCar"};
        } else if (npc.Service == NpcService::Hire) {
            def.Items = {"Hire_" + std::string(npc.HireAbility)};
        }
        Defs_.push_back(std::move(def));
    }
}

void NpcManager::Initialize() {
    std::vector<std::string> tandem;
    auto& registry = PlaylistRegistry::Instance();
    for (const std::string& name : registry.AssetsByKind("FortTandemCharacter")) {
        if (std::find(tandem.begin(), tandem.end(), name) == tandem.end()) tandem.push_back(name);
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    std::vector<ProjectR::UE::UObject*> classes;
    if (r.IsInitialized()) {
        for (const char* cls_name : {"FortTandemCharacter", "FortTandemCharacterData", "AthenaTandemCharacter"}) {
            if (ProjectR::UE::UObject* cls = r.FindClass(cls_name)) classes.push_back(cls);
        }
    }
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Defs_.empty()) BuildCuratedDefinitions();
    DiscoveredTandem_ = std::move(tandem);
    TandemClasses_ = std::move(classes);
    Initialized_ = true;
}

void NpcManager::ResetForMatch() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Npcs_.clear();
    NextNpcId_ = 1;
}

const std::vector<ServiceNpcDef>& NpcManager::Definitions() const {
    return Defs_;
}

std::vector<std::string> NpcManager::DiscoveredTandemClasses() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return DiscoveredTandem_;
}

ProjectR::UE::UObject* NpcManager::SpawnNpcActor(const ServiceNpcDef& def, const FVector& location) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = r.GetWorld();
    if (!world) return nullptr;
    ProjectR::UE::UObject* cls = nullptr;
    for (ProjectR::UE::UObject* candidate : TandemClasses_) {
        if (candidate) {
            cls = candidate;
            break;
        }
    }
    if (!cls) cls = r.FindClass("FortTandemCharacter");
    if (!cls) cls = r.FindClass("FortAthenaAIBotController");
    if (!cls) cls = r.FindClass("FortAIPawn");
    if (!cls) return nullptr;
    ProjectR::UE::UObject* actor = ProjectR::UE::SpawnActorThroughWorld(world, cls, location, FRotator{});
    if (actor) {
        // Start the idle conversation/service state on the spawned NPC.
        std::wstring wide = ProjectR::UE::WidenAscii(def.DisplayName);
        ProjectR::UE::FString name = ProjectR::UE::TempFString(wide);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("DisplayName", &name, sizeof(ProjectR::UE::FString)));
        r.CallFunction(actor, "SetDisplayName", args);
    }
    return actor;
}

uint64_t NpcManager::SpawnServiceNpc(const std::string& def_id, const FVector& location) {
    ServiceNpcDef def;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Defs_.empty()) BuildCuratedDefinitions();
        auto it = std::find_if(Defs_.begin(), Defs_.end(),
                               [&def_id](const ServiceNpcDef& d) { return d.Id == def_id; });
        if (it == Defs_.end()) return 0;
        def = *it;
    }
    ProjectR::UE::UObject* actor = SpawnNpcActor(def, location);
    std::lock_guard<std::mutex> lock(Mutex_);
    SpawnedNpc npc;
    npc.Id = NextNpcId_++;
    npc.DefId = def.Id;
    npc.DisplayName = def.DisplayName;
    npc.Service = def.Service;
    npc.Location = location;
    npc.HomeLocation = location;
    npc.FollowTarget = location;
    npc.HoldLocation = location;
    npc.Actor = actor;
    npc.Controller = actor; // Tandem characters run their own controller logic.
    Npcs_.push_back(npc);
    return npc.Id;
}

uint64_t NpcManager::SpawnHiredFollower(ProjectR::UE::UObject* player_controller, const std::string& archetype) {
    if (!player_controller) return 0;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return 0;
    ProjectR::UE::UObject* owner_pawn = ProjectR::UE::ControllerPawn(player_controller);
    FVector owner_loc{};
    if (owner_pawn) ProjectR::UE::ReadActorLocation(owner_pawn, owner_loc);
    const std::string account = AccountIdFor(player_controller);
    const std::string role = archetype.empty() ? "Combat" : archetype;

    ServiceNpcDef def;
    def.DisplayName = "Hired " + role;
    def.TandemClass = "FortTandemCharacter";
    def.Poi = "Squad";
    def.Service = NpcService::Hire;
    def.HireAbility = role;
    def.Era = "Chapter 1 - Chapter 7";
    def.Items = {"Hire_" + role};

    const FVector spawn_loc(owner_loc.X + 140.0, owner_loc.Y + 120.0, owner_loc.Z);
    ProjectR::UE::UObject* actor = SpawnNpcActor(def, spawn_loc);
    if (!actor) return 0;

    int team = 1;
    int64_t owner_team = 0;
    if (r.GetIntProperty(player_controller, "TeamIndex", owner_team)) team = static_cast<int>(owner_team);

    uint64_t id = 0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        // One sandbox follower per player: dismiss the previous contract.
        for (auto& existing : Npcs_) {
            if (existing.Hired && existing.OwnerAccount == account) {
                existing.Hired = false;
                existing.State = FollowerState::Dismissed;
                existing.TeamIndex = 0;
                existing.SquadId = 0;
            }
        }
        SpawnedNpc npc;
        npc.Id = NextNpcId_++;
        npc.DefId = "sandbox_hired_" + std::to_string(npc.Id);
        npc.DisplayName = def.DisplayName;
        npc.Service = NpcService::Hire;
        npc.Location = spawn_loc;
        npc.HomeLocation = spawn_loc;
        npc.FollowTarget = spawn_loc;
        npc.HoldLocation = spawn_loc;
        npc.Actor = actor;
        npc.Controller = actor;
        npc.Hired = true;
        npc.OwnerAccount = account;
        npc.TeamIndex = team;
        npc.SquadId = team;
        npc.State = FollowerState::Following;
        Defs_.push_back(def);
        Defs_.back().Id = npc.DefId;
        id = npc.Id;
        Npcs_.push_back(std::move(npc));
    }

    for (ProjectR::UE::UObject* target : {actor}) {
        if (!target) continue;
        r.SetIntProperty(target, "TeamIndex", team);
        r.SetIntProperty(target, "SquadId", team);
        r.SetBoolProperty(target, "bIsHired", true);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Int("TeamIndex", team));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("Owner", player_controller));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("HiringController", player_controller));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("OwnerPawn", owner_pawn));
        r.CallFunction(target, "SetTeamIndex", args);
        r.CallFunction(target, "SetSquadId", args);
        r.CallFunction(target, "OnHired", args);
        r.CallFunction(target, "ServerRegisterSquadMember", args);
        r.CallFunction(target, "FollowOwner", args);
    }
    return id;
}

std::vector<uint64_t> NpcManager::SpawnServiceNpcsForPoi(const std::string& poi_name, const FVector& origin) {
    std::vector<ServiceNpcDef> matches;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Defs_.empty()) BuildCuratedDefinitions();
        for (const auto& def : Defs_) {
            if (poi_name.empty() || Lower(def.Poi) == Lower(poi_name)) matches.push_back(def);
        }
    }
    std::vector<uint64_t> ids;
    for (const auto& def : matches) {
        const uint64_t id = SpawnServiceNpc(def.Id, origin + def.Location);
        if (id != 0) ids.push_back(id);
    }
    return ids;
}

size_t NpcManager::SpawnAllServiceNpcs(const FVector& origin) {
    std::vector<ServiceNpcDef> all;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Defs_.empty()) BuildCuratedDefinitions();
        all = Defs_;
    }
    size_t spawned = 0;
    for (const auto& def : all) {
        if (SpawnServiceNpc(def.Id, origin + def.Location) != 0) ++spawned;
    }
    return spawned;
}

std::string NpcManager::AccountIdFor(ProjectR::UE::UObject* player_controller) const {
    return ProjectR::UE::ControllerAccountId(player_controller);
}

void NpcManager::ReadPawnLocation(ProjectR::UE::UObject* controller, FVector& out_location,
                                  FVector* out_velocity) const {
    out_location = FVector{};
    if (out_velocity) *out_velocity = FVector{};
    if (!controller) return;
    ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(controller);
    if (!pawn) return;
    ProjectR::UE::ReadActorLocation(pawn, out_location);
    if (out_velocity) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        FVector vel{};
        if (r.GetVectorProperty(pawn, "Velocity", vel)) *out_velocity = vel;
    }
}

int NpcManager::GetGoldBars(ProjectR::UE::UObject* player_controller) const {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    int64_t value = 0;
    if (player_controller && r.IsInitialized()) {
        if (r.GetIntProperty(player_controller, "GoldBars", value)) return static_cast<int>(value);
        if (r.GetIntProperty(player_controller, "Gold", value)) return static_cast<int>(value);
        if (r.GetIntProperty(player_controller, "CurrentGoldBars", value)) return static_cast<int>(value);
    }
    const std::string account = AccountIdFor(player_controller);
    std::lock_guard<std::mutex> lock(g_gold_mutex);
    auto it = g_gold_ledger.find(account);
    return it == g_gold_ledger.end() ? 0 : it->second;
}

bool NpcManager::AddGoldBars(ProjectR::UE::UObject* player_controller, int amount, int* out_balance) {
    if (amount == 0 && out_balance == nullptr) return true;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    const std::string account = AccountIdFor(player_controller);
    int new_balance = 0;
    bool wrote_property = false;
    if (player_controller && r.IsInitialized()) {
        int64_t current = 0;
        for (const char* prop : {"GoldBars", "Gold", "CurrentGoldBars"}) {
            if (!r.GetIntProperty(player_controller, prop, current)) continue;
            new_balance = static_cast<int>(current) + amount;
            if (new_balance < 0) return false;
            r.SetIntProperty(player_controller, prop, new_balance);
            wrote_property = true;
            break;
        }
    }
    {
        std::lock_guard<std::mutex> lock(g_gold_mutex);
        if (!wrote_property) {
            int& balance = g_gold_ledger[account];
            const int updated = balance + amount;
            if (updated < 0) return false;
            balance = updated;
            new_balance = balance;
        } else {
            g_gold_ledger[account] = new_balance;
        }
    }
    if (out_balance) *out_balance = new_balance;
    return true;
}

bool NpcManager::HandleInteract(ProjectR::UE::UObject* player_controller, ProjectR::UE::UObject* npc_actor) {
    if (!player_controller || !npc_actor) return false;
    SpawnedNpc npc;
    ServiceNpcDef def;
    bool found = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (const auto& candidate : Npcs_) {
            if (candidate.Actor == npc_actor || candidate.Controller == npc_actor) {
                npc = candidate;
                found = true;
                break;
            }
        }
        if (found) {
            for (const auto& d : Defs_) {
                if (d.Id == npc.DefId) {
                    def = d;
                    break;
                }
            }
        }
    }
    if (!found) return false;

    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        // ServerAttemptInteract hook: fire the engine interaction and conversation.
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Ptr("Controller", player_controller));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("InteractingController", player_controller));
        args.push_back(ProjectR::UE::FunctionArg::Ptr("Interactor", player_controller));
        r.CallFunction(npc_actor, "ServerAttemptInteract", args);
        ProjectR::UE::UObject* conversation = nullptr;
        for (const char* prop : {"FortConversationComponent", "ConversationComponent"}) {
            if (r.GetObjectProperty(npc_actor, prop, conversation) && conversation) break;
        }
        if (conversation) {
            std::vector<ProjectR::UE::FunctionArg> conv_args;
            conv_args.push_back(ProjectR::UE::FunctionArg::Ptr("Controller", player_controller));
            conv_args.push_back(ProjectR::UE::FunctionArg::Ptr("PlayerController", player_controller));
            r.CallFunction(conversation, "StartConversation", conv_args);
            r.CallFunction(conversation, "ServerStartConversation", conv_args);
        }
    }

    if (def.Service == NpcService::Hire) {
        TryHire(player_controller, npc.Id);
    }
    return true;
}

bool NpcManager::TryPurchase(ProjectR::UE::UObject* player_controller, const std::string& item_id,
                             int gold_price) {
    if (item_id.empty() || gold_price < 0) return false;
    const int balance = GetGoldBars(player_controller);
    if (balance < gold_price) return false;
    if (gold_price > 0 && !AddGoldBars(player_controller, -gold_price)) return false;
    // WID_Athena_GoldBars is the currency itself; everything else is granted as an item.
    if (Lower(item_id).find("goldbars") == std::string::npos) {
        ProjectR::UE::GiveItemToController(player_controller, item_id, 1, 0);
    }
    return true;
}

bool NpcManager::TryHire(ProjectR::UE::UObject* player_controller, uint64_t npc_actor_id) {
    if (!player_controller) return false;
    const std::string account = AccountIdFor(player_controller);
    SpawnedNpc hired;
    ServiceNpcDef def;
    int cost = 0;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        bool found = false;
        for (const auto& npc : Npcs_) {
            if (npc.Id != npc_actor_id) continue;
            if (npc.Service != NpcService::Hire && npc.Service != NpcService::Vendor) {
                // Service NPCs without a hire interaction cannot be recruited.
                if (npc.Service != NpcService::Healing) continue;
            }
            if (npc.Hired) {
                if (npc.OwnerAccount == account) return true;
                return false;
            }
            for (const auto& d : Defs_) {
                if (d.Id == npc.DefId) {
                    def = d;
                    break;
                }
            }
            cost = def.HireCost > 0 ? def.HireCost : 200;
            found = true;
            break;
        }
        if (!found) return false;
    }

    // Validate and deduct Gold Bars before dismissing the current follower, so
    // a failed hire leaves the existing follower in place.
    if (GetGoldBars(player_controller) < cost) return false;
    if (cost > 0 && !AddGoldBars(player_controller, -cost)) return false;

    bool ok = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& npc : Npcs_) {
            if (npc.Id != npc_actor_id) continue;
            if (npc.Hired) break;
            // Hiring replaces any existing follower.
            for (auto& other : Npcs_) {
                if (other.Hired && other.OwnerAccount == account) {
                    other.Hired = false;
                    other.OwnerAccount.clear();
                    other.State = FollowerState::Dismissed;
                    other.TeamIndex = 0;
                    other.SquadId = 0;
                }
            }
            npc.Hired = true;
            npc.OwnerAccount = account;
            npc.TeamIndex = 1;
            npc.SquadId = 1;
            npc.State = FollowerState::Following;
            npc.FollowTarget = npc.Location;
            hired = npc;
            ok = true;
            break;
        }
    }
    if (!ok) {
        if (cost > 0) AddGoldBars(player_controller, cost);
        return false;
    }

    // Match the owner's TeamIndex and SquadId so the follower is allied and
    // appears on the squad HUD.
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    int team = 1;
    int64_t owner_team = 0;
    if (r.IsInitialized() && r.GetIntProperty(player_controller, "TeamIndex", owner_team)) {
        team = static_cast<int>(owner_team);
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& npc : Npcs_) {
            if (npc.Id == hired.Id) {
                npc.TeamIndex = team;
                npc.SquadId = team;
                break;
            }
        }
    }
    if (r.IsInitialized()) {
        for (ProjectR::UE::UObject* target : {hired.Controller, hired.Actor}) {
            if (!target) continue;
            r.SetIntProperty(target, "TeamIndex", team);
            r.SetIntProperty(target, "SquadId", team);
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Int("TeamIndex", team));
            args.push_back(ProjectR::UE::FunctionArg::Ptr("Owner", player_controller));
            args.push_back(ProjectR::UE::FunctionArg::Ptr("HiringController", player_controller));
            r.CallFunction(target, "SetTeamIndex", args);
            r.CallFunction(target, "SetSquadId", args);
            r.CallFunction(target, "OnHired", args);
            r.CallFunction(target, "ServerRegisterSquadMember", args);
        }
    }
    return true;
}

bool NpcManager::DismissFollower(ProjectR::UE::UObject* player_controller) {
    const std::string account = AccountIdFor(player_controller);
    std::lock_guard<std::mutex> lock(Mutex_);
    bool any = false;
    for (auto& npc : Npcs_) {
        if (npc.Hired && npc.OwnerAccount == account) {
            npc.Hired = false;
            npc.OwnerAccount.clear();
            npc.State = FollowerState::Dismissed;
            npc.TeamIndex = 0;
            npc.SquadId = 0;
            any = true;
        }
    }
    return any;
}

bool NpcManager::IssueSquadPing(ProjectR::UE::UObject* player_controller, const std::string& command) {
    if (!player_controller) return false;
    const std::string account = AccountIdFor(player_controller);
    FVector owner_loc{};
    FVector owner_vel{};
    ReadPawnLocation(player_controller, owner_loc, &owner_vel);
    const std::string cmd = Lower(command);
    if (cmd == "dismiss" || cmd == "cancel") return DismissFollower(player_controller);

    bool changed = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& npc : Npcs_) {
            if (!npc.Hired || npc.OwnerAccount != account) continue;
            if (cmd == "follow") {
                npc.State = FollowerState::Following;
            } else if (cmd == "hold position" || cmd == "hold") {
                npc.State = FollowerState::Holding;
                npc.HoldLocation = npc.Location;
            } else if (cmd == "move here" || cmd == "move") {
                npc.State = FollowerState::MovingTo;
                npc.FollowTarget = owner_loc;
            } else if (cmd == "attack" || cmd == "combat") {
                npc.State = FollowerState::Combat;
            } else {
                return false;
            }
            changed = true;
        }
    }
    if (!changed) return false;
    // ServerSendPing hook lets the game HUD show the squad command.
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        std::wstring wide = ProjectR::UE::WidenAscii(command);
        ProjectR::UE::FString cmd_str = ProjectR::UE::TempFString(wide);
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Raw("Command", &cmd_str, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Raw("PingCommand", &cmd_str, sizeof(ProjectR::UE::FString)));
        args.push_back(ProjectR::UE::FunctionArg::Raw("Location", &owner_loc, sizeof(FVector)));
        r.CallFunction(player_controller, "ServerSendPing", args);
    }
    return true;
}

const SpawnedNpc* NpcManager::FindByActor(const ProjectR::UE::UObject* actor) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& npc : Npcs_) {
        if (npc.Actor == actor || npc.Controller == actor) return &npc;
    }
    return nullptr;
}

std::vector<SpawnedNpc> NpcManager::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Npcs_;
}

size_t NpcManager::SpawnedCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Npcs_.size();
}

size_t NpcManager::HiredCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    size_t n = 0;
    for (const auto& npc : Npcs_) {
        if (npc.Hired) ++n;
    }
    return n;
}

void NpcManager::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    TickFollowers(delta_seconds);
}

void NpcManager::TickFollowers(double delta_seconds) {
    const auto tick_start = std::chrono::steady_clock::now();
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    // Snapshot the player controllers once per tick so followers can locate owners.
    std::vector<ProjectR::UE::UObject*> owner_controllers;
    if (r.IsInitialized()) {
        const auto controllers = r.FindObjectsByClass("FortPlayerControllerAthena", 128);
        owner_controllers = controllers;
        if (owner_controllers.empty()) owner_controllers = r.FindObjectsByClass("FortPlayerController", 128);
    }

    std::vector<uint64_t> due;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& npc : Npcs_) {
            if (!npc.Hired) continue;
            npc.NextTickIn -= delta_seconds;
            if (npc.NextTickIn > 0.0) continue;
            npc.NextTickIn = 0.2;
            due.push_back(npc.Id);
        }
    }

    for (uint64_t id : due) {
        const double elapsed_ms = std::chrono::duration<double, std::milli>(
                                      std::chrono::steady_clock::now() - tick_start)
                                      .count();
        if (elapsed_ms >= 2.0) continue;
        SpawnedNpc npc;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = std::find_if(Npcs_.begin(), Npcs_.end(), [id](const SpawnedNpc& n) { return n.Id == id; });
            if (it == Npcs_.end() || !it->Hired) continue;
            npc = *it;
        }
        ProjectR::UE::UObject* owner_pc = nullptr;
        for (ProjectR::UE::UObject* pc : owner_controllers) {
            if (AccountIdFor(pc) == npc.OwnerAccount) {
                owner_pc = pc;
                break;
            }
        }
        ProjectR::UE::UObject* owner_pawn = ProjectR::UE::ControllerPawn(owner_pc);
        FVector owner_loc{};
        FVector owner_vel{};
        if (owner_pawn) {
            ProjectR::UE::ReadActorLocation(owner_pawn, owner_loc);
            FVector vel{};
            if (r.GetVectorProperty(owner_pawn, "Velocity", vel)) owner_vel = vel;
        }
        TickFollower(npc, delta_seconds);
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = std::find_if(Npcs_.begin(), Npcs_.end(), [id](const SpawnedNpc& n) { return n.Id == id; });
            if (it != Npcs_.end()) {
                const FVector old_location = it->Location;
                it->Location = npc.Location;
                it->State = npc.State;
                it->HoldLocation = npc.HoldLocation;
                it->FollowTarget = npc.FollowTarget;
                it->ReviveProgress = npc.ReviveProgress;
                it->SupplyDropsUsed = npc.SupplyDropsUsed;
                if ((it->Location - old_location).SizeSquared() > 1.0) {
                    SetActorLocationReflected(it->Actor, it->Location);
                }
            }
        }
    }
}

void NpcManager::TickFollower(SpawnedNpc& npc, double delta_seconds) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    // Locate the owner controller and pawn again for the AI step.
    ProjectR::UE::UObject* owner_pc = nullptr;
    for (ProjectR::UE::UObject* pc : r.FindObjectsByClass("FortPlayerControllerAthena", 64)) {
        if (AccountIdFor(pc) == npc.OwnerAccount) {
            owner_pc = pc;
            break;
        }
    }
    if (!owner_pc) {
        for (ProjectR::UE::UObject* pc : r.FindObjectsByClass("FortPlayerController", 64)) {
            if (AccountIdFor(pc) == npc.OwnerAccount) {
                owner_pc = pc;
                break;
            }
        }
    }
    ProjectR::UE::UObject* owner_pawn = ProjectR::UE::ControllerPawn(owner_pc);
    FVector owner_loc{};
    FVector owner_vel{};
    if (owner_pawn) {
        ProjectR::UE::ReadActorLocation(owner_pawn, owner_loc);
        FVector vel{};
        if (r.GetVectorProperty(owner_pawn, "Velocity", vel)) owner_vel = vel;
    }
    // Combat: pick the closest alive enemy bot and move/fire at it while
    // following. Holding/moving/reviving orders keep priority.
    if (r.IsInitialized() && (npc.State == FollowerState::Following || npc.State == FollowerState::Combat)) {
        const std::vector<BotState> bots = BotManager::Instance().Snapshot();
        const BotState* nearest = nullptr;
        double best = 5000.0 * 5000.0;
        for (const BotState& bot : bots) {
            if (!bot.Alive || bot.TeamIndex == npc.TeamIndex) continue;
            const double dist = (bot.Location - npc.Location).SizeSquared();
            if (dist < best) {
                best = dist;
                nearest = &bot;
            }
        }
        ProjectR::UE::UObject* actor = npc.Controller ? npc.Controller : npc.Actor;
        if (nearest && actor) {
            const FVector enemy_loc = nearest->Location;
            std::vector<ProjectR::UE::FunctionArg> focus_args;
            focus_args.push_back(ProjectR::UE::FunctionArg::Raw("FocusLocation", &enemy_loc, sizeof(FVector)));
            focus_args.push_back(ProjectR::UE::FunctionArg::Raw("FocalPoint", &enemy_loc, sizeof(FVector)));
            r.CallFunction(actor, "SetFocalPoint", focus_args);
            std::vector<ProjectR::UE::FunctionArg> move_args;
            move_args.push_back(ProjectR::UE::FunctionArg::Raw("Dest", &enemy_loc, sizeof(FVector)));
            move_args.push_back(ProjectR::UE::FunctionArg::Raw("Destination", &enemy_loc, sizeof(FVector)));
            move_args.push_back(ProjectR::UE::FunctionArg::Raw("GoalLocation", &enemy_loc, sizeof(FVector)));
            move_args.push_back(ProjectR::UE::FunctionArg::Float("Speed", 480.0));
            r.CallFunction(actor, "MoveToLocation", move_args);
            r.CallFunction(actor, "StartFire", {ProjectR::UE::FunctionArg::Bool("bStartedFire", true)});
            r.CallFunction(actor, "BeginFire", {ProjectR::UE::FunctionArg::Bool("bStartedFire", true)});
            npc.FollowTarget = enemy_loc;
            if (npc.State == FollowerState::Following) npc.State = FollowerState::Combat;
        } else if (actor) {
            r.CallFunction(actor, "StopFire");
            if (npc.State == FollowerState::Combat) npc.State = FollowerState::Following;
        }
    }
    RunFollowerAi(npc, delta_seconds, owner_pawn, owner_pc, owner_loc, owner_vel);
}

void NpcManager::RunFollowerAi(SpawnedNpc& npc, double delta_seconds, ProjectR::UE::UObject* owner_pawn,
                               ProjectR::UE::UObject* owner_controller, const FVector& owner_location,
                               const FVector& owner_velocity) {
    (void)delta_seconds;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();

    // Downed-teammate revive has priority over movement. Read both flags so the
    // second is checked even when the engine exposes bIsDBNO with a false value.
    bool owner_downed = false;
    if (owner_pawn) {
        bool dbno = false;
        bool downed = false;
        const bool has_dbno = r.GetBoolProperty(owner_pawn, "bIsDBNO", dbno);
        const bool has_downed = r.GetBoolProperty(owner_pawn, "bIsDowned", downed);
        owner_downed = (has_dbno && dbno) || (has_downed && downed);
    }
    // Fall back to the offline DBNO state when the engine flag is not exposed.
    if (!owner_downed && owner_controller) {
        owner_downed = GameplayModern::Instance().GetPlayer(AccountIdFor(owner_controller)).Dbno;
        if (owner_downed && owner_pawn) {
            r.SetBoolProperty(owner_pawn, "bIsDBNO", true);
            r.SetBoolProperty(owner_pawn, "bIsDowned", true);
        }
    }
    if (owner_downed && owner_pawn) {
        npc.State = FollowerState::Reviving;
        npc.ReviveProgress += 0.25; // called at 5 Hz
        // Move to the owner first.
        const double dist = (owner_location - npc.Location).Size();
        if (dist > 200.0) {
            npc.Location = npc.Location + (owner_location - npc.Location) * std::min(1.0, 900.0 / std::max(dist, 1.0));
        }
        if (npc.ReviveProgress >= 2.0) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Ptr("Reviver", npc.Controller ? npc.Controller : npc.Actor));
            args.push_back(ProjectR::UE::FunctionArg::Ptr("PlayerController", owner_controller));
            r.CallFunction(owner_pawn, "ReviveFromDBNO", args);
            r.CallFunction(owner_controller, "ServerRevivePlayer", args);
            if (owner_controller) {
                GameplayModern::Instance().RevivePlayer(AccountIdFor(owner_controller));
            }
            npc.ReviveProgress = 0.0;
            npc.State = FollowerState::Following;
        }
        return;
    }
    if (npc.State == FollowerState::Reviving) {
        npc.ReviveProgress = 0.0;
        npc.State = FollowerState::Following;
    }

    if (npc.State == FollowerState::Dismissed) return;

    auto move_toward = [&](const FVector& target, double speed, double teleport_distance) {
        const FVector delta = target - npc.Location;
        const double dist = delta.Size();
        if (dist > teleport_distance) {
            npc.Location = target; // long-range catch-up teleport
            return;
        }
        if (dist > 2.0) {
            const double step = std::min(dist, speed * 0.2);
            npc.Location = npc.Location + delta * (step / dist);
        }
    };

    switch (npc.State) {
        case FollowerState::Following: {
            FVector vel_dir(0, 0, 0);
            const double speed = owner_velocity.Size();
            if (speed > 50.0) vel_dir = owner_velocity * (1.0 / speed);
            FVector target(owner_location.X - vel_dir.X * 220.0 + 90.0,
                           owner_location.Y - vel_dir.Y * 220.0,
                           owner_location.Z);
            // Teleport catch-up when the follower is more than 5000 units behind.
            move_toward(target, 560.0, 5000.0);
            break;
        }
        case FollowerState::Holding:
            npc.Location = npc.HoldLocation;
            break;
        case FollowerState::MovingTo: {
            const double dist = (npc.FollowTarget - npc.Location).Size();
            if (dist <= 120.0) {
                npc.State = FollowerState::Holding;
                npc.HoldLocation = npc.Location;
            } else {
                move_toward(npc.FollowTarget, 560.0, 1e12);
            }
            break;
        }
        case FollowerState::Combat: {
            // Hold near the owner and engage; after 4 seconds without enemies return to follow.
            move_toward(owner_location, 560.0, 5000.0);
            if (npc.SupplyDropsUsed >= 4) {
                npc.SupplyDropsUsed = 0;
                npc.State = FollowerState::Following;
            } else {
                npc.SupplyDropsUsed++;
            }
            break;
        }
        default:
            break;
    }

    // Ability usage: Medic heals the owner, Supply drops items, Scout pings.
    if (npc.Service == NpcService::Hire && owner_pawn) {
        std::string ability;
        {
            // The ability comes from the NPC definition; the Service field carries the
            // hire-ability name through the actor's DisplayName suffix when available.
        }
        // Generic ability hooks: the engine side executes whatever the build exposes.
        if (npc.SupplyDropsUsed % 25 == 0 && npc.State == FollowerState::Following) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Ptr("Owner", owner_pawn));
            args.push_back(ProjectR::UE::FunctionArg::Ptr("PlayerController", owner_controller));
            r.CallFunction(npc.Controller ? npc.Controller : npc.Actor, "ServerFollowerAbility", args);
            r.CallFunction(npc.Controller ? npc.Controller : npc.Actor, "UseFollowerAbility", args);
            ++npc.SupplyDropsUsed;
            if (owner_controller && npc.SupplyDropsUsed == 25) {
                // Medic burst: heal the owner when low.
                double health = 100.0;
                if (r.GetFloatProperty(owner_pawn, "Health", health) && health < 60.0) {
                    r.SetFloatProperty(owner_pawn, "Health", 100.0);
                    ProjectR::UE::GiveItemToController(owner_controller, "WID_Athena_MedKit", 1, 0);
                }
            }
        }
    }
}

} // namespace ProjectR::Server
