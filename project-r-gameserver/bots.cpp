#include "bots.h"

#include "gamemodes.h"
#include "playlist_registry.h"
#include "ue_helpers.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <mutex>
#include <unordered_map>

namespace ProjectR::Server {

namespace {

std::atomic<uint32_t> g_configured_bots{99};
std::atomic<double> g_last_ai_tick_ms{0.0};
std::atomic<uint32_t> g_deferred_ai_updates{0};

uint64_t CellKey(double x, double y) {
    const int64_t cx = static_cast<int64_t>(std::floor(x / 8000.0));
    const int64_t cy = static_cast<int64_t>(std::floor(y / 8000.0));
    const uint64_t ux = static_cast<uint64_t>(static_cast<uint32_t>(cx));
    const uint64_t uy = static_cast<uint64_t>(static_cast<uint32_t>(cy));
    return (ux << 32) ^ uy;
}

struct BossDropInfo {
    const char* Keyword;
    const char* MythicWeapon;
    const char* Medallion;
    const char* Keycard;
};

// Bosses by chapter with their signature drops.
const BossDropInfo kBossDrops[] = {
    // Chapter 2 - 3 mythic bosses (no medallions yet).
    {"midas", "WID_Midas_DualPistol_Athena_Mythic", "", ""},
    {"brutus", "WID_Brutus_Minigun_Athena_Mythic", "", ""},
    {"meowscles", "WID_Meowscles_Rifle_Athena_Mythic", "", ""},
    {"skye", "WID_Skye_Assault_Athena_Mythic", "", ""},
    {"deadpool", "WID_Deadpool_HandCannons_Athena_Mythic", "", ""},
    {"wolverine", "WID_Wolverine_Claws_Athena_Mythic", "", ""},
    {"ironman", "WID_IronMan_Repulsors_Athena_Mythic", "", ""},
    {"iron man", "WID_IronMan_Repulsors_Athena_Mythic", "", ""},
    {"thor", "WID_Thor_Hammer_Athena_Mythic", "", ""},
    {"mando", "WID_Mandalorian_Rifle_Athena_Mythic", "", ""},
    {"mandalorian", "WID_Mandalorian_Rifle_Athena_Mythic", "", ""},
    {"predator", "WID_Predator_PlasmaCaster_Athena_Mythic", "", ""},
    {"terminator", "WID_Terminator_Shotgun_Athena_Mythic", "", ""},
    {"kratos", "WID_Kratos_Axe_Athena_Mythic", "", ""},
    {"geralt", "WID_Geralt_Sword_Athena_Mythic", "", ""},
    {"doom", "WID_Doom_ArcaneGauntlets_Athena_Mythic", "", ""},
    {"vader", "WID_Vader_Lightsaber_Athena_Mythic", "", ""},
    // Chapter 4 - 5 bosses with Medallions and Vault Keycards.
    {"valeria", "WID_Valeria_Sniper_Athena_Mythic", "Medallion_Valeria", ""},
    {"highcard", "WID_Highcard_Sniper_Athena_Mythic", "Medallion_Highcard", "Keycard_Vault"},
    {"thorne", "WID_Thorne_Shotgun_Athena_Mythic", "Medallion_Thorne", ""},
    {"kado", "WID_Kado_Blade_Athena_Mythic", "Medallion_Kado", "Keycard_Vault"},
    {"ares", "WID_Ares_Shotgun_Athena_Mythic", "Medallion_Ares", ""},
    {"nyx", "WID_Nyx_Shotgun_Athena_Mythic", "Medallion_Nyx", ""},
    {"cerberus", "WID_Cerberus_Shotgun_Athena_Mythic", "Medallion_Cerberus", ""},
    {"zeus", "WID_Zeus_Thunderbolt_Athena_Mythic", "Medallion_Zeus", ""},
    {"hades", "WID_Hades_Harbinger_Athena_Mythic", "Medallion_Hades", ""},
    {"megalodon", "WID_MegaloDon_Shotgun_Athena_Mythic", "Medallion_MegaloDon", ""},
    {"megalo don", "WID_MegaloDon_Shotgun_Athena_Mythic", "Medallion_MegaloDon", ""},
    {"machinist", "WID_Machinist_Shotgun_Athena_Mythic", "Medallion_Machinist", ""},
    {"ringmaster", "WID_Ringmaster_Shotgun_Athena_Mythic", "Medallion_RingmasterScarr", ""},
    {"scarr", "WID_Ringmaster_Shotgun_Athena_Mythic", "Medallion_RingmasterScarr", ""},
    {"emmafrost", "WID_EmmaFrost_Shotgun_Athena_Mythic", "Medallion_EmmaFrost", ""},
    {"emma frost", "WID_EmmaFrost_Shotgun_Athena_Mythic", "Medallion_EmmaFrost", ""},
    {"mysterio", "WID_Mysterio_Shotgun_Athena_Mythic", "Medallion_Mysterio", ""},
    {"shogun", "WID_Shogun_Katana_Athena_Mythic", "Medallion_Shogun", ""},
    // Chapter 6 - 7 bosses drop Mythics plus Sprites and Boons.
    {"xenomorph", "WID_Xenomorph_Rifle_Athena_Mythic", "", ""},
    {"vini", "WID_ViniJr_Shotgun_Athena_Mythic", "", ""},
    {"iceking", "WID_IceKing_Sword_Athena_Mythic", "", ""},
    {"stormking", "WID_StormKing_Horn_Athena_Mythic", "", ""},
};

struct SpiritDrop {
    const char* Keyword;
    const char* Sprite;
    const char* Boon;
};

const SpiritDrop kSpiritDrops[] = {
    {"water", "Sprite_Water", "Boon_WaterDash"},
    {"earth", "Sprite_Earth", "Boon_EarthSlam"},
    {"fire", "Sprite_Fire", "Boon_FireBurst"},
    {"air", "Sprite_Air", "Boon_AirJump"},
    {"void", "Sprite_Void", "Boon_VoidStep"},
    {"grim", "Sprite_Grim", "Boon_GrimBlessing"},
    {"duck", "Sprite_Duck", "Boon_DuckFloat"},
};

struct CuratedDef {
    const char* Name;
    const char* Tier;
};

// Used only when the mounted build exposes fewer than five AI definitions.
const CuratedDef kCuratedDefinitions[] = {
    {"CombatBot_Ch1", "Combat"},
    {"Guard_IO", "Guard"},
    {"Henchman_IO", "Henchman"},
    {"Boss_Midas", "Boss"},
    {"Boss_Brutus", "Boss"},
    {"Boss_Skye", "Boss"},
    {"Boss_Meowscles", "Boss"},
    {"Boss_Deadpool", "Boss"},
    {"Boss_Wolverine", "Boss"},
    {"Boss_IronMan", "Boss"},
    {"Boss_Thor", "Boss"},
    {"Boss_Mandalorian", "Boss"},
    {"Boss_Predator", "Boss"},
    {"Boss_DoctorDoom", "Boss"},
    {"Boss_DarthVader", "Boss"},
    {"Boss_Valeria", "Boss"},
    {"Boss_Highcard", "Boss"},
    {"Boss_Thorne", "Boss"},
    {"Boss_Kado", "Boss"},
    {"Boss_Ares", "Boss"},
    {"Boss_Nyx", "Boss"},
    {"Boss_Cerberus", "Boss"},
    {"Boss_Zeus", "Boss"},
    {"Boss_Hades", "Boss"},
    {"Boss_MegaloDon", "Boss"},
    {"Boss_Machinist", "Boss"},
    {"Boss_RingmasterScarr", "Boss"},
    {"Boss_EmmaFrost", "Boss"},
    {"Boss_Mysterio", "Boss"},
    {"Boss_Shogun", "Boss"},
    {"Boss_Xenomorph", "Boss"},
    {"Boss_ViniJr", "Boss"},
    {"Boss_IceKing", "Boss"},
    {"Boss_StormKing", "Boss"},
    {"Husk_Default", "Husk"},
    {"Husk_Smasher", "Husk"},
    {"Husk_Lobber", "Husk"},
    {"MistMonster_Default", "MistMonster"},
    {"MiniBoss_Golem", "MiniBoss"},
};

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

bool Has(const std::string& haystack, const char* needle) {
    return haystack.find(needle) != std::string::npos;
}

ProjectR::UE::UObject* FindClassCached(const std::string& class_name) {
    static std::mutex mtx;
    static std::unordered_map<std::string, ProjectR::UE::UObject*> cache;
    {
        std::lock_guard<std::mutex> lock(mtx);
        if (auto it = cache.find(class_name); it != cache.end()) return it->second;
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    ProjectR::UE::UObject* cls = r.IsInitialized() ? r.FindClass(class_name) : nullptr;
    if (cls) {
        // Only cache hits; a miss early in startup must not poison later spawns.
        std::lock_guard<std::mutex> lock(mtx);
        cache[class_name] = cls;
    }
    return cls;
}

} // namespace

BotTier BotManager::TierForDefinition(const std::string& definition) {
    const std::string lower = Lower(definition);
    if (Has(lower, "miniboss") || Has(lower, "golem")) return BotTier::MiniBoss;
    if (Has(lower, "boss") || Has(lower, "stormking") || Has(lower, "midas") || Has(lower, "brutus") ||
        Has(lower, "skye") || Has(lower, "meowscles") || Has(lower, "deadpool") || Has(lower, "wolverine") ||
        Has(lower, "ironman") || Has(lower, "thor") || Has(lower, "mandalorian") || Has(lower, "predator") ||
        Has(lower, "doom") || Has(lower, "vader") || Has(lower, "valeria") || Has(lower, "highcard") ||
        Has(lower, "thorne") || Has(lower, "kado") || Has(lower, "ares") || Has(lower, "nyx") ||
        Has(lower, "cerberus") || Has(lower, "zeus") || Has(lower, "hades") || Has(lower, "megalodon") ||
        Has(lower, "megalo don") || Has(lower, "machinist") || Has(lower, "ringmaster") || Has(lower, "scarr") ||
        Has(lower, "shogun") || Has(lower, "xenomorph") || Has(lower, "iceking") || Has(lower, "ktulon") ||
        Has(lower, "theboss") || Has(lower, "tyrant")) {
        return BotTier::Boss;
    }
    if (Has(lower, "mist") && Has(lower, "monster")) return BotTier::MistMonster;
    if (Has(lower, "smasher") || Has(lower, "taker") || Has(lower, "blaster") ||
        Has(lower, "flinger") || Has(lower, "propanepanic")) {
        return BotTier::MistMonster;
    }
    if (Has(lower, "husk") || Has(lower, "lobber") || Has(lower, "pitcher") || Has(lower, "shielder")) {
        return BotTier::Husk;
    }
    if (Has(lower, "guard")) return BotTier::Guard;
    if (Has(lower, "henchman") || Has(lower, "agent") || Has(lower, "brute")) return BotTier::Henchman;
    return BotTier::Combat;
}

std::vector<std::string> BotManager::DropsForBot(const std::string& definition, BotTier tier) {
    std::vector<std::string> drops;
    const std::string lower = Lower(definition);

    if (tier == BotTier::Boss || tier == BotTier::MiniBoss) {
        for (const auto& info : kBossDrops) {
            if (!Has(lower, info.Keyword) && lower != Lower(info.Keyword)) continue;
            if (info.MythicWeapon && info.MythicWeapon[0]) drops.emplace_back(info.MythicWeapon);
            if (info.Medallion && info.Medallion[0]) drops.emplace_back(info.Medallion);
            if (info.Keycard && info.Keycard[0]) drops.emplace_back(info.Keycard);
            break;
        }
        // Chapter 6 - 7 Sprites and Boons.
        if (Has(lower, "sprite") || Has(lower, "boon") || Has(lower, "shogun") || Has(lower, "xeno") ||
            Has(lower, "vini") || Has(lower, "ice") || Has(lower, "void") || Has(lower, "storm")) {
            bool added_spirit = false;
            for (const auto& s : kSpiritDrops) {
                if (Has(lower, s.Keyword)) {
                    drops.emplace_back(s.Sprite);
                    drops.emplace_back(s.Boon);
                    added_spirit = true;
                }
            }
            if (!added_spirit) {
                drops.emplace_back("Sprite_Water");
                drops.emplace_back("Boon_WaterDash");
            }
        }
        if (drops.empty()) {
            drops.emplace_back("WID_Assault_Auto_Athena_Mythic");
            drops.emplace_back("Medallion_Boss");
        }
        return drops;
    }

    switch (tier) {
        case BotTier::Henchman:
            drops = {"WID_SMG_Athena_Uncommon", "Ammo_Light_Bullets"};
            break;
        case BotTier::Guard:
            drops = {"WID_Rifle_Assault_Athena_Uncommon", "Ammo_Medium_Bullets"};
            break;
        case BotTier::Husk:
            drops = {"Ammo_Light_Bullets"};
            break;
        case BotTier::MistMonster:
            drops = {"WID_Shotgun_Athena_Rare", "Ammo_Shells"};
            break;
        case BotTier::Combat:
        default:
            drops = {"WID_Pistol_Athena_Common", "Ammo_Light_Bullets"};
            break;
    }
    return drops;
}

BotManager& BotManager::Instance() {
    static BotManager inst;
    return inst;
}

void BotManager::ConfigureBotFill(uint32_t count) {
    g_configured_bots.store(std::min<uint32_t>(count, 99));
}

uint32_t BotManager::ConfiguredBotFill() const {
    return g_configured_bots.load();
}

uint32_t BotManager::ActiveBotCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return static_cast<uint32_t>(Bots_.size());
}

uint32_t BotManager::AliveBotCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    uint32_t n = 0;
    for (const auto& bot : Bots_) {
        if (bot.Alive) ++n;
    }
    return n;
}

void BotManager::ScanBotDefinitions() {
    std::vector<std::string> found;
    auto& registry = PlaylistRegistry::Instance();
    for (const std::string& name : registry.AssetsByKind("FortAthenaAIBotCustomizationData")) {
        if (std::find(found.begin(), found.end(), name) == found.end()) found.push_back(name);
    }
    // Curated fallback names keep every boss tier spawnable when the build
    // names its AI assets differently.
    for (const auto& def : kCuratedDefinitions) {
        if (found.size() >= 5 && std::string(def.Tier) == "Combat") break;
        if (std::find(found.begin(), found.end(), def.Name) == found.end()) found.emplace_back(def.Name);
    }
    std::vector<std::string> bosses;
    for (const auto& name : found) {
        const BotTier tier = TierForDefinition(name);
        if (tier == BotTier::Boss || tier == BotTier::MiniBoss) bosses.push_back(name);
    }
    std::lock_guard<std::mutex> lock(Mutex_);
    Definitions_ = std::move(found);
    BossDefinitions_ = std::move(bosses);
}

size_t BotManager::DefinitionCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Definitions_.size();
}

std::vector<std::string> BotManager::AllDefinitions() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Definitions_;
}

std::vector<std::string> BotManager::BossDefinitions() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return BossDefinitions_;
}

ProjectR::UE::UObject* BotManager::SpawnReflectedActor(const std::string& class_name, const FVector& location) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = r.GetWorld();
    if (!world) return nullptr;
    ProjectR::UE::UObject* cls = FindClassCached(class_name);
    if (!cls) return nullptr;
    return ProjectR::UE::SpawnActorThroughWorld(world, cls, location, FRotator{});
}

void BotManager::ResetForMatch() {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& bot : Bots_) {
        if (bot.Controller) {
            auto& r = ProjectR::UE::ReflectionResolver::Instance();
            r.CallFunction(bot.Controller, "Destroy");
        }
    }
    Bots_.clear();
    NextBotId_ = 1;
}

uint32_t BotManager::SpawnBot(const BotSpawnRequest& request) {
    BotState bot;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        bot.Id = NextBotId_++;
    }
    bot.Definition = request.DefinitionName.empty() ? "CombatBot_Ch1" : request.DefinitionName;
    bot.DisplayName = request.DisplayName.empty()
                          ? ("ProjectR_Bot_" + std::to_string(bot.Id))
                          : request.DisplayName;
    bot.Tier = request.Tier;
    bot.TeamIndex = request.TeamIndex;
    bot.Location = request.Location;
    bot.HomeLocation = request.Location;
    bot.FocalPoint = request.Location;
    bot.MaxHealth = request.MaxHealth > 0.0 ? request.MaxHealth : 100.0;
    if (bot.Tier == BotTier::Boss) bot.MaxHealth = std::max(bot.MaxHealth, 5000.0);
    if (bot.Tier == BotTier::MiniBoss) bot.MaxHealth = std::max(bot.MaxHealth, 2500.0);
    bot.Health = bot.MaxHealth;
    bot.Alive = true;
    bot.CosmeticId = request.CosmeticId;
    bot.WeaponId = request.WeaponId;
    const PlaylistRules active_rules = GameModeManager::Instance().CurrentRules();
    bot.DropItems = FilterLootDrops(active_rules, DropsForBot(bot.Definition, bot.Tier));
    if (bot.WeaponId.empty()) bot.WeaponId = LootPoolDefaultWeapon(active_rules);
    for (const auto& drop : bot.DropItems) {
        if (drop.rfind("Medallion_", 0) == 0) bot.MedallionId = drop;
        if (drop.rfind("Boon_", 0) == 0) bot.BoonId = drop;
        if (drop.rfind("Sprite_", 0) == 0) bot.SpriteId = drop;
    }

    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        ProjectR::UE::UObject* controller_cls = FindClassCached("FortAthenaAIBotController");
        if (!controller_cls) controller_cls = FindClassCached("FortAIController");
        if (!controller_cls) controller_cls = FindClassCached("AIController");
        ProjectR::UE::UObject* world = r.GetWorld();
        if (controller_cls && world) {
            bot.Controller = ProjectR::UE::SpawnActorThroughWorld(world, controller_cls, bot.Location, FRotator{});
        }
        if (bot.Controller) {
            ProjectR::UE::UObject* pawn_cls = FindClassCached("FortAIPawn");
            if (!pawn_cls) pawn_cls = FindClassCached("FortAthenaAIPawn");
            if (pawn_cls && world) {
                bot.Pawn = ProjectR::UE::SpawnActorThroughWorld(world, pawn_cls, bot.Location, FRotator{});
            }
            r.SetIntProperty(bot.Controller, "TeamIndex", bot.TeamIndex);
            r.SetIntProperty(bot.Controller, "SquadId", bot.TeamIndex);
            r.SetBoolProperty(bot.Controller, "bIsABot", true);
            if (bot.Pawn) {
                std::vector<ProjectR::UE::FunctionArg> args;
                args.push_back(ProjectR::UE::FunctionArg::Ptr("Pawn", bot.Pawn));
                r.CallFunction(bot.Controller, "Possess", args);
                r.CallFunction(bot.Controller, "OnPossess", args);
            }
            // Apply the discovered customization definition when present.
            ProjectR::UE::UObject* def = r.FindObject(bot.Definition);
            if (!def) def = r.FindObjectFast(bot.Definition);
            if (def) {
                std::vector<ProjectR::UE::FunctionArg> args;
                args.push_back(ProjectR::UE::FunctionArg::Ptr("BotCustomizationData", def));
                args.push_back(ProjectR::UE::FunctionArg::Ptr("CustomizationData", def));
                r.CallFunction(bot.Controller, "ApplyBotCustomization", args);
                r.CallFunction(bot.Controller, "SetCustomizationData", args);
                r.SetObjectProperty(bot.Controller, "BotCustomizationData", def);
                if (bot.Pawn) r.SetObjectProperty(bot.Pawn, "BotCustomizationData", def);
            }
            // Auto-updated cosmetic outfit selected by the sandbox spawnbot command.
            if (!bot.CosmeticId.empty()) {
                ProjectR::UE::UObject* cosmetic = r.FindObject(bot.CosmeticId);
                if (!cosmetic) cosmetic = r.FindObjectFast(bot.CosmeticId);
                if (cosmetic) {
                    r.SetObjectProperty(bot.Controller, "CustomizationData", cosmetic);
                    if (bot.Pawn) r.SetObjectProperty(bot.Pawn, "CustomizationData", cosmetic);
                    std::vector<ProjectR::UE::FunctionArg> c_args;
                    c_args.push_back(ProjectR::UE::FunctionArg::Ptr("CosmeticData", cosmetic));
                    c_args.push_back(ProjectR::UE::FunctionArg::Ptr("CustomizationData", cosmetic));
                    c_args.push_back(ProjectR::UE::FunctionArg::Ptr("OutfitData", cosmetic));
                    r.CallFunction(bot.Controller, "ApplyBotCosmetic", c_args);
                    r.CallFunction(bot.Controller, "SetCosmeticItem", c_args);
                    if (bot.Pawn) {
                        r.CallFunction(bot.Pawn, "ApplyCosmetic", c_args);
                        r.CallFunction(bot.Pawn, "SetCosmeticItem", c_args);
                    }
                }
            }
            // Auto-updated weapon: grant to the bot controller and expose on the pawn.
            if (!bot.WeaponId.empty()) {
                std::string weapon_lookup = bot.WeaponId;
                const size_t colon = weapon_lookup.find(':');
                if (colon != std::string::npos && weapon_lookup.find('/') == std::string::npos) {
                    weapon_lookup = weapon_lookup.substr(colon + 1);
                }
                ProjectR::UE::UObject* weapon = r.FindObject(weapon_lookup);
                if (!weapon) weapon = r.FindObjectFast(weapon_lookup);
                ProjectR::UE::GiveItemToController(bot.Controller, bot.WeaponId, 1, 999);
                if (weapon) {
                    r.SetObjectProperty(bot.Controller, "CurrentWeapon", weapon);
                    if (bot.Pawn) r.SetObjectProperty(bot.Pawn, "CurrentWeapon", weapon);
                    std::vector<ProjectR::UE::FunctionArg> w_args;
                    w_args.push_back(ProjectR::UE::FunctionArg::Ptr("Weapon", weapon));
                    w_args.push_back(ProjectR::UE::FunctionArg::Ptr("WeaponDefinition", weapon));
                    r.CallFunction(bot.Controller, "EquipWeapon", w_args);
                    if (bot.Pawn) r.CallFunction(bot.Pawn, "EquipWeapon", w_args);
                }
            }
            // Bosses get larger reflected health/shield pools.
            if (bot.Tier == BotTier::Boss || bot.Tier == BotTier::MiniBoss) {
                UObject* targets[2] = {bot.Pawn, bot.Controller};
                for (UObject* target : targets) {
                    if (!target) continue;
                    r.SetFloatProperty(target, "MaxHealth", bot.MaxHealth);
                    r.SetFloatProperty(target, "Health", bot.Health);
                    r.SetFloatProperty(target, "MaxShield", 1000.0);
                    r.SetFloatProperty(target, "Shield", 1000.0);
                }
            }
        }
    }

    std::lock_guard<std::mutex> lock(Mutex_);
    Bots_.push_back(std::move(bot));
    return Bots_.back().Id;
}

uint32_t BotManager::SpawnBoss(const std::string& boss_id, const FVector& location, int team_index) {
    BotSpawnRequest req;
    req.DefinitionName = boss_id;
    req.Location = location;
    req.TeamIndex = team_index;
    req.Tier = TierForDefinition(boss_id);
    if (req.Tier != BotTier::Boss && req.Tier != BotTier::MiniBoss) req.Tier = BotTier::Boss;
    req.DisplayName = boss_id;
    req.MaxHealth = req.Tier == BotTier::Boss ? 6000.0 : 3000.0;
    return SpawnBot(req);
}

void BotManager::SpawnHuskWave(int count, int power_level, const std::string& type_name) {
    const int n = std::clamp(count, 1, 60);
    const std::string type = type_name.empty() ? "Husk_Default" : type_name;
    for (int i = 0; i < n; ++i) {
        BotSpawnRequest req;
        req.DefinitionName = type;
        req.Tier = TierForDefinition(type);
        if (req.Tier == BotTier::Combat || req.Tier == BotTier::Boss) req.Tier = BotTier::Husk;
        const double angle = (2.0 * 3.14159265358979 * i) / n;
        const double radius = 1600.0 + (i % 5) * 220.0;
        req.Location = FVector(std::cos(angle) * radius, std::sin(angle) * radius, 200.0);
        req.DisplayName = type + "_" + std::to_string(i + 1);
        req.MaxHealth = 60.0 + std::max(1, power_level) * 14.0;
        SpawnBot(req);
    }
}

bool BotManager::KillBot(uint32_t bot_id, ProjectR::UE::UObject* killer_controller) {
    bool was_alive = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& bot : Bots_) {
            if (bot.Id != bot_id) continue;
            was_alive = bot.Alive;
            bot.Alive = false;
            bot.Health = 0.0;
            bot.Firing = false;
            break;
        }
    }
    if (!was_alive) return false;
    OnBotKilled(bot_id, killer_controller);
    return true;
}

void BotManager::OnBotKilled(uint32_t bot_id, ProjectR::UE::UObject* killer_controller) {
    BotState snapshot;
    bool found = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& bot : Bots_) {
            if (bot.Id != bot_id) continue;
            bot.Alive = false;
            bot.Health = 0.0;
            if (bot.Controller) {
                auto& r = ProjectR::UE::ReflectionResolver::Instance();
                std::vector<ProjectR::UE::FunctionArg> args;
                args.push_back(ProjectR::UE::FunctionArg::Int("Damage", 99999));
                r.CallFunction(bot.Controller, "StopFire");
                r.CallFunction(bot.Pawn ? bot.Pawn : bot.Controller, "ForceNetUpdate");
            }
            snapshot = bot;
            found = true;
            break;
        }
    }
    if (!found) return;
    if (killer_controller) {
        for (const auto& drop : snapshot.DropItems) {
            ProjectR::UE::GiveItemToController(killer_controller, drop, 1, 0);
        }
        if (!snapshot.MedallionId.empty()) {
            std::string status;
            status = "ProjectR: boss " + snapshot.DisplayName + " dropped " + snapshot.MedallionId;
            OutputDebugStringA(status.c_str());
        }
    }
}

ProjectR::UE::UObject* BotManager::FindClosestPlayer(const FVector& location, FVector* out_location) const {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* best = nullptr;
    double best_dist = 1e18;
    for (const char* cls_name : {"FortPlayerControllerAthena", "FortPlayerController"}) {
        for (ProjectR::UE::UObject* pc : r.FindObjectsByClass(cls_name, 128)) {
            ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(pc);
            if (!pawn) continue;
            FVector pos{};
            if (!ProjectR::UE::ReadActorLocation(pawn, pos)) continue;
            const double dist = (pos - location).SizeSquared();
            if (dist < best_dist) {
                best_dist = dist;
                best = pawn;
                if (out_location) *out_location = pos;
            }
        }
        if (best) break;
    }
    return best;
}

void BotManager::RunAiThink(BotState& bot, double delta_seconds, ProjectR::UE::UObject* closest_player) {
    (void)delta_seconds;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    const bool engine = bot.Controller != nullptr && r.IsInitialized();
    FVector target = bot.HomeLocation;
    bool has_target = false;
    double target_dist = 1e18;

    if (closest_player) {
        FVector player_loc{};
        if (ProjectR::UE::ReadActorLocation(closest_player, player_loc)) {
            target = player_loc;
            has_target = true;
            target_dist = bot.Location.Distance(target);
        }
    }

    if (has_target) {
        bot.FocalPoint = target;
        if (engine) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Raw("FocusLocation", &target, sizeof(FVector)));
            args.push_back(ProjectR::UE::FunctionArg::Raw("FocalPoint", &target, sizeof(FVector)));
            r.CallFunction(bot.Controller, "SetFocalPoint", args);

            if (target_dist > 250.0) {
                std::vector<ProjectR::UE::FunctionArg> move_args;
                move_args.push_back(ProjectR::UE::FunctionArg::Raw("Dest", &target, sizeof(FVector)));
                move_args.push_back(ProjectR::UE::FunctionArg::Raw("Destination", &target, sizeof(FVector)));
                move_args.push_back(ProjectR::UE::FunctionArg::Raw("GoalLocation", &target, sizeof(FVector)));
                move_args.push_back(ProjectR::UE::FunctionArg::Float("Speed", 480.0));
                r.CallFunction(bot.Controller, "MoveToLocation", move_args);
            }
            if (target_dist < 3500.0) {
                if (!bot.Firing) {
                    std::vector<ProjectR::UE::FunctionArg> fire_args;
                    fire_args.push_back(ProjectR::UE::FunctionArg::Bool("bStartedFire", true));
                    r.CallFunction(bot.Controller, "StartFire", fire_args);
                    r.CallFunction(bot.Controller, "BeginFire", fire_args);
                    bot.Firing = true;
                }
            } else if (bot.Firing) {
                r.CallFunction(bot.Controller, "StopFire");
                bot.Firing = false;
            }
            FVector pos{};
            if (bot.Pawn && ProjectR::UE::ReadActorLocation(bot.Pawn, pos)) bot.Location = pos;
        } else {
            // Headless simulation: advance toward the target.
            const FVector delta = target - bot.Location;
            const double len = delta.Size();
            if (len > 1.0 && len < 1e8) {
                const double speed = std::min(420.0, len);
                bot.Location = bot.Location + delta * (speed / len);
            }
            bot.Firing = target_dist < 3500.0;
        }
        return;
    }

    // Patrol around the home location.
    if (bot.Firing) {
        if (engine) r.CallFunction(bot.Controller, "StopFire");
        bot.Firing = false;
    }
    if (!engine) {
        bot.Location.X += 150.0;
        if (bot.Location.X > bot.HomeLocation.X + 1500.0) bot.Location.X = bot.HomeLocation.X - 1500.0;
    }
}

void BotManager::TickBots(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    const auto tick_start = std::chrono::steady_clock::now();

    // Snapshot player pawns once per tick and bucket them by distance so 100
    // bots do not each scan GObjects or every player.
    struct PlayerSnapshot {
        ProjectR::UE::UObject* Pawn = nullptr;
        FVector Location{};
    };
    std::vector<PlayerSnapshot> players;
    std::unordered_map<uint64_t, std::vector<size_t>> player_buckets;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        for (const char* cls_name : {"FortPlayerControllerAthena", "FortPlayerController"}) {
            const auto controllers = r.FindObjectsByClass(cls_name, 128);
            for (ProjectR::UE::UObject* pc : controllers) {
                ProjectR::UE::UObject* pawn = ProjectR::UE::ControllerPawn(pc);
                if (!pawn) continue;
                FVector loc{};
                if (!ProjectR::UE::ReadActorLocation(pawn, loc)) continue;
                players.push_back({pawn, loc});
            }
            if (!players.empty()) break;
        }
    }
    for (size_t i = 0; i < players.size(); ++i) {
        player_buckets[CellKey(players[i].Location.X, players[i].Location.Y)].push_back(i);
    }
    auto nearest_player = [&](const FVector& from, double* out_dist,
                              ProjectR::UE::UObject** out_pawn) {
        double best = 1e18;
        ProjectR::UE::UObject* closest = nullptr;
        const int64_t cx = static_cast<int64_t>(std::floor(from.X / 8000.0));
        const int64_t cy = static_cast<int64_t>(std::floor(from.Y / 8000.0));
        auto scan = [&](int64_t x, int64_t y) {
            const uint64_t key = (static_cast<uint64_t>(static_cast<uint32_t>(x)) << 32) ^
                                 static_cast<uint64_t>(static_cast<uint32_t>(y));
            auto it = player_buckets.find(key);
            if (it == player_buckets.end()) return;
            for (size_t idx : it->second) {
                const double dist = (players[idx].Location - from).SizeSquared();
                if (dist < best) {
                    best = dist;
                    closest = players[idx].Pawn;
                }
            }
        };
        for (int64_t radius = 0; radius <= 2 && !closest; ++radius) {
            for (int64_t dx = -radius; dx <= radius; ++dx) {
                for (int64_t dy = -radius; dy <= radius; ++dy) {
                    if (radius > 0 && std::max(std::abs(dx), std::abs(dy)) != radius) continue;
                    scan(cx + dx, cy + dy);
                }
            }
        }
        if (!closest) {
            for (const auto& p : players) {
                const double dist = (p.Location - from).SizeSquared();
                if (dist < best) {
                    best = dist;
                    closest = p.Pawn;
                }
            }
        }
        if (out_dist) *out_dist = best;
        if (out_pawn) *out_pawn = closest;
    };

    struct DueBot {
        uint32_t Id = 0;
        double DistanceSquared = 0.0;
        ProjectR::UE::UObject* Closest = nullptr;
    };
    std::vector<DueBot> due;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        due.reserve(Bots_.size());
        for (auto& bot : Bots_) {
            if (!bot.Alive) continue;
            bot.NextThinkIn -= delta_seconds;
            if (bot.NextThinkIn > 0.0) continue;
            DueBot candidate;
            candidate.Id = bot.Id;
            nearest_player(bot.Location, &candidate.DistanceSquared, &candidate.Closest);
            due.push_back(candidate);
        }
    }
    // Nearest bots think first; the 2.0 ms budget defers the rest to the next tick.
    std::sort(due.begin(), due.end(), [](const DueBot& a, const DueBot& b) {
        if (a.DistanceSquared != b.DistanceSquared) return a.DistanceSquared < b.DistanceSquared;
        return a.Id < b.Id;
    });
    uint32_t deferred = 0;
    for (const DueBot& candidate : due) {
        const double elapsed_ms = std::chrono::duration<double, std::milli>(
                                      std::chrono::steady_clock::now() - tick_start)
                                      .count();
        if (elapsed_ms >= AiTickBudgetMs) {
            ++deferred;
            continue;
        }
        BotState bot;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = std::find_if(Bots_.begin(), Bots_.end(),
                                   [&](const BotState& b) { return b.Id == candidate.Id; });
            if (it == Bots_.end() || !it->Alive) continue;
            it->NextThinkIn = 0.4 + (it->Id % 5) * 0.05;
            bot = *it;
        }
        RunAiThink(bot, delta_seconds, candidate.Closest);
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            auto it = std::find_if(Bots_.begin(), Bots_.end(),
                                   [&](const BotState& b) { return b.Id == candidate.Id; });
            if (it == Bots_.end()) continue;
            it->Location = bot.Location;
            it->FocalPoint = bot.FocalPoint;
            it->Firing = bot.Firing;
            it->NextThinkIn = bot.NextThinkIn;
        }
    }
    g_deferred_ai_updates.store(deferred);
    g_last_ai_tick_ms.store(
        std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - tick_start)
            .count());
}

double BotManager::LastAiTickMs() const {
    return g_last_ai_tick_ms.load();
}

uint32_t BotManager::DeferredAiUpdates() const {
    return g_deferred_ai_updates.load();
}

void BotManager::SpawnBotsForMatch() {
    SpawnBotsForMatch({});
}

void BotManager::SpawnBotsForMatch(const std::vector<uint32_t>& player_team_indices) {
    ResetForMatch();
    const uint32_t count = g_configured_bots.load();
    if (count == 0) return;
    std::vector<std::string> defs;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        defs = Definitions_;
    }
    if (defs.empty()) {
        for (const auto& def : kCuratedDefinitions) defs.emplace_back(def.Name);
    }
    const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
    const std::string preferred = Lower(GameModeManager::Instance().CurrentPlaylist());
    const bool big_team = rules.MaxTeams == 2 && rules.TeamSize >= 20;
    int humans_team0 = 0;
    int humans_team1 = 0;
    for (uint32_t team : player_team_indices) {
        if (team == 0) ++humans_team0;
        else if (team == 1) ++humans_team1;
    }
    int bots_team0 = 0;
    int bots_team1 = 0;
    const int target_team0 = std::max(0, rules.TeamSize - humans_team0);
    const int target_team1 = std::max(0, rules.TeamSize - humans_team1);
    const std::string pool_weapon = LootPoolDefaultWeapon(rules);
    for (uint32_t i = 0; i < count; ++i) {
        BotSpawnRequest req;
        req.DefinitionName = defs[i % defs.size()];
        // In Horde Rush / Storm King playlists prefer husk and boss definitions.
        if (preferred.find("horde") != std::string::npos) req.DefinitionName = "Husk_Default";
        if (preferred.find("stormking") != std::string::npos) req.DefinitionName = "Boss_StormKing";
        req.Tier = TierForDefinition(req.DefinitionName);
        if (big_team) {
            const bool fill_team0 =
                bots_team0 < target_team0 &&
                (bots_team0 <= bots_team1 || bots_team1 >= target_team1);
            if (fill_team0) {
                req.TeamIndex = 0;
                ++bots_team0;
            } else {
                req.TeamIndex = 1;
                ++bots_team1;
            }
        } else {
            req.TeamIndex = 100;
        }
        req.WeaponId = pool_weapon;
        req.Location = FVector(static_cast<double>((i % 10) * 1200) - 6000.0,
                               static_cast<double>((i / 10) * 1200) - 6000.0, 2500.0);
        SpawnBot(req);
    }
}

std::vector<BotState> BotManager::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Bots_;
}

} // namespace ProjectR::Server
