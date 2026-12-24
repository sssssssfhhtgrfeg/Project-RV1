#include "bots.h"

#include "gamemodes.h"
#include "mcp_loadout_applier.h"
#include "playlist_registry.h"
#include "replays.h"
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

std::atomic<uint64_t> g_current_match_seed{0x9E3779B97F4A7C15ull};
std::atomic<uint64_t> g_match_counter{0};
uint64_t SplitMix64(uint64_t& state) {
    state += 0x9E3779B97F4A7C15ull;
    uint64_t z = state;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ull;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBull;
    return z ^ (z >> 31);
}

uint64_t MixSeed(uint64_t a, uint64_t b) {
    uint64_t state = a ^ (b + 0x9E3779B97F4A7C15ull + (a << 6) + (a >> 2));
    return SplitMix64(state) ^ SplitMix64(state);
}

uint64_t NewMatchSeed() {
    const uint64_t now = static_cast<uint64_t>(
        std::chrono::steady_clock::now().time_since_epoch().count());
    const uint64_t seq = g_match_counter.fetch_add(1, std::memory_order_relaxed) + 1;
    return MixSeed(now, seq * 0x9E3779B97F4A7C15ull);
}

template <typename T, size_t N>
constexpr size_t ArrayCount(const T (&)[N]) {
    return N;
}

// Curated cross-era cosmetic fallbacks. Used when a mounted build does not
// expose its cosmetic asset objects through GObjects (or in headless tests),
// so all 99 bots always carry complete randomized Loadout data.
const char* const kFallbackOutfits[] = {
    "CID_001_Athena_Commando_F", "CID_002_Athena_Commando_F", "CID_003_Athena_Commando_F",
    "CID_004_Athena_Commando_M", "CID_005_Athena_Commando_M", "CID_006_Athena_Commando_M",
    "CID_007_Athena_Commando_M", "CID_008_Athena_Commando_M", "CID_017_Athena_Commando_M",
    "CID_028_Athena_Commando_F", "CID_029_Athena_Commando_F", "CID_030_Athena_Commando_M",
};
const char* const kFallbackBackBlings[] = {
    "BID_001_BlueSquid", "BID_002_Spider", "BID_003_Cat", "BID_004_BlackKnight",
    "BID_005_DarkBomber", "BID_006_RedKnight", "BID_007_BlackKnight", "BID_008_Tomato",
    "BID_009_Raptor", "BID_010_Panda",
};
const char* const kFallbackPickaxes[] = {
    "Pickaxe_ID_001_Default", "Pickaxe_ID_002_Default", "Pickaxe_ID_003_Default",
    "Pickaxe_ID_004_Default", "Pickaxe_ID_005_Default", "Pickaxe_ID_006_Default",
    "Pickaxe_ID_007_Default", "Pickaxe_ID_008_Default", "Pickaxe_ID_009_Default",
    "Pickaxe_ID_010_Default",
};
const char* const kFallbackGliders[] = {
    "Glider_ID_001_Default", "Glider_ID_002_Default", "Glider_ID_003_Default",
    "Glider_ID_004_Default", "Glider_ID_005_Default", "Glider_ID_006_Default",
    "Glider_ID_007_Default", "Glider_ID_008_Default", "Glider_ID_009_Default",
    "Glider_ID_010_Default",
};
const char* const kFallbackWraps[] = {
    "Wrap_001_Default", "Wrap_002_Default", "Wrap_003_Default", "Wrap_004_Default",
    "Wrap_005_Default", "Wrap_006_Default", "Wrap_007_Default", "Wrap_008_Default",
    "Wrap_009_Default", "Wrap_010_Default",
};
const char* const kFallbackWeapons[] = {
    "WID_Assault_Auto_Athena_Common", "WID_Assault_Auto_Athena_Uncommon",
    "WID_Assault_Auto_Athena_Rare", "WID_Assault_Auto_Athena_Epic",
    "WID_Assault_Auto_Athena_Legendary", "WID_Shotgun_Athena_Rare",
    "WID_SMG_Athena_Uncommon", "WID_Pistol_Athena_Common",
    "WID_Sniper_BoltAction_Scope_Athena_Rare",
};

struct CosmeticCatalog {
    std::vector<std::string> Outfits;
    std::vector<std::string> BackBlings;
    std::vector<std::string> Pickaxes;
    std::vector<std::string> Gliders;
    std::vector<std::string> Wraps;
};

CosmeticCatalog LoadCosmeticCatalog() {
    CosmeticCatalog catalog;
    auto& registry = PlaylistRegistry::Instance();
    catalog.Outfits = registry.AssetsByKind("AthenaCharacter");
    catalog.BackBlings = registry.AssetsByKind("AthenaBackpack");
    catalog.Pickaxes = registry.AssetsByKind("AthenaPickaxe");
    catalog.Gliders = registry.AssetsByKind("AthenaGlider");
    catalog.Wraps = registry.AssetsByKind("AthenaItemWrap");
    return catalog;
}

std::string PickCosmetic(const std::vector<std::string>& live, const char* const* fallback,
                         size_t fallback_count, uint64_t& rng, uint32_t bot_index, uint32_t salt) {
    if (!live.empty()) {
        const size_t idx = (static_cast<size_t>(SplitMix64(rng)) + static_cast<size_t>(bot_index) +
                            static_cast<size_t>(salt)) %
                           live.size();
        return live[idx];
    }
    if (fallback_count == 0) return {};
    const size_t idx = (static_cast<size_t>(SplitMix64(rng)) + static_cast<size_t>(bot_index) +
                        static_cast<size_t>(salt)) %
                       fallback_count;
    return fallback[idx];
}

std::vector<std::string> CandidateWeapons(const PlaylistRules& rules,
                                          const std::vector<std::string>& drops) {
    std::vector<std::string> candidates;
    for (const char* weapon : kFallbackWeapons) candidates.emplace_back(weapon);
    for (const auto& weapon : drops) {
        if (weapon.rfind("WID_", 0) == 0) candidates.push_back(weapon);
    }
    for (const auto& weapon : rules.StartingWeapons) candidates.push_back(weapon);
    std::vector<std::string> allowed;
    for (const auto& weapon : candidates) {
        if (!LootPoolAllowsWeapon(rules, weapon)) continue;
        if (std::find(allowed.begin(), allowed.end(), weapon) == allowed.end()) allowed.push_back(weapon);
    }
    if (allowed.empty()) {
        const std::string fallback = LootPoolDefaultWeapon(rules);
        if (!fallback.empty()) allowed.push_back(fallback);
    }
    if (allowed.empty()) allowed.emplace_back(kFallbackWeapons[0]);
    return allowed;
}

std::string PickRandomWeapon(const PlaylistRules& rules, const std::vector<std::string>& drops,
                             uint64_t& rng, const std::string& avoid) {
    const std::vector<std::string> allowed = CandidateWeapons(rules, drops);
    std::vector<std::string> choices;
    for (const auto& weapon : allowed) {
        if (weapon != avoid) choices.push_back(weapon);
    }
    if (choices.empty()) return allowed.empty() ? std::string() : allowed[0];
    return choices[static_cast<size_t>(SplitMix64(rng) % static_cast<uint64_t>(choices.size()))];
}

void FillMissingCosmetics(BotState& bot, const PlaylistRules& rules, const std::string& explicit_outfit) {
    if (bot.Cosmetics.Seed == 0) {
        bot.Cosmetics.Seed = MixSeed(g_current_match_seed.load(std::memory_order_relaxed),
                                     static_cast<uint64_t>(bot.Id) + 1);
    }
    uint64_t rng = bot.Cosmetics.Seed;
    const bool need_catalog = bot.Cosmetics.OutfitId.empty() || bot.Cosmetics.BackBlingId.empty() ||
                              bot.Cosmetics.PickaxeId.empty() || bot.Cosmetics.GliderId.empty() ||
                              bot.Cosmetics.WrapId.empty();
    CosmeticCatalog catalog;
    if (need_catalog) catalog = LoadCosmeticCatalog();
    if (!explicit_outfit.empty()) bot.Cosmetics.OutfitId = explicit_outfit;
    if (bot.Cosmetics.OutfitId.empty()) {
        bot.Cosmetics.OutfitId = PickCosmetic(catalog.Outfits, kFallbackOutfits,
                                              ArrayCount(kFallbackOutfits), rng, bot.Id, 0);
    }
    if (bot.Cosmetics.BackBlingId.empty()) {
        bot.Cosmetics.BackBlingId = PickCosmetic(catalog.BackBlings, kFallbackBackBlings,
                                                 ArrayCount(kFallbackBackBlings), rng, bot.Id, 1);
    }
    if (bot.Cosmetics.PickaxeId.empty()) {
        bot.Cosmetics.PickaxeId = PickCosmetic(catalog.Pickaxes, kFallbackPickaxes,
                                               ArrayCount(kFallbackPickaxes), rng, bot.Id, 2);
    }
    if (bot.Cosmetics.GliderId.empty()) {
        bot.Cosmetics.GliderId = PickCosmetic(catalog.Gliders, kFallbackGliders,
                                              ArrayCount(kFallbackGliders), rng, bot.Id, 3);
    }
    if (bot.Cosmetics.WrapId.empty()) {
        bot.Cosmetics.WrapId = PickCosmetic(catalog.Wraps, kFallbackWraps,
                                            ArrayCount(kFallbackWraps), rng, bot.Id, 4);
    }
    if (bot.Cosmetics.WeaponId.empty()) {
        uint64_t weapon_rng = MixSeed(bot.Cosmetics.Seed, 0x574541504F4Eull);
        bot.Cosmetics.WeaponId = PickRandomWeapon(rules, bot.DropItems, weapon_rng, "");
    }
    bot.CosmeticId = bot.Cosmetics.OutfitId;
    bot.WeaponId = bot.Cosmetics.WeaponId;
    if (bot.CosmeticRevision == 0) bot.CosmeticRevision = 1;
    if (bot.LoadoutRevision == 0) bot.LoadoutRevision = 1;
    bot.Cosmetics.Revision = bot.CosmeticRevision;
}

UObject* ResolveReflectedObject(const std::string& id) {
    if (id.empty()) return nullptr;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    UObject* obj = r.FindObject(id);
    if (!obj) obj = r.FindObjectFast(id);
    return obj;
}

void ForceBotNetUpdate(const BotState& bot) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    UObject* targets[3] = {bot.Controller, bot.Pawn, bot.PlayerState};
    for (UObject* target : targets) {
        if (!target) continue;
        if (r.HasFunction(target, "ForceNetUpdate")) r.CallFunction(target, "ForceNetUpdate");
        if (r.HasFunction(target, "FlushNetDormancy")) r.CallFunction(target, "FlushNetDormancy");
    }
}

void ApplyRelevancyToBot(const BotState& bot) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    UObject* targets[3] = {bot.Controller, bot.Pawn, bot.PlayerState};
    for (UObject* target : targets) {
        if (!target) continue;
        r.SetBoolProperty(target, "bAlwaysRelevant", true);
        r.SetBoolProperty(target, "bReplicateMovement", true);
        r.SetFloatProperty(target, "NetUpdateFrequency", 30.0);
        r.SetFloatProperty(target, "MinNetUpdateFrequency", 10.0);
        r.SetFloatProperty(target, "NetCullDistanceSquared", 1.0e12);
    }
    ForceBotNetUpdate(bot);
}

bool CallBotReflected(UObject* target, const char* function_name,
                      const std::vector<ProjectR::UE::FunctionArg>& args) {
    if (!target) return false;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized() || !r.HasFunction(target, function_name)) return false;
    return r.CallFunction(target, function_name, args);
}

void ApplyCosmeticSlot(const BotState& bot, const std::string& item_id,
                       const char* const* prop_names, size_t prop_count,
                       const char* const* function_names, size_t function_count, int slot_index) {
    if (item_id.empty()) return;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    using ProjectR::UE::FunctionArg;
    using ProjectR::UE::FString;
    UObject* item = ResolveReflectedObject(item_id);
    UObject* targets[3] = {bot.Controller, bot.Pawn, bot.PlayerState};
    const std::wstring wide = ProjectR::UE::WidenAscii(item_id);
    FString fstr = ProjectR::UE::TempFString(wide);
    std::vector<FunctionArg> args;
    if (item) {
        const char* ptr_names[] = {
            "CosmeticData", "CustomizationData", "BotCustomizationData", "CosmeticItem",
            "CosmeticItemDefinition", "ItemDefinition", "NewItem", "OutfitData", "Outfit",
            "BackBling", "Backpack", "Pickaxe", "Glider", "ItemWrap", "Weapon",
            "WeaponDefinition",
        };
        for (const char* name : ptr_names) args.push_back(FunctionArg::Ptr(name, item));
    }
    args.push_back(FunctionArg::Int("SlotIndex", slot_index));
    args.push_back(FunctionArg::Int("Slot", slot_index));
    args.push_back(FunctionArg::Int("Variant", 0));
    args.push_back(FunctionArg::Bool("bApplyToAllSlots", false));
    args.push_back(FunctionArg::Bool("bEquip", true));
    const char* str_names[] = {
        "CosmeticId", "ItemId", "OutfitId", "BackBlingId", "PickaxeId", "GliderId",
        "WrapId", "ItemWrapId",
    };
    for (const char* name : str_names) args.push_back(FunctionArg::Raw(name, &fstr, sizeof(FString)));
    for (UObject* target : targets) {
        if (!target) continue;
        UObject* target_class = r.GetClass(target);
        for (size_t i = 0; i < prop_count; ++i) {
            const int32_t prop_size = r.GetPropertySize(target_class, prop_names[i]);
            if (item && prop_size == static_cast<int32_t>(sizeof(UObject*))) {
                if (r.SetObjectProperty(target, prop_names[i], item)) continue;
            }
            if (prop_size >= static_cast<int32_t>(sizeof(FString))) {
                r.SetStringProperty(target, prop_names[i], item_id);
            }
        }
        for (size_t i = 0; i < function_count; ++i) {
            CallBotReflected(target, function_names[i], args);
        }
    }
}

void ApplyCosmeticsToBot(BotState& bot) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    const char* const kOutfitProps[] = {
        "CustomizationData", "CharacterData", "Outfit", "OutfitId", "Character", "AthenaCharacter",
    };
    const char* const kBackBlingProps[] = {
        "BackBling", "Backpack", "BackBlingId", "BackpackId", "BackpackData",
    };
    const char* const kPickaxeProps[] = {
        "Pickaxe", "PickaxeId", "HarvestingTool", "HarvestingToolId", "PickaxeData",
    };
    const char* const kGliderProps[] = {"Glider", "GliderId", "GliderData"};
    const char* const kWrapProps[] = {
        "ItemWrap", "Wrap", "ItemWrapId", "WrapId", "ItemWrapData",
    };
    const char* const kOutfitFns[] = {
        "ApplyBotCustomization", "SetCustomizationData", "ApplyBotCosmetic", "SetOutfit",
        "SetCharacter", "SetCosmeticItem", "ApplyCosmetic", "SetCosmeticLockerSlot",
    };
    const char* const kBackBlingFns[] = {
        "SetBackBling", "SetBackpack", "SetCosmeticItem", "ApplyCosmetic", "ApplyBotCosmetic",
        "EquipCosmetic", "SetCosmeticLockerSlot",
    };
    const char* const kPickaxeFns[] = {
        "SetPickaxe", "EquipPickaxe", "SetCosmeticItem", "ApplyCosmetic", "ApplyBotCosmetic",
        "EquipCosmetic", "SetCosmeticLockerSlot",
    };
    const char* const kGliderFns[] = {
        "SetGlider", "EquipGlider", "SetCosmeticItem", "ApplyCosmetic", "ApplyBotCosmetic",
        "EquipCosmetic", "SetCosmeticLockerSlot",
    };
    const char* const kWrapFns[] = {
        "SetItemWrap", "SetWrap", "SetCosmeticItem", "ApplyCosmetic", "ApplyBotCosmetic",
        "EquipCosmetic", "SetCosmeticLockerSlot",
    };
    ApplyCosmeticSlot(bot, bot.Cosmetics.OutfitId, kOutfitProps, ArrayCount(kOutfitProps),
                      kOutfitFns, ArrayCount(kOutfitFns), 0);
    ApplyCosmeticSlot(bot, bot.Cosmetics.BackBlingId, kBackBlingProps, ArrayCount(kBackBlingProps),
                      kBackBlingFns, ArrayCount(kBackBlingFns), 1);
    ApplyCosmeticSlot(bot, bot.Cosmetics.PickaxeId, kPickaxeProps, ArrayCount(kPickaxeProps),
                      kPickaxeFns, ArrayCount(kPickaxeFns), 2);
    ApplyCosmeticSlot(bot, bot.Cosmetics.GliderId, kGliderProps, ArrayCount(kGliderProps),
                      kGliderFns, ArrayCount(kGliderFns), 3);
    ApplyCosmeticSlot(bot, bot.Cosmetics.WrapId, kWrapProps, ArrayCount(kWrapProps),
                      kWrapFns, ArrayCount(kWrapFns), 4);
    // Route bot cosmetic/backport loadouts through McpLoadoutApplier so only
    // templates verified for the active chapter build are applied (legacy
    // builds never crash on unsupported backport assets).
    {
        McpLoadout loadout;
        loadout.AccountId = "Bot_" + std::to_string(bot.Id);
        loadout.CharacterId = bot.Cosmetics.OutfitId;
        loadout.BackpackId = bot.Cosmetics.BackBlingId;
        loadout.PickaxeId = bot.Cosmetics.PickaxeId;
        loadout.GliderId = bot.Cosmetics.GliderId;
        loadout.WrapId = bot.Cosmetics.WrapId;
        loadout.Source = "bot_replication";
        loadout.TemplateIds = {bot.Cosmetics.OutfitId, bot.Cosmetics.BackBlingId,
                               bot.Cosmetics.PickaxeId, bot.Cosmetics.GliderId,
                               bot.Cosmetics.WrapId};
        McpLoadoutApplier::Instance().ApplyLoadoutToPlayer(nullptr, loadout, nullptr);
    }
    ForceBotNetUpdate(bot);
}

void ApplyLoadoutToBot(BotState& bot, const std::string& weapon_id) {
    if (weapon_id.empty()) return;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    using ProjectR::UE::FunctionArg;
    using ProjectR::UE::FString;
    if (bot.Controller) ProjectR::UE::GiveItemToController(bot.Controller, weapon_id, 1, 999);
    std::string lookup = weapon_id;
    const size_t colon = lookup.find(':');
    if (colon != std::string::npos && lookup.find('/') == std::string::npos) {
        lookup = lookup.substr(colon + 1);
    }
    UObject* weapon = ResolveReflectedObject(weapon_id);
    if (!weapon) weapon = ResolveReflectedObject(lookup);
    const std::wstring wide = ProjectR::UE::WidenAscii(weapon_id);
    FString fstr = ProjectR::UE::TempFString(wide);
    std::vector<FunctionArg> args;
    if (weapon) {
        const char* ptr_names[] = {
            "Weapon", "WeaponDefinition", "CurrentWeapon", "ItemDefinition", "Item", "EquippedWeapon",
        };
        for (const char* name : ptr_names) args.push_back(FunctionArg::Ptr(name, weapon));
    }
    args.push_back(FunctionArg::Raw("WeaponId", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("ItemId", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("WeaponPath", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Int("Quantity", 1));
    args.push_back(FunctionArg::Bool("bEquip", true));
    args.push_back(FunctionArg::Bool("bAutoEquip", true));
    UObject* targets[3] = {bot.Controller, bot.Pawn, bot.PlayerState};
    const char* prop_names[] = {"CurrentWeapon", "EquippedWeapon", "Weapon", "WeaponDefinition"};
    const char* function_names[] = {
        "EquipWeapon", "SetCurrentWeapon", "SwitchWeapon", "ServerEquipWeapon",
        "SetEquippedWeapon", "EquipItem", "SetWeapon",
    };
    for (UObject* target : targets) {
        if (!target) continue;
        UObject* target_class = r.GetClass(target);
        for (const char* prop : prop_names) {
            const int32_t prop_size = r.GetPropertySize(target_class, prop);
            if (weapon && prop_size == static_cast<int32_t>(sizeof(UObject*))) {
                r.SetObjectProperty(target, prop, weapon);
            } else if (prop_size >= static_cast<int32_t>(sizeof(FString))) {
                r.SetStringProperty(target, prop, weapon_id);
            }
        }
        for (const char* fn : function_names) CallBotReflected(target, fn, args);
    }
    ForceBotNetUpdate(bot);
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
    bot.Cosmetics = request.Cosmetics;
    if (!request.CosmeticId.empty()) bot.Cosmetics.OutfitId = request.CosmeticId;
    if (!request.WeaponId.empty()) bot.Cosmetics.WeaponId = request.WeaponId;
    bot.CosmeticRevision = 1;
    bot.LoadoutRevision = 1;
    bot.AlwaysRelevant = true;
    bot.NextLoadoutSwitchIn =
        15.0 + static_cast<double>(
                   MixSeed(g_current_match_seed.load(std::memory_order_relaxed), static_cast<uint64_t>(bot.Id)) % 25);
    const PlaylistRules active_rules = GameModeManager::Instance().CurrentRules();
    bot.DropItems = FilterLootDrops(active_rules, DropsForBot(bot.Definition, bot.Tier));
    FillMissingCosmetics(bot, active_rules, request.CosmeticId);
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
            // Acquire or spawn the FortPlayerStateAthena that carries replicated
            // cosmetics for every bot (including all 99 Late Game bots).
            ProjectR::UE::UObject* player_state = nullptr;
            for (const char* state_prop : {"PlayerState", "MyPlayerState"}) {
                if (r.GetObjectProperty(bot.Controller, state_prop, player_state) && player_state) break;
            }
            if (!player_state) {
                ProjectR::UE::UObject* state_cls = FindClassCached("FortPlayerStateAthena");
                if (!state_cls) state_cls = FindClassCached("FortPlayerState");
                if (state_cls && world) {
                    player_state = ProjectR::UE::SpawnActorThroughWorld(world, state_cls, bot.Location, FRotator{});
                }
                if (player_state) {
                    r.SetObjectProperty(bot.Controller, "PlayerState", player_state);
                    r.SetObjectProperty(bot.Controller, "MyPlayerState", player_state);
                    if (bot.Pawn) r.SetObjectProperty(bot.Pawn, "PlayerState", player_state);
                }
            }
            bot.PlayerState = player_state;
            if (player_state) {
                r.SetIntProperty(player_state, "TeamIndex", bot.TeamIndex);
                r.SetIntProperty(player_state, "SquadId", bot.TeamIndex);
                r.SetBoolProperty(player_state, "bIsABot", true);
                r.SetBoolProperty(player_state, "bAlwaysRelevant", true);
                ProjectR::UE::HydratePlayerDisplayName(player_state, bot.DisplayName);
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
                if (player_state) r.SetObjectProperty(player_state, "BotCustomizationData", def);
            }
            // Randomised per-match outfit, back bling, pickaxe, glider and wrap.
            ApplyCosmeticsToBot(bot);
            // Starting weapon/loadout replicated to controller, pawn and PlayerState.
            ApplyLoadoutToBot(bot, bot.WeaponId);
            // Bosses get larger reflected health/shield pools.
            if (bot.Tier == BotTier::Boss || bot.Tier == BotTier::MiniBoss) {
                UObject* targets[3] = {bot.Pawn, bot.Controller, bot.PlayerState};
                for (UObject* target : targets) {
                    if (!target) continue;
                    r.SetFloatProperty(target, "MaxHealth", bot.MaxHealth);
                    r.SetFloatProperty(target, "Health", bot.Health);
                    r.SetFloatProperty(target, "MaxShield", 1000.0);
                    r.SetFloatProperty(target, "Shield", 1000.0);
                }
            }
            ApplyRelevancyToBot(bot);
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
    uint32_t killer_bot_id = 0;
    std::string killer_display;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (killer_controller) {
            for (const auto& candidate : Bots_) {
                if (candidate.Controller == killer_controller) {
                    killer_bot_id = candidate.Id;
                    killer_display = candidate.DisplayName;
                    break;
                }
            }
        }
        for (auto& bot : Bots_) {
            if (bot.Id != bot_id) continue;
            bot.Alive = false;
            bot.Health = 0.0;
            bot.Firing = false;
            bot.AlwaysRelevant = true;
            snapshot = bot;
            found = true;
            break;
        }
    }
    if (!found) return;
    const bool killer_is_bot = killer_bot_id != 0;
    std::string killer_label = "Environment";
    if (killer_controller) {
        if (killer_is_bot) {
            killer_label = killer_display;
        } else {
            killer_label = ProjectR::UE::ControllerAccountId(killer_controller);
            if (killer_label.empty()) killer_label = "Player";
        }
    }
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        if (snapshot.Controller) r.CallFunction(snapshot.Controller, "StopFire");
        ApplyRelevancyToBot(snapshot);
    }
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
    std::string killer_weapon = snapshot.WeaponId;
    if (killer_is_bot) {
        BotState killer_snapshot;
        bool have_killer = false;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            for (const auto& bot : Bots_) {
                if (bot.Id == killer_bot_id) {
                    killer_snapshot = bot;
                    have_killer = true;
                    break;
                }
            }
        }
        if (have_killer && killer_snapshot.Alive) {
            if (!killer_snapshot.Cosmetics.WeaponId.empty()) {
                killer_weapon = killer_snapshot.Cosmetics.WeaponId;
            }
            const PlaylistRules rules = GameModeManager::Instance().CurrentRules();
            uint64_t rng = MixSeed(
                g_current_match_seed.load(std::memory_order_relaxed) ^
                    static_cast<uint64_t>(killer_bot_id),
                killer_snapshot.LoadoutRevision + 0x4B494C4Cull);
            const std::string next_weapon =
                PickRandomWeapon(rules, killer_snapshot.DropItems, rng, killer_snapshot.Cosmetics.WeaponId);
            if (!next_weapon.empty() && next_weapon != killer_snapshot.Cosmetics.WeaponId) {
                SetBotWeapon(killer_bot_id, next_weapon);
            }
        }
    }
    NotifyReplayElimination(killer_label, snapshot.DisplayName, killer_weapon, true,
                            static_cast<int>(bot_id), killer_is_bot);
}

bool BotManager::SetBotWeapon(uint32_t bot_id, const std::string& weapon_id) {
    if (weapon_id.empty()) return false;
    BotState snapshot;
    bool found = false;
    bool changed = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        for (auto& bot : Bots_) {
            if (bot.Id != bot_id) continue;
            found = true;
            if (bot.Cosmetics.WeaponId != weapon_id || bot.WeaponId != weapon_id) {
                bot.Cosmetics.WeaponId = weapon_id;
                bot.WeaponId = weapon_id;
                ++bot.LoadoutRevision;
                bot.Cosmetics.Revision = std::max(bot.Cosmetics.Revision, bot.LoadoutRevision);
                uint64_t timer_rng = static_cast<uint64_t>(bot.Id);
                bot.NextLoadoutSwitchIn = 15.0 + static_cast<double>(SplitMix64(timer_rng) % 21);
                changed = true;
            }
            snapshot = bot;
            break;
        }
    }
    if (!found) return false;
    if (!changed) return true;
    ApplyLoadoutToBot(snapshot, weapon_id);
    NotifyReplayLoadoutChange(static_cast<int>(bot_id), snapshot.DisplayName, weapon_id);
    return true;
}

bool BotManager::SetBotLoadout(uint32_t bot_id, const std::string& weapon_id) {
    return SetBotWeapon(bot_id, weapon_id);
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
    struct SwitchRequest {
        uint32_t Id = 0;
        std::string Weapon;
    };
    std::vector<DueBot> due;
    std::vector<SwitchRequest> switches;
    const PlaylistRules active_rules = GameModeManager::Instance().CurrentRules();
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        due.reserve(Bots_.size());
        for (auto& bot : Bots_) {
            if (!bot.Alive) continue;
            bot.NextThinkIn -= delta_seconds;
            bot.NextLoadoutSwitchIn -= delta_seconds;
            if (bot.NextLoadoutSwitchIn <= 0.0) {
                uint64_t weapon_rng = MixSeed(
                    g_current_match_seed.load(std::memory_order_relaxed) ^
                        static_cast<uint64_t>(bot.Id),
                    bot.LoadoutRevision + 0x53574954ull);
                const std::string next_weapon =
                    PickRandomWeapon(active_rules, bot.DropItems, weapon_rng, bot.Cosmetics.WeaponId);
                if (!next_weapon.empty() && next_weapon != bot.Cosmetics.WeaponId) {
                    switches.push_back({bot.Id, next_weapon});
                }
                uint64_t timer_rng =
                    static_cast<uint64_t>(bot.Id) + bot.LoadoutRevision * 0x9E3779B9ull;
                bot.NextLoadoutSwitchIn = 12.0 + static_cast<double>(SplitMix64(timer_rng) % 25);
            }
            if (bot.NextThinkIn > 0.0) continue;
            DueBot candidate;
            candidate.Id = bot.Id;
            nearest_player(bot.Location, &candidate.DistanceSquared, &candidate.Closest);
            due.push_back(candidate);
        }
    }
    // Apply due mid-match weapon/loadout swaps outside the bot mutex so the
    // reflection apply and replay notification cannot deadlock AI ticks.
    for (const SwitchRequest& sw : switches) SetBotWeapon(sw.Id, sw.Weapon);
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
    const CosmeticCatalog catalog = LoadCosmeticCatalog();
    const uint64_t match_seed = NewMatchSeed();
    g_current_match_seed.store(match_seed, std::memory_order_relaxed);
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
        BotCosmetics cosmetics;
        cosmetics.Seed = MixSeed(match_seed, static_cast<uint64_t>(i) + 0xC0FFEEull);
        cosmetics.Revision = 1;
        uint64_t pick_rng = cosmetics.Seed;
        cosmetics.OutfitId = PickCosmetic(catalog.Outfits, kFallbackOutfits,
                                          ArrayCount(kFallbackOutfits), pick_rng, i, 0);
        cosmetics.BackBlingId = PickCosmetic(catalog.BackBlings, kFallbackBackBlings,
                                             ArrayCount(kFallbackBackBlings), pick_rng, i, 1);
        cosmetics.PickaxeId = PickCosmetic(catalog.Pickaxes, kFallbackPickaxes,
                                           ArrayCount(kFallbackPickaxes), pick_rng, i, 2);
        cosmetics.GliderId = PickCosmetic(catalog.Gliders, kFallbackGliders,
                                          ArrayCount(kFallbackGliders), pick_rng, i, 3);
        cosmetics.WrapId = PickCosmetic(catalog.Wraps, kFallbackWraps,
                                        ArrayCount(kFallbackWraps), pick_rng, i, 4);
        req.Cosmetics = cosmetics;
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
