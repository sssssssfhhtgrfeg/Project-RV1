#include "sandbox.h"

#include "auto_update_manifest.h"
#include "bots.h"
#include "gamemodes.h"
#include "gameplay_modern.h"
#include "npcs.h"
#include "playlist_registry.h"
#include "ue_helpers.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <unordered_set>

namespace ProjectR::Server {

namespace {

using ProjectR::UE::FString;
using ProjectR::UE::FVector;
using ProjectR::UE::FunctionArg;
using ProjectR::UE::PropertyInfo;
using ProjectR::UE::ReflectionResolver;
using ProjectR::UE::UObject;

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string Trim(std::string s) {
    size_t start = 0;
    while (start < s.size() && std::isspace(static_cast<unsigned char>(s[start]))) ++start;
    size_t end = s.size();
    while (end > start && std::isspace(static_cast<unsigned char>(s[end - 1]))) --end;
    return s.substr(start, end - start);
}

bool StartsWith(const std::string& s, const char* prefix) {
    const size_t n = std::strlen(prefix);
    return s.size() >= n && s.compare(0, n, prefix) == 0;
}

bool EndsWith(const std::string& s, const char* suffix) {
    const size_t n = std::strlen(suffix);
    return s.size() >= n && s.compare(s.size() - n, n, suffix) == 0;
}

bool Contains(const std::string& s, const char* needle) {
    return s.find(needle) != std::string::npos;
}

std::string StripDefaultPrefix(std::string name) {
    if (StartsWith(name, "Default__")) name.erase(0, 9);
    return name;
}

bool ParseDoubleStrict(const std::string& text, double& out) {
    const std::string t = Trim(text);
    if (t.empty()) return false;
    char* end = nullptr;
    const double value = std::strtod(t.c_str(), &end);
    if (end == t.c_str()) return false;
    while (end && *end && std::isspace(static_cast<unsigned char>(*end))) ++end;
    if (!end || *end != '\0') return false;
    if (!std::isfinite(value)) return false;
    out = value;
    return true;
}

bool ParseIntStrict(const std::string& text, int& out) {
    double value = 0.0;
    if (!ParseDoubleStrict(text, value)) return false;
    if (value < -1000000.0 || value > 1000000.0) return false;
    out = static_cast<int>(std::llround(value));
    return std::fabs(value - static_cast<double>(out)) < 0.0001;
}

std::vector<std::string> SplitTokens(const std::string& text) {
    std::vector<std::string> out;
    size_t i = 0;
    while (i < text.size()) {
        while (i < text.size() && std::isspace(static_cast<unsigned char>(text[i]))) ++i;
        if (i >= text.size()) break;
        if (text[i] == '"' || text[i] == '\'') {
            const char quote = text[i++];
            std::string token;
            while (i < text.size() && text[i] != quote) token.push_back(text[i++]);
            if (i < text.size()) ++i;
            out.push_back(token);
        } else {
            const size_t start = i;
            while (i < text.size() && !std::isspace(static_cast<unsigned char>(text[i]))) ++i;
            out.push_back(text.substr(start, i - start));
        }
    }
    return out;
}

std::string TakeFirstToken(const std::string& text, std::string& rest) {
    const std::string trimmed = Trim(text);
    if (trimmed.empty()) {
        rest.clear();
        return "";
    }
    if (trimmed[0] == '"' || trimmed[0] == '\'') {
        const char quote = trimmed[0];
        const size_t close = trimmed.find(quote, 1);
        if (close != std::string::npos) {
            rest = Trim(trimmed.substr(close + 1));
            return trimmed.substr(1, close - 1);
        }
    }
    size_t pos = 0;
    while (pos < trimmed.size() && !std::isspace(static_cast<unsigned char>(trimmed[pos]))) ++pos;
    rest = Trim(trimmed.substr(pos));
    return trimmed.substr(0, pos);
}

std::string StripTemplatePrefix(const std::string& ref) {
    const size_t colon = ref.find(':');
    if (colon != std::string::npos && colon + 1 < ref.size() && ref.find('/') == std::string::npos) {
        return ref.substr(colon + 1);
    }
    return ref;
}

bool MatchesQuery(const AutoAsset& asset, const std::string& query) {
    const std::string q = Lower(Trim(query));
    if (q.empty()) return true;
    const std::string id = Lower(asset.Id);
    const std::string name = Lower(asset.Name);
    const std::string kind = Lower(asset.Kind);
    const std::string tmpl = Lower(asset.TemplateId);
    const std::string path = Lower(asset.Path);
    if (id == q || name == q || tmpl == q || path == q) return true;
    if (!tmpl.empty() && tmpl.size() > q.size() + 1 &&
        tmpl.compare(tmpl.size() - q.size(), q.size(), q) == 0) {
        return true;
    }
    return id.find(q) != std::string::npos || name.find(q) != std::string::npos ||
           tmpl.find(q) != std::string::npos || path.find(q) != std::string::npos ||
           kind.find(q) != std::string::npos;
}

bool FindInAssetList(const std::vector<AutoAsset>& assets, const std::string& query, AutoAsset& out) {
    const std::string q = Lower(Trim(query));
    if (q.empty()) return false;
    for (const AutoAsset& asset : assets) {
        if (Lower(asset.Id) == q || Lower(asset.Name) == q || Lower(asset.TemplateId) == q ||
            Lower(asset.Path) == q) {
            out = asset;
            return true;
        }
    }
    for (const AutoAsset& asset : assets) {
        if (MatchesQuery(asset, query)) {
            out = asset;
            return true;
        }
    }
    return false;
}

std::string EngineRefForAsset(const AutoAsset& asset) {
    if (!asset.Path.empty() && asset.Path.find('.') != std::string::npos) return asset.Path;
    if (!asset.Name.empty()) return asset.Name;
    return asset.Id;
}

// ---------------------------------------------------------------------------
// Bounded GUObjectArray asset scan cache
// ---------------------------------------------------------------------------

struct ScanCache {
    std::mutex Mutex;
    bool Valid = false;
    std::chrono::steady_clock::time_point BuiltAt{};
    std::array<std::vector<AutoAsset>, kAutoAssetCategoryCount> Categories;
    std::unordered_map<std::string, UObject*> ObjectByName;
};

ScanCache& GetScanCache() {
    static ScanCache cache;
    return cache;
}

void AddCachedAsset(std::array<std::vector<AutoAsset>, kAutoAssetCategoryCount>& categories,
                    AutoAssetCategory category, UObject* obj, const std::string& cls,
                    const std::string& display, const std::string& path, size_t limit) {
    (void)obj;
    auto& list = categories[static_cast<size_t>(category)];
    if (list.size() >= limit) return;
    AutoAsset asset;
    asset.Id = display;
    asset.Name = display;
    asset.Kind = cls;
    asset.Path = path;
    asset.Source = "reflection";
    list.push_back(std::move(asset));
}

bool IsBossName(const std::string& lower_name) {
    return Contains(lower_name, "boss") || Contains(lower_name, "stormking") ||
           Contains(lower_name, "midas") || Contains(lower_name, "brutus") ||
           Contains(lower_name, "skye") || Contains(lower_name, "meowscles") ||
           Contains(lower_name, "deadpool") || Contains(lower_name, "wolverine") ||
           Contains(lower_name, "ironman") || Contains(lower_name, "valeria") ||
           Contains(lower_name, "highcard") || Contains(lower_name, "thorne") ||
           Contains(lower_name, "kado") || Contains(lower_name, "zeus") ||
           Contains(lower_name, "hades") || Contains(lower_name, "megalodon") ||
           Contains(lower_name, "shogun") || Contains(lower_name, "xenomorph") ||
           Contains(lower_name, "iceking");
}

bool BuildScanCacheIfNeeded() {
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return false;
    auto& cache = GetScanCache();
    {
        std::lock_guard<std::mutex> lock(cache.Mutex);
        const auto now = std::chrono::steady_clock::now();
        if (cache.Valid && std::chrono::duration_cast<std::chrono::seconds>(now - cache.BuiltAt).count() < 30) {
            return true;
        }
    }

    std::array<std::vector<AutoAsset>, kAutoAssetCategoryCount> categories;
    std::unordered_map<std::string, UObject*> objects;
    std::unordered_map<std::string, std::unordered_set<std::string>> seenByCategory;
    int visited = 0;
    r.ForEachObject([&](UObject* obj, const std::string& class_name) {
        if (!obj || ++visited > 500000) return;
        const std::string raw_name = r.GetObjectName(obj);
        if (raw_name.empty()) return;
        const std::string display = StripDefaultPrefix(raw_name);
        if (display.empty()) return;
        const std::string cls = Lower(class_name);
        const std::string name = Lower(display);
        if (cls == "class" || cls == "function" || cls == "package") return;

        auto add = [&](AutoAssetCategory category, size_t limit) {
            const size_t idx = static_cast<size_t>(category);
            if (categories[idx].size() >= limit) return;
            auto& seen = seenByCategory[std::to_string(idx)];
            if (!seen.insert(name).second) return;
            const std::string path = r.GetObjectPath(obj);
            AddCachedAsset(categories, category, obj, class_name, display, path, limit);
            objects.emplace(name, obj);
            if (!path.empty()) objects.emplace(Lower(path), obj);
        };

        const bool is_customization = Contains(cls, "aibotcustomization") ||
                                      Contains(cls, "botcustomizationdata");
        if (is_customization) {
            if (IsBossName(name)) add(AutoAssetCategory::Bosses, 1500);
            else add(AutoAssetCategory::Bots, 2500);
            return;
        }
        if (StartsWith(name, "boss_") || Contains(name, "boss_")) {
            add(AutoAssetCategory::Bosses, 1500);
        }
        if (Contains(cls, "weaponitemdefinition") || Contains(cls, "weaponrangeditemdefinition") ||
            Contains(cls, "weaponmeleeitemdefinition") ||
            (Contains(cls, "worlditemdefinition") &&
             (StartsWith(name, "wid_") || StartsWith(name, "athena_")))) {
            add(AutoAssetCategory::Weapons, 5000);
            return;
        }
        if (StartsWith(name, "wid_") && Contains(cls, "itemdefinition")) {
            add(AutoAssetCategory::Weapons, 5000);
            return;
        }
        if (Contains(cls, "vehicle") &&
            (Contains(name, "vehicle") || Contains(name, "rebootvan") || Contains(name, "spawnmachine"))) {
            add(AutoAssetCategory::Vehicles, 1500);
            return;
        }
        if (Contains(cls, "sidekick") || Contains(cls, "petstimuli") || Contains(name, "sidekick_") ||
            Contains(cls, "companion")) {
            add(AutoAssetCategory::Sidekicks, 1500);
            return;
        }
        if (Contains(cls, "gameplayability") &&
            (StartsWith(name, "athena_") || Contains(name, "wingsuit") || Contains(name, "selfrevive") ||
             Contains(name, "glide") || Contains(name, "reboot"))) {
            add(AutoAssetCategory::Abilities, 2000);
            return;
        }
        if (Contains(cls, "athenacharacter") || Contains(cls, "athenabackpack") ||
            Contains(cls, "athenapickaxe") || Contains(cls, "athenadance") ||
            Contains(cls, "athenaitemwrap") || Contains(cls, "athenaglider") ||
            Contains(cls, "athenaskydivecontrail") || Contains(cls, "cosmetic") ||
            Contains(cls, "sparkssong") || StartsWith(name, "cid_") || StartsWith(name, "bid_") ||
            StartsWith(name, "pickaxe_") || StartsWith(name, "eid_") || StartsWith(name, "wrap_") ||
            StartsWith(name, "glider_") || StartsWith(name, "contrail_") || StartsWith(name, "shoes_") ||
            StartsWith(name, "sparkssong_") || StartsWith(name, "companion_")) {
            add(AutoAssetCategory::Cosmetics, 8000);
            return;
        }
        if (Contains(cls, "seasonitemdefinition") || Contains(cls, "battlepass") ||
            Contains(cls, "seasonpass") || StartsWith(name, "season_")) {
            add(AutoAssetCategory::Passes, 1500);
            return;
        }
        if (Contains(cls, "fortcatalogoffer") || Contains(cls, "fortmtxofferdata") ||
            Contains(cls, "catalogoffer") || Contains(name, "catalogoffer") ||
            Contains(name, "storefront")) {
            add(AutoAssetCategory::Storefront, 1500);
            return;
        }
    });

    for (auto& list : categories) {
        std::sort(list.begin(), list.end(), [](const AutoAsset& a, const AutoAsset& b) {
            return Lower(a.Name) < Lower(b.Name);
        });
    }

    {
        std::lock_guard<std::mutex> lock(cache.Mutex);
        cache.Categories = std::move(categories);
        cache.ObjectByName = std::move(objects);
        cache.BuiltAt = std::chrono::steady_clock::now();
        cache.Valid = true;
    }
    return true;
}

std::vector<AutoAsset> ScannedAssets(AutoAssetCategory category) {
    if (!BuildScanCacheIfNeeded()) return {};
    auto& cache = GetScanCache();
    std::lock_guard<std::mutex> lock(cache.Mutex);
    return cache.Categories[static_cast<size_t>(category)];
}

UObject* ScannedObjectForQuery(AutoAssetCategory category, const std::string& query,
                               AutoAsset* out_asset = nullptr) {
    if (!BuildScanCacheIfNeeded()) return nullptr;
    auto& cache = GetScanCache();
    std::lock_guard<std::mutex> lock(cache.Mutex);
    const std::vector<AutoAsset>& assets = cache.Categories[static_cast<size_t>(category)];
    AutoAsset hit;
    if (!FindInAssetList(assets, query, hit)) {
        const std::string q = Lower(Trim(StripTemplatePrefix(query)));
        if (q.empty()) return nullptr;
        for (const AutoAsset& asset : assets) {
            if (MatchesQuery(asset, q)) {
                hit = asset;
                break;
            }
        }
    }
    if (hit.Name.empty()) return nullptr;
    if (out_asset) *out_asset = hit;
    auto it = cache.ObjectByName.find(Lower(hit.Name));
    if (it != cache.ObjectByName.end()) return it->second;
    return nullptr;
}

UObject* LookupScannedObjectAny(const std::string& query, AutoAsset* out_asset = nullptr,
                                AutoAssetCategory* out_category = nullptr) {
    if (query.empty()) return nullptr;
    const std::vector<AutoAssetCategory> order = {
        AutoAssetCategory::Weapons, AutoAssetCategory::Bots, AutoAssetCategory::Bosses,
        AutoAssetCategory::Vehicles, AutoAssetCategory::Sidekicks, AutoAssetCategory::Abilities,
        AutoAssetCategory::Cosmetics,
    };
    for (AutoAssetCategory category : order) {
        AutoAsset hit;
        if (UObject* obj = ScannedObjectForQuery(category, query, &hit)) {
            if (out_asset) *out_asset = hit;
            if (out_category) *out_category = category;
            return obj;
        }
    }
    return nullptr;
}

std::string DeriveTemplateId(const std::string& name, const std::string& kind, const UObject* def) {
    std::string class_name = kind;
    if (def) {
        auto& r = ReflectionResolver::Instance();
        const std::string from_engine = r.GetClassName(def);
        if (!from_engine.empty()) class_name = from_engine;
    }
    const std::string lower = Lower(class_name);
    if (Contains(lower, "character")) return "AthenaCharacter:" + name;
    if (Contains(lower, "backpack")) return "AthenaBackpack:" + name;
    if (Contains(lower, "pickaxe")) return "AthenaPickaxe:" + name;
    if (Contains(lower, "dance") || Contains(lower, "emote")) return "AthenaDance:" + name;
    if (Contains(lower, "itemwrap") || Contains(lower, "wrap")) return "AthenaItemWrap:" + name;
    if (Contains(lower, "glider")) return "AthenaGlider:" + name;
    if (Contains(lower, "contrail")) return "AthenaSkyDiveContrail:" + name;
    if (Contains(lower, "shoes")) return "CosmeticShoes:" + name;
    if (Contains(lower, "sparkssong")) return "SparksSong:" + name;
    if (Contains(lower, "companion") || Contains(lower, "sidekick")) return "CosmeticCompanion:" + name;
    if (StartsWith(name, "WID_") || Contains(lower, "weapon") || StartsWith(name, "Athena_")) {
        return "AthenaWeapon:" + name;
    }
    std::string derived = class_name;
    if (!derived.empty() && (derived[0] == 'U' || derived[0] == 'A')) derived.erase(0, 1);
    if (EndsWith(derived, "ItemDefinition")) derived.resize(derived.size() - std::strlen("ItemDefinition"));
    else if (EndsWith(derived, "Definition")) derived.resize(derived.size() - std::strlen("Definition"));
    if (derived.empty()) derived = "AthenaWeapon";
    return derived + ":" + name;
}

// ---------------------------------------------------------------------------
// Reflection helpers
// ---------------------------------------------------------------------------

UObject* FindLocalPlayerController(const ReflectionResolver& r) {
    if (!r.IsInitialized()) return nullptr;
    std::vector<UObject*> controllers = r.FindObjectsByClass("FortPlayerControllerAthena", 64);
    if (controllers.empty()) controllers = r.FindObjectsByClass("FortPlayerController", 64);
    UObject* fallback = nullptr;
    for (UObject* controller : controllers) {
        if (!controller) continue;
        if (!fallback) fallback = controller;
        if (ProjectR::UE::ControllerPawn(controller)) return controller;
    }
    return fallback;
}

FVector ReadPawnLocationOr(const UObject* pawn, const FVector& fallback = FVector(0.0, 0.0, 3000.0)) {
    if (!pawn) return fallback;
    FVector location{};
    if (ProjectR::UE::ReadActorLocation(pawn, location)) return location;
    return fallback;
}

bool CallVectorReturn(const UObject* obj, const char* function_name, FVector& out) {
    if (!obj || !obj->ClassPrivate) return false;
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return false;
    UObject* fn = r.FindFunction(obj->ClassPrivate, function_name);
    if (!fn) return false;
    std::vector<PropertyInfo> params;
    int32_t buffer_size = 0;
    r.ResolveFunctionParams(fn, params, buffer_size, nullptr);
    for (const PropertyInfo& p : params) {
        if (p.Name != "ReturnValue") continue;
        std::vector<uint8_t> buffer(static_cast<size_t>(std::max<int32_t>(buffer_size, 64)), 0);
        if (!r.CallFunctionOn(const_cast<UObject*>(obj), fn, {}, &buffer)) return false;
        if (static_cast<size_t>(p.Offset) + 24 <= buffer.size() && p.Size >= 24) {
            FVector v{};
            std::memcpy(&v, buffer.data() + p.Offset, sizeof(FVector));
            out = v;
            return true;
        }
        if (static_cast<size_t>(p.Offset) + 12 <= buffer.size() && p.Size >= 12) {
            float xyz[3]{};
            std::memcpy(xyz, buffer.data() + p.Offset, sizeof(xyz));
            out = FVector(xyz[0], xyz[1], xyz[2]);
            return true;
        }
    }
    return false;
}

FVector PlayerForwardVector(const UObject* controller, const UObject* pawn) {
    FVector forward{};
    if (CallVectorReturn(pawn, "GetActorForwardVector", forward) && forward.SizeSquared() > 0.001) {
        return forward * (1.0 / forward.Size());
    }
    if (CallVectorReturn(controller, "GetActorForwardVector", forward) && forward.SizeSquared() > 0.001) {
        return forward * (1.0 / forward.Size());
    }
    return FVector(1.0, 0.0, 0.0);
}

FVector CrosshairLocation(const UObject* controller, const UObject* pawn, double distance) {
    const FVector origin = ReadPawnLocationOr(pawn);
    const FVector forward = PlayerForwardVector(controller, pawn);
    return origin + forward * distance + FVector(0.0, 0.0, 40.0);
}

UObject* FindObjectLoose(const std::string& reference) {
    if (reference.empty()) return nullptr;
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    const std::string cleaned = Trim(reference);
    const std::string bare = StripTemplatePrefix(cleaned);
    std::vector<std::string> candidates;
    auto push = [&candidates](const std::string& value) {
        if (value.empty()) return;
        if (std::find(candidates.begin(), candidates.end(), value) == candidates.end()) {
            candidates.push_back(value);
        }
    };
    push(cleaned);
    push(bare);
    if (cleaned.find('.') != std::string::npos) {
        const size_t slash = cleaned.find_last_of('/');
        const std::string leaf = slash == std::string::npos ? cleaned : cleaned.substr(slash + 1);
        push(leaf);
        const size_t dot = leaf.find('.');
        if (dot != std::string::npos) push(leaf.substr(0, dot));
    }
    if (EndsWith(bare, "_C")) push(bare.substr(0, bare.size() - 2));
    else push(bare + "_C");
    for (const std::string& candidate : candidates) {
        if (UObject* obj = r.FindObject(candidate)) return obj;
    }
    for (const std::string& candidate : candidates) {
        if (UObject* obj = r.FindObjectFast(candidate)) return obj;
    }
    return nullptr;
}

// Reads a numeric 4-byte float or 8-byte double property.
bool ReadNumeric(const UObject* obj, const PropertyInfo& prop, double& out) {
    if (!obj || prop.Offset < 0) return false;
    auto& r = ReflectionResolver::Instance();
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(prop.Offset);
    if (prop.Size == 4) {
        float v = 0.0f;
        if (!r.Read(reinterpret_cast<const void*>(addr), v)) return false;
        out = static_cast<double>(v);
        return true;
    }
    if (prop.Size == 8) {
        double v = 0.0;
        if (!r.Read(reinterpret_cast<const void*>(addr), v)) return false;
        out = v;
        return true;
    }
    return false;
}

bool WriteNumeric(UObject* obj, const PropertyInfo& prop, double value) {
    if (!obj || prop.Offset < 0) return false;
    auto& r = ReflectionResolver::Instance();
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(prop.Offset);
    if (prop.Size == 4) {
        const float v = static_cast<float>(value);
        return r.Write(reinterpret_cast<void*>(addr), v);
    }
    if (prop.Size == 8) {
        return r.Write(reinterpret_cast<void*>(addr), value);
    }
    return false;
}

void CollectWeaponObjectsRecursive(UObject* obj, ReflectionResolver& r, std::vector<UObject*>& out,
                                   std::unordered_set<UObject*>& seen, int depth) {
    if (!obj || depth > 2 || !seen.insert(obj).second) return;
    out.push_back(obj);
    for (const char* prop_name : {"WeaponData", "WeaponDefinition", "ItemDefinition", "Definition",
                                   "EquippedWeapon", "WeaponStats", "BaseWeaponStats",
                                   "RangedWeaponStats", "CurrentWeapon", "WeaponStatsData"}) {
        UObject* child = nullptr;
        if (r.GetObjectProperty(obj, prop_name, child) && child && child != obj) {
            CollectWeaponObjectsRecursive(child, r, out, seen, depth + 1);
        }
    }
}

std::vector<UObject*> ActiveWeaponObjects(UObject* controller, UObject* pawn) {
    std::vector<UObject*> out;
    std::unordered_set<UObject*> seen;
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return out;
    // Resolve the active weapon roots on the controller and pawn, then expand
    // their item definition / stat objects.
    std::vector<UObject*> resolved_roots;
    std::unordered_set<UObject*> root_seen;
    for (UObject* root : {controller, pawn}) {
        if (!root) continue;
        for (const char* prop_name : {"CurrentWeapon", "EquippedWeapon", "ActiveWeapon", "Weapon",
                                       "CurrentWeaponInstance", "EquippedWeaponData", "CurrentWeaponData"}) {
            UObject* value = nullptr;
            if (r.GetObjectProperty(root, prop_name, value) && value && root_seen.insert(value).second) {
                resolved_roots.push_back(value);
            }
        }
    }
    for (UObject* root : resolved_roots) {
        CollectWeaponObjectsRecursive(root, r, out, seen, 0);
    }
    return out;
}

bool IsDamageStatName(const std::string& lower) {
    static const char* blocked[] = {"falloff", "variance", "curve", "headshot", "crit", "resistance",
                                    "reduction", "scale", "min", "max", "bonus", "taken", "dealt",
                                    "multiplier", "modifier", "type", "event"};
    for (const char* word : blocked) {
        if (Contains(lower, word)) return false;
    }
    return lower == "damage" || lower == "basedamage" || lower == "weapondamage" ||
           lower == "primarydamage" || lower == "rangeddamage" || lower == "bulletsdamage" ||
           EndsWith(lower, "damage");
}

bool IsFireRateName(const std::string& lower) {
    if (Contains(lower, "reload") || Contains(lower, "min") || Contains(lower, "max")) return false;
    return lower == "firerate" || lower == "rateoffire" || lower == "baserateoffire" ||
           EndsWith(lower, "firerate") || EndsWith(lower, "rateoffire");
}

bool IsFireIntervalName(const std::string& lower) {
    return lower == "timebetweenshots" || lower == "fireinterval" || lower == "shootinterval" ||
           lower == "firinginterval" || lower == "shotinterval" || lower == "shotcooldown" ||
           lower == "firecooldown";
}

int ApplyModsRecursive(UObject* obj, WeaponModSettings settings, bool instant_reload,
                       std::unordered_map<std::string, double>& base_stats,
                       std::unordered_set<UObject*>& visited, int depth) {
    if (!obj || depth > 3 || !visited.insert(obj).second) return 0;
    auto& r = ReflectionResolver::Instance();
    int matched = 0;
    const UObject* cls = obj->ClassPrivate;
    for (int level = 0; level < 48 && cls; ++level) {
        const std::vector<PropertyInfo> props = r.ListProperties(cls);
        for (const PropertyInfo& prop : props) {
            if (prop.Name.empty() || prop.Offset < 0) continue;
            const std::string lower = Lower(prop.Name);
            const bool bool_like = prop.Name.size() > 1 && prop.Name[0] == 'b' &&
                                   std::isupper(static_cast<unsigned char>(prop.Name[1]));
            if (prop.Size == 8 && !bool_like) {
                const bool stat_name = IsFireRateName(lower) || IsFireIntervalName(lower) ||
                                       IsDamageStatName(lower) || Contains(lower, "recoil") ||
                                       Contains(lower, "spread") || Contains(lower, "reload");
                if (!stat_name &&
                    (Contains(lower, "stat") || Contains(lower, "weapon") || Contains(lower, "definition") ||
                     Contains(lower, "data") || Contains(lower, "ammo"))) {
                    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(prop.Offset);
                    UObject* child = nullptr;
                    if (r.Read(reinterpret_cast<const void*>(addr), child) && child && child != obj &&
                        r.IsReadable(child, sizeof(UObject)) && child->ClassPrivate &&
                        r.IsReadable(child->ClassPrivate, sizeof(UObject))) {
                        matched += ApplyModsRecursive(child, settings, instant_reload, base_stats, visited, depth + 1);
                    }
                }
            }
            if (prop.Size != 4 && prop.Size != 8) continue;
            double current = 0.0;
            if (!ReadNumeric(obj, prop, current)) continue;

            const bool reload_time = Contains(lower, "reload") &&
                                     (Contains(lower, "time") || Contains(lower, "duration") ||
                                      Contains(lower, "interval"));
            const bool reload_speed = Contains(lower, "reload") &&
                                      (Contains(lower, "speed") || Contains(lower, "rate") ||
                                       Contains(lower, "multiplier") || Contains(lower, "scale"));
            const bool fire_rate = IsFireRateName(lower);
            const bool fire_interval = IsFireIntervalName(lower);
            const bool damage = IsDamageStatName(lower);
            const bool recoil = Contains(lower, "recoil");
            const bool spread = Contains(lower, "spread");
            if (!reload_time && !reload_speed && !fire_rate && !fire_interval && !damage && !recoil &&
                !spread) {
                continue;
            }
            ++matched;
            std::ostringstream key_stream;
            key_stream << reinterpret_cast<uintptr_t>(obj) << ":" << prop.Name;
            const std::string key = key_stream.str();
            auto base_it = base_stats.find(key);
            if (base_it == base_stats.end()) {
                base_it = base_stats.emplace(key, current).first;
            }
            const double base = base_it->second;
            double desired = base;
            if (reload_time) desired = instant_reload ? base * 0.05 : base;
            if (reload_speed) desired = instant_reload ? base * 20.0 : base;
            if (fire_rate) desired = base * std::clamp(settings.FireRateMult, 0.05, 20.0);
            if (fire_interval) desired = base / std::clamp(settings.FireRateMult, 0.05, 20.0);
            if (damage) desired = base * std::clamp(settings.DamageMult, 0.05, 100.0);
            if (recoil) desired = settings.NoRecoil ? 0.0 : base;
            if (spread) desired = settings.NoSpread ? 0.0 : base;
            if (std::fabs(desired - current) > 1e-7) {
                WriteNumeric(obj, prop, desired);
            }
        }
        cls = r.GetSuperStruct(cls);
    }
    return matched;
}

int ApplyModsToWeapons(const std::vector<UObject*>& weapons, WeaponModSettings settings,
                       bool instant_reload, std::unordered_map<std::string, double>& base_stats) {
    std::unordered_set<UObject*> visited;
    int matched = 0;
    for (UObject* weapon : weapons) {
        matched += ApplyModsRecursive(weapon, settings, instant_reload, base_stats, visited, 0);
    }
    return matched;
}

void ApplyGodToPlayer(UObject* controller, UObject* pawn, bool enabled) {
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    if (pawn) {
        r.SetBoolProperty(pawn, "bCanBeDamaged", !enabled);
        r.SetBoolProperty(pawn, "bInvulnerable", enabled);
        r.SetBoolProperty(pawn, "bGodMode", enabled);
        if (enabled) {
            double max_health = 100.0;
            if (!r.GetFloatProperty(pawn, "MaxHealth", max_health) || max_health <= 0.0) max_health = 100.0;
            r.SetFloatProperty(pawn, "Health", max_health);
            double max_shield = 100.0;
            if (!r.GetFloatProperty(pawn, "MaxShield", max_shield) || max_shield <= 0.0) max_shield = 100.0;
            r.SetFloatProperty(pawn, "Shield", max_shield);
        }
    }
    if (controller) {
        r.SetBoolProperty(controller, "bGodMode", enabled);
        r.SetBoolProperty(controller, "bInvulnerable", enabled);
    }
}

void RefillAmmo(UObject* controller, UObject* pawn, const std::vector<UObject*>& weapons) {
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    std::vector<UObject*> targets;
    if (pawn) targets.push_back(pawn);
    if (controller) targets.push_back(controller);
    for (UObject* weapon : weapons) {
        if (weapon) targets.push_back(weapon);
    }
    for (UObject* target : targets) {
        for (const char* prop : {"CurrentAmmo", "Ammo", "MagazineAmmo", "ClipAmmo", "AmmoCount",
                                  "BulletsInMagazine", "ReserveAmmo", "StoredAmmo", "AmmoInMagazine"}) {
            if (!r.SetIntProperty(target, prop, 9999)) {
                r.SetFloatProperty(target, prop, 9999.0);
            }
        }
    }
    if (controller) {
        r.CallFunction(controller, "RefillAmmo");
        r.CallFunction(controller, "ServerRefillAmmo");
    }
}

bool GrantItemToPlayer(UObject* controller, UObject* definition, const std::string& template_id,
                       const std::string& name, int count) {
    if (!controller) return false;
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return false;
    bool granted = false;

    UObject* inventory = nullptr;
    if (!r.GetObjectProperty(controller, "WorldInventory", inventory) || !inventory) {
        r.GetObjectProperty(controller, "Inventory", inventory);
    }
    if (inventory) {
        // Build an FFortItemEntry buffer using reflected fields only.
        std::vector<uint8_t> entry;
        UObject* entry_struct = r.FindClass("FortItemEntry");
        if (!entry_struct) entry_struct = r.FindObject("FortItemEntry");
        if (entry_struct) {
            const std::vector<PropertyInfo> props = r.ListProperties(entry_struct);
            int32_t size = 0;
            for (const PropertyInfo& p : props) {
                if (p.Offset >= 0 && p.Size > 0) size = std::max(size, p.Offset + p.Size);
            }
            if (size > 0 && size <= 1024) {
                size = ((size + 15) / 16) * 16;
                entry.assign(static_cast<size_t>(std::max(size, 64)), 0);
                for (const PropertyInfo& p : props) {
                    if (p.Offset < 0 || static_cast<size_t>(p.Offset) >= entry.size()) continue;
                    const std::string lower = Lower(p.Name);
                    uint8_t* dst = entry.data() + p.Offset;
                    if (definition && p.Size == 8 &&
                        (Contains(lower, "itemdef") || lower == "itemdefinition" || lower == "definition")) {
                        std::memcpy(dst, &definition, sizeof(void*));
                    } else if (lower == "quantity" || lower == "count" || lower == "amount") {
                        if (p.Size == 4) {
                            const int32_t v = count;
                            std::memcpy(dst, &v, sizeof(v));
                        } else if (p.Size == 8) {
                            const int64_t v = count;
                            std::memcpy(dst, &v, sizeof(v));
                        }
                    } else if (Contains(lower, "ammo") && !Contains(lower, "type")) {
                        if (p.Size == 4) {
                            const int32_t v = 999;
                            std::memcpy(dst, &v, sizeof(v));
                        }
                    }
                }
            }
        }

        std::vector<FunctionArg> args;
        if (definition) {
            args.push_back(FunctionArg::Ptr("ItemDefinition", definition));
            args.push_back(FunctionArg::Ptr("ItemDef", definition));
            args.push_back(FunctionArg::Ptr("WorldItemDefinition", definition));
            args.push_back(FunctionArg::Ptr("Definition", definition));
            args.push_back(FunctionArg::Ptr("WeaponDefinition", definition));
        }
        if (!entry.empty()) {
            args.push_back(FunctionArg::Raw("ItemEntry", entry.data(), entry.size()));
            args.push_back(FunctionArg::Raw("Entry", entry.data(), entry.size()));
        }
        args.push_back(FunctionArg::Int("Quantity", count));
        args.push_back(FunctionArg::Int("Count", count));
        args.push_back(FunctionArg::Int("Amount", count));
        args.push_back(FunctionArg::Int("Ammo", 999));
        args.push_back(FunctionArg::Bool("bNotifyPlayer", true));
        args.push_back(FunctionArg::Bool("bAddToQuickbar", false));
        args.push_back(FunctionArg::Ptr("PlayerController", controller));
        args.push_back(FunctionArg::Ptr("Controller", controller));
        for (const char* fname : {"AddItem", "AddItemEntry", "GiveItem", "AddItemToInventory",
                                   "TryAddItem", "ServerAddItem", "AddItemInstance"}) {
            if (!r.HasFunction(inventory, fname)) continue;
            if (r.CallFunction(inventory, fname, args)) {
                granted = true;
                break;
            }
        }
    }

    if (template_id.empty()) {
        const std::string fallback_name = !name.empty() ? name : r.GetObjectName(definition);
        const std::string tmpl = DeriveTemplateId(fallback_name, "", definition);
        if (ProjectR::UE::GiveItemToController(controller, tmpl, count, 999)) granted = true;
    } else if (ProjectR::UE::GiveItemToController(controller, template_id, count, 999)) {
        granted = true;
    }

    if (inventory) {
        r.CallFunction(controller, "HandleWorldInventoryLocalUpdate");
        r.CallFunction(inventory, "HandleWorldInventoryLocalUpdate");
        r.CallFunction(controller, "UpdateWorldInventory");
    }
    return granted;
}

bool EquipBotWeaponById(const ProjectR::UE::ReflectionResolver& r, uint32_t bot_id,
                        const std::string& weapon_id) {
    if (weapon_id.empty()) return false;
    const std::vector<BotState> bots = BotManager::Instance().Snapshot();
    const BotState* target = nullptr;
    for (const BotState& bot : bots) {
        if (bot.Id == bot_id) {
            target = &bot;
            break;
        }
    }
    if (!target) return false;
    if (target->Controller) {
        ProjectR::UE::GiveItemToController(target->Controller, weapon_id, 1, 999);
        UObject* object = FindObjectLoose(weapon_id);
        if (!object) object = ScannedObjectForQuery(AutoAssetCategory::Weapons, weapon_id);
        std::vector<FunctionArg> args;
        if (object) args.push_back(FunctionArg::Ptr("Weapon", object));
        args.push_back(FunctionArg::Ptr("WeaponDefinition", object));
        args.push_back(FunctionArg::Ptr("ItemDefinition", object));
        std::wstring wide = ProjectR::UE::WidenAscii(weapon_id);
        FString fstr = ProjectR::UE::TempFString(wide);
        args.push_back(FunctionArg::Raw("WeaponId", &fstr, sizeof(FString)));
        r.CallFunction(target->Controller, "EquipWeapon", args);
        r.CallFunction(target->Controller, "GiveWeapon", args);
        if (object) r.SetObjectProperty(target->Controller, "CurrentWeapon", object);
        if (target->Pawn) {
            r.CallFunction(target->Pawn, "EquipWeapon", args);
            if (object) r.SetObjectProperty(target->Pawn, "CurrentWeapon", object);
        }
        return true;
    }
    return false;
}

} // namespace

// ---------------------------------------------------------------------------
// Command parsing helpers
// ---------------------------------------------------------------------------

bool Sandbox::ParseWeaponModArgs(const std::string& argument, WeaponModSettings& out, std::string& error) {
    const std::vector<std::string> tokens = SplitTokens(argument);
    if (tokens.size() != 4) {
        error = "usage: modweapon <FireRateMult> <DamageMult> <NoRecoil 0|1> <NoSpread 0|1>";
        return false;
    }
    double fire_rate = 1.0;
    double damage = 1.0;
    double recoil = 0.0;
    double spread = 0.0;
    if (!ParseDoubleStrict(tokens[0], fire_rate) || !(fire_rate >= 0.05 && fire_rate <= 20.0)) {
        error = "FireRateMult must be a number from 0.05 to 20.0";
        return false;
    }
    if (!ParseDoubleStrict(tokens[1], damage) || !(damage >= 0.05 && damage <= 100.0)) {
        error = "DamageMult must be a number from 0.05 to 100.0";
        return false;
    }
    if (!ParseDoubleStrict(tokens[2], recoil) || !(recoil == 0.0 || recoil == 1.0)) {
        error = "NoRecoil must be 0 or 1";
        return false;
    }
    if (!ParseDoubleStrict(tokens[3], spread) || !(spread == 0.0 || spread == 1.0)) {
        error = "NoSpread must be 0 or 1";
        return false;
    }
    out.FireRateMult = fire_rate;
    out.DamageMult = damage;
    out.NoRecoil = recoil >= 0.5;
    out.NoSpread = spread >= 0.5;
    return true;
}

bool Sandbox::ParseToggle(const std::string& argument, bool current, bool& out) {
    const std::string arg = Lower(Trim(argument));
    if (arg.empty()) {
        out = !current;
        return true;
    }
    std::string remainder;
    const std::string first = Lower(TakeFirstToken(arg, remainder));
    if (first == "1" || first == "on" || first == "true" || first == "yes") {
        out = true;
        return true;
    }
    if (first == "0" || first == "off" || first == "false" || first == "no") {
        out = false;
        return true;
    }
    return false;
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

Sandbox& Sandbox::Instance() {
    static Sandbox inst;
    return inst;
}

bool Sandbox::IsCommand(const std::string& command) const {
    std::string rest;
    const std::string cmd = Lower(TakeFirstToken(command, rest));
    static const char* kCommands[] = {
        "giveweapon", "listassets", "modweapon", "spawnbot", "spawnboss", "hirenpc",
        "spawnsidekick", "givewingsuit", "toggleglide", "spawnrebootvan", "spawnvehicle",
        "giveselfrevive", "god", "infammo", "instantreload", "setgravity", "timescale",
        "skiptostorm", "botsfreeze", "cheatscript", "script", "ping", "squadping",
    };
    for (const char* name : kCommands) {
        if (cmd == name) return true;
    }
    return false;
}

bool Sandbox::Execute(const std::string& raw_command, const std::string& raw_argument) {
    std::string command = Trim(raw_command);
    if (!command.empty() && command[0] == '!') command.erase(0, 1);
    command = Trim(command);
    if (command.empty()) return false;

    // The command field can hold either a single token or a full line such as
    // "giveweapon WID_X 2". The argument text keeps its original case.
    std::string rest;
    const std::string first = Lower(TakeFirstToken(command, rest));
    if (!IsCommand(first)) return false;
    std::string argument = Trim(raw_argument);
    if (!rest.empty()) {
        if (argument.empty()) argument = rest;
        else argument = Trim(rest + " " + argument);
    }
    return ApplyCommand(first, argument);
}

bool Sandbox::ExecuteLine(const std::string& line) {
    std::string text = Trim(line);
    if (text.empty()) return true;
    if (!text.empty() && text[0] == '!') text.erase(0, 1);
    text = Trim(text);
    // Allow "cheatscript <...>" prefix.
    std::string rest;
    const std::string first = Lower(TakeFirstToken(text, rest));
    if (first == "cheatscript" || first == "script") {
        if (rest.empty()) return false;
        text = rest;
    }
    // Split on ';' for command sequences.
    bool all_ok = true;
    size_t start = 0;
    while (start <= text.size()) {
        const size_t semicolon = text.find(';', start);
        std::string part = Trim(semicolon == std::string::npos ? text.substr(start)
                                                               : text.substr(start, semicolon - start));
        if (!part.empty() && part[0] == '!') part = Trim(part.substr(1));
        if (!part.empty()) {
            std::string arg_rest;
            const std::string cmd = TakeFirstToken(part, arg_rest);
            if (!Execute(cmd, arg_rest)) all_ok = false;
        }
        if (semicolon == std::string::npos) break;
        start = semicolon + 1;
    }
    return all_ok;
}

void Sandbox::SetResult(bool ok, const std::string& message, std::vector<std::string> assets) {
    std::lock_guard<std::mutex> lock(Mutex_);
    LastMessage_ = message;
    LastAssets_ = std::move(assets);
    (void)ok;
}

std::string Sandbox::LastMessage() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return LastMessage_;
}

std::vector<std::string> Sandbox::LastAssets() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return LastAssets_;
}

bool Sandbox::IsGodMode() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return GodMode_;
}

bool Sandbox::InfiniteAmmo() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return InfiniteAmmo_;
}

bool Sandbox::InstantReload() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return InstantReload_;
}

bool Sandbox::BotsFrozen() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return BotsFrozen_;
}

double Sandbox::TimeScale() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return TimeScale_;
}

WeaponModSettings Sandbox::WeaponMods() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return WeaponMods_;
}

bool Sandbox::SelfReviveGranted() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return SelfReviveGranted_;
}

bool Sandbox::GlideActive() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return GlideActive_;
}

bool Sandbox::WingsuitGranted() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return WingsuitGranted_;
}

std::string Sandbox::StatusJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream os;
    auto b = [](bool v) { return v ? "true" : "false"; };
    os << "{\"god\":" << b(GodMode_) << ",\"infammo\":" << b(InfiniteAmmo_)
       << ",\"instantreload\":" << b(InstantReload_) << ",\"botsfreeze\":" << b(BotsFrozen_)
       << ",\"timescale\":" << TimeScale_ << ",\"wingsuit\":" << b(WingsuitGranted_)
       << ",\"glide\":" << b(GlideActive_) << ",\"selfrevive\":" << b(SelfReviveGranted_)
       << ",\"weaponMods\":{\"fireRate\":" << WeaponMods_.FireRateMult
       << ",\"damage\":" << WeaponMods_.DamageMult << ",\"noRecoil\":" << b(WeaponMods_.NoRecoil)
       << ",\"noSpread\":" << b(WeaponMods_.NoSpread) << "},\"hiredFollowers\":" << HiredFollowers_.size()
       << ",\"spawnedVehicles\":" << SpawnedVehicles_.size() << ",\"lastMessage\":\"";
    for (char c : LastMessage_) {
        if (c == '"' || c == '\\') os << '\\';
        if (c == '\n' || c == '\r') os << ' ';
        else os << c;
    }
    os << "\"}";
    return os.str();
}

void Sandbox::ResetForMatch() {
    std::lock_guard<std::mutex> lock(Mutex_);
    GodMode_ = false;
    InfiniteAmmo_ = false;
    InstantReload_ = false;
    BotsFrozen_ = false;
    TimeScale_ = 1.0;
    WeaponMods_ = WeaponModSettings{};
    WingsuitGranted_ = false;
    GlideActive_ = false;
    SelfReviveGranted_ = false;
    HiredFollowers_.clear();
    SpawnedVehicles_.clear();
    BaseStats_.clear();
    TickAccum_ = 0.0;
}

bool Sandbox::FindLocalPlayer(UObject*& out_controller, UObject*& out_pawn) const {
    auto& r = ReflectionResolver::Instance();
    out_controller = nullptr;
    out_pawn = nullptr;
    if (!r.IsInitialized()) return false;
    out_controller = FindLocalPlayerController(r);
    if (!out_controller) return false;
    out_pawn = ProjectR::UE::ControllerPawn(out_controller);
    return out_pawn != nullptr;
}

void Sandbox::PrintOutput(UObject* controller, const std::string& text) const {
    const std::string line = "[ProjectR] " + text;
    OutputDebugStringA((line + "\n").c_str());
    if (!controller) return;
    auto& r = ReflectionResolver::Instance();
    if (!r.IsInitialized()) return;
    std::wstring wide = ProjectR::UE::WidenAscii(text);
    FString fstr = ProjectR::UE::TempFString(wide);
    std::vector<FunctionArg> args;
    args.push_back(FunctionArg::Raw("Message", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("Text", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("Msg", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("MessageText", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Raw("S", &fstr, sizeof(FString)));
    args.push_back(FunctionArg::Bool("bCritical", false));
    for (const char* fname : {"ClientMessage", "AddChatMessage", "ServerMessage", "ClientChatMessage",
                               "PrintToConsole"}) {
        if (r.HasFunction(controller, fname)) r.CallFunction(controller, fname, args);
    }
}

bool Sandbox::ApplyCommand(const std::string& cmd, const std::string& argument) {
    if (cmd == "cheatscript" || cmd == "script") return ExecuteLine(argument);
    if (cmd == "giveweapon") return CmdGiveWeapon(argument);
    if (cmd == "listassets") return CmdListAssets(argument);
    if (cmd == "modweapon") return CmdModWeapon(argument);
    if (cmd == "spawnbot") return CmdSpawnBot(argument);
    if (cmd == "spawnboss") return CmdSpawnBoss(argument);
    if (cmd == "hirenpc") return CmdHireNpc(argument);
    if (cmd == "spawnsidekick") return CmdSpawnSidekick(argument);
    if (cmd == "givewingsuit") return CmdGiveWingsuit();
    if (cmd == "toggleglide") return CmdToggleGlide();
    if (cmd == "spawnrebootvan") return CmdSpawnRebootVan();
    if (cmd == "spawnvehicle") return CmdSpawnVehicle(argument);
    if (cmd == "giveselfrevive") return CmdGiveSelfRevive();
    if (cmd == "god") return CmdToggleGod(argument);
    if (cmd == "infammo") return CmdToggleInfiniteAmmo(argument);
    if (cmd == "instantreload") return CmdToggleInstantReload(argument);
    if (cmd == "setgravity") return CmdSetGravity(argument);
    if (cmd == "timescale") return CmdTimeScale(argument);
    if (cmd == "skiptostorm") return CmdSkipToStorm(argument);
    if (cmd == "botsfreeze") return CmdBotsFreeze(argument);
    if (cmd == "ping" || cmd == "squadping") return CmdPing(argument);
    return false;
}

// ---------------------------------------------------------------------------
// Asset / weapon commands
// ---------------------------------------------------------------------------

bool Sandbox::CmdGiveWeapon(const std::string& argument) {
    std::string rest;
    const std::string query = TakeFirstToken(argument, rest);
    if (query.empty()) {
        SetResult(false, "usage: giveweapon <AssetNameOrPath> [Count]");
        return false;
    }
    int count = 1;
    if (!rest.empty()) {
        if (!ParseIntStrict(rest, count) || count < 1 || count > 999) {
            SetResult(false, "giveweapon Count must be 1..999");
            return false;
        }
    }

    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "giveweapon: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& r = ReflectionResolver::Instance();
    auto& manifest = AutoUpdateManifestStore::Instance();

    AutoAsset manifest_hit;
    bool has_manifest = manifest.FindAsset(AutoAssetCategory::Weapons, query, manifest_hit);
    std::string search_name = query;
    if (has_manifest) {
        if (!manifest_hit.Name.empty()) search_name = manifest_hit.Name;
        if (!manifest_hit.Path.empty() && manifest_hit.Path.find('.') != std::string::npos) {
            search_name = manifest_hit.Path;
        }
    }
    UObject* definition = nullptr;
    AutoAsset scanned_hit;
    if (UObject* scanned = ScannedObjectForQuery(AutoAssetCategory::Weapons, query, &scanned_hit)) {
        definition = scanned;
    }
    if (!definition && has_manifest) {
        definition = ScannedObjectForQuery(AutoAssetCategory::Weapons, manifest_hit.Name);
    }
    if (!definition && !has_manifest) {
        if (UObject* any = LookupScannedObjectAny(query, &scanned_hit)) {
            definition = any;
        }
    }
    if (!definition) definition = FindObjectLoose(search_name);
    if (!definition && search_name != query) definition = FindObjectLoose(query);
    if (!definition && has_manifest && !manifest_hit.TemplateId.empty()) {
        definition = FindObjectLoose(manifest_hit.TemplateId);
    }

    std::string display_name = query;
    if (has_manifest && !manifest_hit.Name.empty()) display_name = manifest_hit.Name;
    else if (!scanned_hit.Name.empty()) display_name = scanned_hit.Name;
    else if (definition) display_name = StripDefaultPrefix(r.GetObjectName(definition));
    if (display_name.empty()) display_name = query;

    std::string template_id;
    if (has_manifest && !manifest_hit.TemplateId.empty()) template_id = manifest_hit.TemplateId;
    else if (query.find(':') != std::string::npos) template_id = query;
    else if (!scanned_hit.TemplateId.empty()) template_id = scanned_hit.TemplateId;
    else {
        template_id = DeriveTemplateId(display_name, has_manifest ? manifest_hit.Kind : scanned_hit.Kind,
                                       definition);
    }

    const bool granted = GrantItemToPlayer(controller, definition, template_id, display_name, count);
    if (!granted) {
        SetResult(false, "giveweapon: could not grant " + display_name +
                             " (asset or inventory grant function not found in this build)");
        return false;
    }
    // Apply active sandbox weapon tuning to newly granted weapons.
    WeaponModSettings settings = WeaponMods();
    bool instant_reload = InstantReload();
    if (definition || !ActiveWeaponObjects(controller, pawn).empty()) {
        std::vector<UObject*> candidates = ActiveWeaponObjects(controller, pawn);
        if (definition) candidates.push_back(definition);
        std::lock_guard<std::mutex> lock(Mutex_);
        if (settings.FireRateMult != 1.0 || settings.DamageMult != 1.0 || settings.NoRecoil ||
            settings.NoSpread) {
            ApplyModsToWeapons(candidates, settings, instant_reload, BaseStats_);
        }
    }
    const std::string message = "giveweapon: granted " + display_name + " x" + std::to_string(count) +
                                " (" + template_id + ")" + (definition ? "" : " [string fallback]");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdListAssets(const std::string& argument) {
    std::string rest;
    const std::string category_text = TakeFirstToken(argument, rest);
    if (category_text.empty()) {
        SetResult(false, "usage: listassets <weapons|bots|bosses|vehicles|sidekicks|abilities|cosmetics|passes|storefront> [Filter]");
        return false;
    }
    AutoAssetCategory category = AutoAssetCategory::Weapons;
    if (!ParseAutoCategory(category_text, category)) {
        SetResult(false, "listassets: unknown category '" + category_text +
                             "' (use weapons, bots, bosses, vehicles, sidekicks, abilities, cosmetics, passes, storefront)");
        return false;
    }
    const std::string filter = Trim(rest);
    auto& manifest = AutoUpdateManifestStore::Instance();
    std::vector<AutoAsset> merged;
    auto merge_assets = [&merged](const std::vector<AutoAsset>& list) {
        for (const AutoAsset& asset : list) merged.push_back(asset);
    };
    merge_assets(manifest.RawAssets(category));
    merge_assets(ScannedAssets(category));
    // Merge PlaylistRegistry assets discovered from mounted build files.
    const char* registry_kind = nullptr;
    switch (category) {
        case AutoAssetCategory::Weapons: registry_kind = "FortWeaponRangedItemDefinition"; break;
        case AutoAssetCategory::Bots:
        case AutoAssetCategory::Bosses: registry_kind = "FortAthenaAIBotCustomizationData"; break;
        case AutoAssetCategory::Vehicles: registry_kind = "FortAthenaVehicle"; break;
        case AutoAssetCategory::Sidekicks: registry_kind = "FortSidekick"; break;
        case AutoAssetCategory::Abilities: registry_kind = "FortGameplayAbility"; break;
        case AutoAssetCategory::Cosmetics: registry_kind = "AthenaCharacter"; break;
        case AutoAssetCategory::Passes: registry_kind = "AthenaSeasonItemDefinition"; break;
        case AutoAssetCategory::Storefront: registry_kind = "FortCatalogOffer"; break;
        default: break;
    }
    if (registry_kind) {
        for (const std::string& name : PlaylistRegistry::Instance().AssetsByKind(registry_kind)) {
            AutoAsset asset;
            asset.Id = name;
            asset.Name = name;
            asset.Kind = registry_kind;
            asset.Source = "playlist-registry";
            merged.push_back(std::move(asset));
        }
    }
    // Built-in fallbacks keep the sandbox usable before the first manifest.
    merge_assets(AutoUpdateManifestStore::BuiltinAssets(category));

    std::vector<std::string> names;
    std::vector<std::string> seen;
    for (const AutoAsset& asset : merged) {
        if (!MatchesQuery(asset, filter)) continue;
        const std::string name = asset.Name.empty() ? asset.Id : asset.Name;
        if (name.empty()) continue;
        const std::string lower = Lower(name);
        if (std::find(seen.begin(), seen.end(), lower) != seen.end()) continue;
        seen.push_back(lower);
        names.push_back(name);
    }

    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    UObject* player_controller = nullptr;
    if (FindLocalPlayer(controller, pawn)) player_controller = controller;

    std::string message = "listassets " + std::string(AutoCategoryName(category));
    if (!filter.empty()) message += " [" + filter + "]";
    message += ": " + std::to_string(names.size()) + " match(es)";
    if (!names.empty()) {
        std::ostringstream os;
        os << message << ": ";
        const size_t limit = std::min<size_t>(names.size(), 150);
        for (size_t i = 0; i < limit; ++i) {
            if (i > 0) os << ", ";
            os << names[i];
        }
        if (names.size() > limit) os << " ... (+" << (names.size() - limit) << " more)";
        message = os.str();
    }
    PrintOutput(player_controller, message);
    SetResult(true, message, names);
    return true;
}

bool Sandbox::CmdModWeapon(const std::string& argument) {
    WeaponModSettings parsed;
    std::string error;
    if (!ParseWeaponModArgs(argument, parsed, error)) {
        SetResult(false, "modweapon: " + error);
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        WeaponMods_ = parsed;
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        if (!ReflectionResolver::Instance().IsInitialized()) {
            SetResult(false, "modweapon: not in-game (reflection not initialized)");
            return false;
        }
        SetResult(false, "modweapon: not in-game (no player pawn)");
        return false;
    }
    std::vector<UObject*> weapons = ActiveWeaponObjects(controller, pawn);
    bool instant_reload = InstantReload();
    int matched = 0;
    if (!weapons.empty()) {
        std::lock_guard<std::mutex> lock(Mutex_);
        matched = ApplyModsToWeapons(weapons, WeaponMods_, instant_reload, BaseStats_);
    }
    std::ostringstream os;
    os << "modweapon: fireRate x" << parsed.FireRateMult << ", damage x" << parsed.DamageMult
       << ", noRecoil=" << (parsed.NoRecoil ? "1" : "0") << ", noSpread=" << (parsed.NoSpread ? "1" : "0");
    if (weapons.empty()) os << " (saved for the next equipped/granted weapon; no active weapon found)";
    else if (matched == 0) os << " (saved; no reflected stat properties found on the active weapon)";
    else os << " (" << matched << " stat properties updated)";
    PrintOutput(controller, os.str());
    SetResult(true, os.str());
    return true;
}

// ---------------------------------------------------------------------------
// Bots, bosses, followers and sidekicks
// ---------------------------------------------------------------------------

bool Sandbox::CmdSpawnBot(const std::string& argument) {
    int count = 1;
    const std::string arg = Trim(argument);
    if (!arg.empty()) {
        std::string rest;
        const std::string token = TakeFirstToken(arg, rest);
        if (!ParseIntStrict(token, count) || count < 1 || count > 99) {
            SetResult(false, "spawnbot: Count must be 1..99");
            return false;
        }
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "spawnbot: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    const FVector origin = ReadPawnLocationOr(pawn);
    auto& manifest = AutoUpdateManifestStore::Instance();
    std::vector<AutoAsset> defs = manifest.RawAssets(AutoAssetCategory::Bots);
    if (defs.empty()) defs = manifest.Assets(AutoAssetCategory::Bots);
    if (defs.empty()) {
        for (const std::string& name : BotManager::Instance().AllDefinitions()) {
            AutoAsset asset;
            asset.Id = name;
            asset.Name = name;
            asset.Kind = "FortAthenaAIBotCustomizationData";
            asset.Source = "runtime";
            defs.push_back(std::move(asset));
        }
    }
    if (defs.empty()) defs = AutoUpdateManifestStore::BuiltinAssets(AutoAssetCategory::Bots);
    std::vector<AutoAsset> cosmetics = manifest.RawAssets(AutoAssetCategory::Cosmetics);
    std::vector<AutoAsset> weapons = manifest.Assets(AutoAssetCategory::Weapons);

    uint64_t rng = static_cast<uint64_t>(
        std::chrono::steady_clock::now().time_since_epoch().count()) ^ (static_cast<uint64_t>(count) << 32);
    auto next_random = [&rng]() {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        return rng;
    };

    std::vector<std::string> spawned;
    for (int i = 0; i < count; ++i) {
        const AutoAsset& def = defs[static_cast<size_t>(next_random() % defs.size())];
        BotSpawnRequest request;
        request.DefinitionName = EngineRefForAsset(def);
        request.Tier = BotManager::TierForDefinition(request.DefinitionName);
        request.TeamIndex = 100;
        const double angle = (2.0 * 3.14159265358979323846 * static_cast<double>(i)) /
                             static_cast<double>(std::max(1, count));
        const double radius = 500.0 + 160.0 * static_cast<double>(i % 5);
        request.Location = FVector(origin.X + std::cos(angle) * radius, origin.Y + std::sin(angle) * radius,
                                   origin.Z + 50.0);
        request.DisplayName = "SandboxBot_" + std::to_string(i + 1);
        if (!cosmetics.empty()) {
            const AutoAsset& cosmetic = cosmetics[static_cast<size_t>(next_random() % cosmetics.size())];
            request.CosmeticId = EngineRefForAsset(cosmetic);
        }
        if (!weapons.empty()) {
            const AutoAsset& weapon = weapons[static_cast<size_t>(next_random() % weapons.size())];
            request.WeaponId = !weapon.TemplateId.empty() ? weapon.TemplateId : EngineRefForAsset(weapon);
        }
        const uint32_t id = BotManager::Instance().SpawnBot(request);
        if (id != 0) spawned.push_back("#" + std::to_string(id) + " " + def.Name);
    }
    std::ostringstream os;
    os << "spawnbot: spawned " << spawned.size() << "/" << count << " bot(s) around player";
    if (!spawned.empty()) {
        os << " (";
        for (size_t i = 0; i < spawned.size() && i < 8; ++i) {
            if (i > 0) os << ", ";
            os << spawned[i];
        }
        if (spawned.size() > 8) os << ", ...";
        os << ")";
    }
    PrintOutput(controller, os.str());
    SetResult(!spawned.empty(), os.str(), spawned);
    return !spawned.empty();
}

bool Sandbox::CmdSpawnBoss(const std::string& argument) {
    const std::string query = Trim(argument);
    if (query.empty()) {
        SetResult(false, "usage: spawnboss <BossNameOrPath>");
        return false;
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "spawnboss: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& manifest = AutoUpdateManifestStore::Instance();
    AutoAsset hit;
    bool has_hit = manifest.FindAsset(AutoAssetCategory::Bosses, query, hit);
    if (!has_hit) has_hit = manifest.FindAssetAny({AutoAssetCategory::Bosses, AutoAssetCategory::Bots}, query, hit);
    std::string definition = query;
    if (has_hit) {
        definition = EngineRefForAsset(hit);
    } else {
        // Accept short names such as "midas" -> "Boss_Midas".
        for (const AutoAsset& asset : manifest.Assets(AutoAssetCategory::Bosses)) {
            if (Lower(asset.Name).find(Lower(query)) != std::string::npos) {
                definition = EngineRefForAsset(asset);
                hit = asset;
                has_hit = true;
                break;
            }
        }
    }
    if (!has_hit && !StartsWith(Lower(definition), "boss_")) definition = "Boss_" + definition;

    const FVector location = CrosshairLocation(controller, pawn, 550.0);
    const uint32_t bot_id = BotManager::Instance().SpawnBoss(definition, location, 100);
    if (bot_id == 0) {
        SetResult(false, "spawnboss: failed to spawn " + definition);
        return false;
    }
    // Equip the boss with its signature mythic weapon from the drop table.
    std::string mythic;
    std::string display = definition;
    const std::vector<BotState> bots = BotManager::Instance().Snapshot();
    for (const BotState& bot : bots) {
        if (bot.Id != bot_id) continue;
        display = bot.DisplayName.empty() ? definition : bot.DisplayName;
        for (const std::string& drop : bot.DropItems) {
            if (StartsWith(drop, "WID_")) {
                mythic = drop;
                break;
            }
        }
        break;
    }
    if (!mythic.empty()) {
        EquipBotWeaponById(ReflectionResolver::Instance(), bot_id, "AthenaWeapon:" + mythic);
    }
    std::ostringstream os;
    os << "spawnboss: spawned " << display << " (#" << bot_id << ", tier boss, 6000 HP) at crosshair";
    if (!mythic.empty()) os << " with mythic " << mythic;
    PrintOutput(controller, os.str());
    SetResult(true, os.str(), mythic.empty() ? std::vector<std::string>{} : std::vector<std::string>{mythic});
    return true;
}

bool Sandbox::CmdHireNpc(const std::string& argument) {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "hirenpc: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    const std::string archetype = Trim(argument).empty() ? "Combat" : Trim(argument);
    const uint64_t id = NpcManager::Instance().SpawnHiredFollower(controller, archetype);
    if (id == 0) {
        SetResult(false, "hirenpc: failed to spawn " + archetype + " follower");
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        HiredFollowers_.push_back(id);
    }
    const std::string message = "hirenpc: hired " + archetype + " follower #" + std::to_string(id) +
                                " (follows, fights nearby enemies, revives DBNO owner; use ping follow|hold|move|attack|dismiss)";
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdSpawnSidekick(const std::string& argument) {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "spawnsidekick: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& manifest = AutoUpdateManifestStore::Instance();
    std::string query = Trim(argument);
    AutoAsset hit;
    bool has_hit = false;
    if (!query.empty()) has_hit = manifest.FindAsset(AutoAssetCategory::Sidekicks, query, hit);
    if (!has_hit) {
        std::vector<AutoAsset> sidekicks = manifest.Assets(AutoAssetCategory::Sidekicks);
        if (!sidekicks.empty()) {
            hit = sidekicks.front();
            has_hit = true;
        }
    }
    std::string sidekick_id = query;
    if (has_hit) sidekick_id = hit.Name.empty() ? hit.Id : hit.Name;
    if (sidekick_id.empty()) sidekick_id = "Sidekick_Default";

    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    GameplayModern::Instance().UpdateLoadoutSlot(account, "Sidekick", sidekick_id);
    GameplayModern::Instance().UpdateSidekickCosmetic(account, sidekick_id);
    const bool spawned = GameplayModern::Instance().SpawnSidekickActor(account);
    const SidekickCompanion state = GameplayModern::Instance().SidekickOf(account);

    auto& r = ReflectionResolver::Instance();
    if (r.IsInitialized()) {
        UObject* def = nullptr;
        if (has_hit) def = FindObjectLoose(EngineRefForAsset(hit));
        if (!def) def = FindObjectLoose(sidekick_id);
        if (def) {
            r.SetObjectProperty(pawn, "SidekickDefinition", def);
            r.SetObjectProperty(controller, "SidekickDefinition", def);
        }
        std::wstring wide = ProjectR::UE::WidenAscii(sidekick_id);
        FString fstr = ProjectR::UE::TempFString(wide);
        std::vector<FunctionArg> args;
        args.push_back(FunctionArg::Raw("SidekickId", &fstr, sizeof(FString)));
        args.push_back(FunctionArg::Raw("Sidekick", &fstr, sizeof(FString)));
        args.push_back(FunctionArg::Ptr("Owner", pawn));
        args.push_back(FunctionArg::Ptr("PlayerController", controller));
        r.CallFunction(controller, "SpawnSidekick", args);
        r.CallFunction(pawn, "SpawnSidekick", args);
    }
    std::ostringstream os;
    os << "spawnsidekick: active companion " << sidekick_id;
    if (state.Actor) os << " (actor attached)";
    else if (!spawned) os << " (registered offline; actor class not present in this build)";
    else os << " (registered; actor will follow on the next tick)";
    PrintOutput(controller, os.str());
    SetResult(true, os.str());
    return true;
}

// ---------------------------------------------------------------------------
// Movement / mechanics commands
// ---------------------------------------------------------------------------

bool Sandbox::CmdGiveWingsuit() {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "givewingsuit: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& manifest = AutoUpdateManifestStore::Instance();
    AutoAsset hit;
    bool has_hit = manifest.FindAsset(AutoAssetCategory::Abilities, "wingsuit", hit);
    if (!has_hit) {
        for (const AutoAsset& asset : manifest.Assets(AutoAssetCategory::Abilities)) {
            if (Contains(Lower(asset.Name), "glide") || Contains(Lower(asset.Name), "wingsuit")) {
                hit = asset;
                has_hit = true;
                break;
            }
        }
    }
    const std::string ability_name = has_hit && !hit.Name.empty() ? hit.Name : "Athena_Wingsuit";
    std::string template_id = has_hit && !hit.TemplateId.empty() ? hit.TemplateId
                                                                   : "AthenaAbility:" + ability_name;
    UObject* def = has_hit ? FindObjectLoose(EngineRefForAsset(hit)) : FindObjectLoose(ability_name);
    ProjectR::UE::GiveItemToController(controller, template_id, 1, 0);
    auto& r = ReflectionResolver::Instance();
    if (def) {
        r.CallFunction(controller, "GiveAbility", {FunctionArg::Ptr("Ability", def)});
        r.SetObjectProperty(pawn, "WingsuitAbility", def);
    }
    r.SetBoolProperty(pawn, "bHasWingsuit", true);
    r.SetBoolProperty(pawn, "bWingsuitEnabled", true);
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    GameplayModern::Instance().SetWingsuitAllowed(account, true);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        WingsuitGranted_ = true;
    }
    const std::string message = "givewingsuit: granted " + ability_name + " (" + template_id +
                                "); wingsuit flight enabled (use toggleglide)";
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdToggleGlide() {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "toggleglide: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& r = ReflectionResolver::Instance();
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    bool turning_on = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        GlideActive_ = !GlideActive_;
        turning_on = GlideActive_;
    }
    GameplayModern::Instance().SetWingsuitAllowed(account, true);
    std::vector<FunctionArg> args;
    args.push_back(FunctionArg::Bool("bEnabled", turning_on));
    args.push_back(FunctionArg::Bool("bNewState", turning_on));
    args.push_back(FunctionArg::Bool("bGliding", turning_on));
    args.push_back(FunctionArg::Ptr("PlayerController", controller));
    args.push_back(FunctionArg::Ptr("Pawn", pawn));
    if (turning_on) {
        const FVector location = ReadPawnLocationOr(pawn);
        const double altitude = std::max(1000.0, location.Z);
        GameplayModern::Instance().DeployWingsuit(account, altitude);
        for (UObject* target : {pawn, controller}) {
            if (!target) continue;
            r.SetBoolProperty(target, "bIsSkydiving", true);
            r.SetBoolProperty(target, "bIsParachuteOpen", true);
            r.SetBoolProperty(target, "bIsGliding", true);
            r.SetBoolProperty(target, "bIsWingsuiting", true);
            r.SetBoolProperty(target, "bGlideActive", true);
            r.CallFunction(target, "StartGliding", args);
            r.CallFunction(target, "DeployGlider", args);
            r.CallFunction(target, "Glide", args);
        }
    } else {
        GameplayModern::Instance().EndWingsuit(account);
        for (UObject* target : {pawn, controller}) {
            if (!target) continue;
            r.SetBoolProperty(target, "bIsSkydiving", false);
            r.SetBoolProperty(target, "bIsParachuteOpen", false);
            r.SetBoolProperty(target, "bIsGliding", false);
            r.SetBoolProperty(target, "bIsWingsuiting", false);
            r.SetBoolProperty(target, "bGlideActive", false);
            r.CallFunction(target, "StopGliding", args);
            r.CallFunction(target, "CloseParachute", args);
            r.CallFunction(target, "EndWingsuit", args);
        }
    }
    const std::string message = std::string("toggleglide: glider/skydive/wingsuit flight ") +
                                (turning_on ? "ON (bIsSkydiving/bIsParachuteOpen=true)" : "OFF");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdSpawnRebootVan() {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "spawnrebootvan: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    const FVector location = CrosshairLocation(controller, pawn, 450.0);
    if (!GameplayModern::Instance().SpawnRebootVan(location)) {
        SetResult(false, "spawnrebootvan: failed to spawn Reboot Van");
        return false;
    }
    const size_t count = GameplayModern::Instance().RebootVanCount();
    const size_t index = count > 0 ? count - 1 : 0;
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    const bool boarded = GameplayModern::Instance().BoardRebootVan(account, index);
    auto& r = ReflectionResolver::Instance();
    const std::vector<RebootVanState> vans = GameplayModern::Instance().RebootVans();
    UObject* actor = index < vans.size() ? vans[index].Actor : nullptr;
    if (actor) {
        r.SetBoolProperty(actor, "bDrivable", true);
        r.SetBoolProperty(actor, "bRebootVan", true);
        r.SetBoolProperty(actor, "bInteractionEnabled", true);
        std::vector<FunctionArg> args;
        args.push_back(FunctionArg::Ptr("Driver", pawn));
        args.push_back(FunctionArg::Ptr("DriverPawn", pawn));
        args.push_back(FunctionArg::Ptr("PlayerController", controller));
        args.push_back(FunctionArg::Ptr("Controller", controller));
        args.push_back(FunctionArg::Bool("bEnabled", true));
        r.CallFunction(actor, "SetDriver", args);
        r.CallFunction(actor, "ServerEnterVehicle", args);
        r.CallFunction(actor, "SetRebootVanEnabled", args);
        r.CallFunction(actor, "EnableRebootVan", args);
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        SpawnedVehicles_.push_back(actor);
    }
    const std::string message = "spawnrebootvan: spawned drivable Reboot Van #" + std::to_string(index) +
                                " at crosshair" + (boarded ? " (player seated; driving + squad reboot enabled)" : " (interaction enabled)");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdSpawnVehicle(const std::string& argument) {
    const std::string query = Trim(argument);
    if (query.empty()) {
        SetResult(false, "usage: spawnvehicle <VehicleName> (use spawnrebootvan for a Reboot Van)");
        return false;
    }
    if (Contains(Lower(query), "reboot")) return CmdSpawnRebootVan();
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "spawnvehicle: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& r = ReflectionResolver::Instance();
    auto& manifest = AutoUpdateManifestStore::Instance();
    AutoAsset hit;
    bool has_hit = manifest.FindAsset(AutoAssetCategory::Vehicles, query, hit);
    if (!has_hit) {
        std::vector<AutoAsset> vehicles = ScannedAssets(AutoAssetCategory::Vehicles);
        has_hit = FindInAssetList(vehicles, query, hit);
    }
    if (has_hit && Contains(Lower(hit.Name), "reboot")) return CmdSpawnRebootVan();

    std::vector<std::string> candidates;
    auto push = [&candidates](const std::string& value) {
        if (!value.empty() && std::find(candidates.begin(), candidates.end(), value) == candidates.end()) {
            candidates.push_back(value);
        }
    };
    if (has_hit) {
        push(hit.Path);
        push(hit.Name);
        push(hit.Id);
    }
    push(query);
    push("Fort" + query);
    push("Athena" + query);
    push("BP_" + query);
    push("FortAthenaVehicle");

    UObject* actor_class = nullptr;
    for (const std::string& candidate : candidates) {
        UObject* obj = FindObjectLoose(candidate);
        if (!obj) continue;
        const std::string cls = Lower(r.GetClassName(obj));
        if (cls == "class") {
            actor_class = obj;
            break;
        }
        if (Contains(cls, "vehicle")) {
            actor_class = r.GetClass(obj);
            if (actor_class) break;
        }
    }
    if (!actor_class) {
        for (const std::string& candidate : candidates) {
            if (UObject* cls = r.FindClass(candidate)) {
                actor_class = cls;
                break;
            }
        }
    }
    if (!actor_class) {
        SetResult(false, "spawnvehicle: vehicle class not found for '" + query + "' (not in manifest or GObjects)");
        return false;
    }
    UObject* world = r.GetWorld();
    if (!world) {
        SetResult(false, "spawnvehicle: not in-game (no UWorld)");
        return false;
    }
    const FVector location = CrosshairLocation(controller, pawn, 500.0);
    UObject* actor = ProjectR::UE::SpawnActorThroughWorld(world, actor_class, location, ProjectR::UE::FRotator{});
    if (!actor) {
        SetResult(false, "spawnvehicle: SpawnActor failed for " + r.GetObjectName(actor_class));
        return false;
    }
    r.SetBoolProperty(actor, "bDrivable", true);
    r.SetBoolProperty(actor, "bCanBeDriven", true);
    r.SetBoolProperty(actor, "bHasEngine", true);
    r.SetBoolProperty(actor, "bInteractionEnabled", true);
    const std::string vehicle_class_name = r.GetObjectName(actor_class);
    const size_t index = GameplayModern::Instance().RegisterVehicleActor(location, actor, false);
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    GameplayModern::Instance().BoardRebootVan(account, index);
    std::vector<FunctionArg> args;
    args.push_back(FunctionArg::Ptr("Driver", pawn));
    args.push_back(FunctionArg::Ptr("DriverPawn", pawn));
    args.push_back(FunctionArg::Ptr("PlayerController", controller));
    args.push_back(FunctionArg::Ptr("Controller", controller));
    args.push_back(FunctionArg::Bool("bEnabled", true));
    r.CallFunction(actor, "SetDriver", args);
    r.CallFunction(actor, "ServerEnterVehicle", args);
    r.CallFunction(actor, "TryEnterVehicle", args);
    r.CallFunction(actor, "SetCanBeDriven", args);
    r.CallFunction(controller, "ServerEnterVehicle", args);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        SpawnedVehicles_.push_back(actor);
    }
    const std::string message = "spawnvehicle: spawned drivable " + vehicle_class_name + " at crosshair (player seated; driving enabled)";
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdGiveSelfRevive() {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "giveselfrevive: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    auto& manifest = AutoUpdateManifestStore::Instance();
    AutoAsset hit;
    bool has_hit = manifest.FindAsset(AutoAssetCategory::Abilities, "selfrevive", hit);
    if (!has_hit) has_hit = manifest.FindAsset(AutoAssetCategory::Abilities, "self_revive", hit);
    if (!has_hit) {
        for (const AutoAsset& asset : manifest.Assets(AutoAssetCategory::Abilities)) {
            if (Contains(Lower(asset.Name), "revive")) {
                hit = asset;
                has_hit = true;
                break;
            }
        }
    }
    std::string ability_name = has_hit && !hit.Name.empty() ? hit.Name : "Athena_SelfRevive";
    if (ability_name.find("WID_") != std::string::npos || ability_name.find("Athena_SelfRevive") != std::string::npos) {
        ability_name = has_hit ? ability_name : "Athena_SelfRevive";
    }
    std::string template_id = has_hit && !hit.TemplateId.empty() ? hit.TemplateId
                                                                   : "AthenaAbility:" + ability_name;
    UObject* def = has_hit ? FindObjectLoose(EngineRefForAsset(hit)) : nullptr;
    bool granted = ProjectR::UE::GiveItemToController(controller, template_id, 1, 0);
    if (!granted) granted = ProjectR::UE::GiveItemToController(controller, "WID_Athena_SelfRevive", 1, 0);
    (void)granted;
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    GameplayModern::Instance().GrantSelfRevive(account);
    auto& r = ReflectionResolver::Instance();
    for (UObject* target : {pawn, controller}) {
        if (!target) continue;
        r.SetBoolProperty(target, "bHasSelfRevive", true);
        r.SetBoolProperty(target, "bSelfReviveAvailable", true);
        r.SetBoolProperty(target, "bSoloDBNOEnabled", true);
    }
    r.SetIntProperty(pawn, "SelfReviveCharges", 1);
    r.CallFunction(controller, "GiveAbility", {FunctionArg::Ptr("Ability", def)});
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        SelfReviveGranted_ = true;
    }
    const std::string message = "giveselfrevive: granted " + ability_name + " (" + template_id +
                                "); solo DBNO self-revive enabled (fatal damage enters DBNO instead of death)";
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

// ---------------------------------------------------------------------------
// Sandbox toggles
// ---------------------------------------------------------------------------

bool Sandbox::CmdToggleGod(const std::string& argument) {
    bool current = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        current = GodMode_;
    }
    bool next = false;
    if (!ParseToggle(argument, current, next)) {
        SetResult(false, "god: optional argument must be 0 or 1");
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        GodMode_ = next;
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    const bool has_player = FindLocalPlayer(controller, pawn);
    if (has_player) ApplyGodToPlayer(controller, pawn, next);
    const std::string message = std::string("god: ") + (next ? "ON" : "OFF") +
                                (has_player ? "" : " (no active player; applies on next tick)");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdToggleInfiniteAmmo(const std::string& argument) {
    bool current = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        current = InfiniteAmmo_;
    }
    bool next = false;
    if (!ParseToggle(argument, current, next)) {
        SetResult(false, "infammo: optional argument must be 0 or 1");
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        InfiniteAmmo_ = next;
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    const bool has_player = FindLocalPlayer(controller, pawn);
    if (has_player && next) RefillAmmo(controller, pawn, ActiveWeaponObjects(controller, pawn));
    const std::string message = std::string("infammo: ") + (next ? "ON (ammo refilled continuously)" : "OFF") +
                                (has_player ? "" : " (no active player; applies on next tick)");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdToggleInstantReload(const std::string& argument) {
    bool current = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        current = InstantReload_;
    }
    bool next = false;
    if (!ParseToggle(argument, current, next)) {
        SetResult(false, "instantreload: optional argument must be 0 or 1");
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        InstantReload_ = next;
    }
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    const bool has_player = FindLocalPlayer(controller, pawn);
    if (has_player) {
        std::vector<UObject*> weapons = ActiveWeaponObjects(controller, pawn);
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!weapons.empty()) ApplyModsToWeapons(weapons, WeaponMods_, InstantReload_, BaseStats_);
    }
    const std::string message = std::string("instantreload: ") + (next ? "ON" : "OFF") +
                                (has_player ? "" : " (no active player; applies on next tick)");
    PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdSetGravity(const std::string& argument) {
    double scale = 1.0;
    if (!ParseDoubleStrict(argument, scale) || !(scale >= 0.1 && scale <= 5.0)) {
        SetResult(false, "setgravity: scale must be a number from 0.1 to 5.0");
        return false;
    }
    std::ostringstream value;
    value << scale;
    const bool ok = GameModeManager::Instance().ApplyHostCommand("gravity", value.str());
    const std::string message = ok ? "setgravity: gravity scale = " + value.str()
                                   : "setgravity: failed to set gravity scale";
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (FindLocalPlayer(controller, pawn)) PrintOutput(controller, message);
    SetResult(ok, message);
    return ok;
}

bool Sandbox::CmdSkipToStorm(const std::string& argument) {
    int phase = 0;
    if (!ParseIntStrict(argument, phase) || phase < 1 || phase > 12) {
        SetResult(false, "skiptostorm: phase must be an integer from 1 to 12");
        return false;
    }
    const bool ok = GameModeManager::Instance().ApplyHostCommand("storm", std::to_string(phase));
    const MatchRuntime runtime = GameModeManager::Instance().Runtime();
    std::ostringstream os;
    os << "skiptostorm: phase " << runtime.StormPhase << " (radius " << static_cast<int>(runtime.StormRadius)
       << ", lateCircle=" << (runtime.LateCircle ? "1" : "0") << ")";
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (FindLocalPlayer(controller, pawn)) PrintOutput(controller, os.str());
    SetResult(ok, ok ? os.str() : "skiptostorm: failed");
    return ok;
}

bool Sandbox::CmdTimeScale(const std::string& argument) {
    double scale = 1.0;
    if (!ParseDoubleStrict(argument, scale) || !(scale >= 0.1 && scale <= 5.0)) {
        SetResult(false, "timescale: value must be a number from 0.1 to 5.0");
        return false;
    }
    GameModeManager::Instance().SetTimeScale(scale);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        TimeScale_ = scale;
    }
    std::ostringstream os;
    os << "timescale: " << scale;
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (FindLocalPlayer(controller, pawn)) PrintOutput(controller, os.str());
    SetResult(true, os.str());
    return true;
}

bool Sandbox::CmdBotsFreeze(const std::string& argument) {
    bool current = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        current = BotsFrozen_;
    }
    bool next = false;
    if (!ParseToggle(argument, current, next)) {
        SetResult(false, "botsfreeze: argument must be 0 or 1");
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        BotsFrozen_ = next;
    }
    const std::string message = std::string("botsfreeze: ") + (next ? "ON (bot ticks paused)" : "OFF (bot ticks resumed)");
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (FindLocalPlayer(controller, pawn)) PrintOutput(controller, message);
    SetResult(true, message);
    return true;
}

bool Sandbox::CmdPing(const std::string& argument) {
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!FindLocalPlayer(controller, pawn)) {
        SetResult(false, "ping: not in-game (no FortPlayerControllerAthena pawn)");
        return false;
    }
    const std::string order = Trim(argument).empty() ? "follow" : Trim(argument);
    const bool ok = NpcManager::Instance().IssueSquadPing(controller, order);
    const std::string message = ok ? "ping: follower order '" + order + "' accepted"
                                   : "ping: no hired follower accepted order '" + order + "' (use follow|hold|move here|attack|dismiss)";
    PrintOutput(controller, message);
    SetResult(ok, message);
    return ok;
}

// ---------------------------------------------------------------------------
// Tick: keeps toggles applied to the live pawn without hardcoded offsets
// ---------------------------------------------------------------------------

void Sandbox::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    bool god = false;
    bool infammo = false;
    bool instant_reload = false;
    bool self_revive = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        TickAccum_ += delta_seconds;
        if (TickAccum_ < 0.25) return;
        const double elapsed = TickAccum_;
        TickAccum_ = 0.0;
        (void)elapsed;
        god = GodMode_;
        infammo = InfiniteAmmo_;
        instant_reload = InstantReload_;
        self_revive = SelfReviveGranted_;
    }
    if (!god && !infammo && !instant_reload && !self_revive) return;
    UObject* controller = nullptr;
    UObject* pawn = nullptr;
    if (!ReflectionResolver::Instance().IsInitialized()) return;
    controller = FindLocalPlayerController(ReflectionResolver::Instance());
    if (!controller) return;
    pawn = ProjectR::UE::ControllerPawn(controller);
    if (god) ApplyGodToPlayer(controller, pawn, true);
    const std::vector<UObject*> weapons = ActiveWeaponObjects(controller, pawn);
    if (infammo) RefillAmmo(controller, pawn, weapons);
    if (instant_reload) {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!weapons.empty()) ApplyModsToWeapons(weapons, WeaponMods_, true, BaseStats_);
    }
    if (self_revive && controller) {
        const std::string account = ProjectR::UE::ControllerAccountId(controller);
        PlayerModernState state = GameplayModern::Instance().GetPlayer(account);
        if (!state.AllowSelfRevive || !state.SelfReviveDeviceGranted) {
            GameplayModern::Instance().GrantSelfRevive(account);
            state = GameplayModern::Instance().GetPlayer(account);
        }
        if (state.Dbno && !state.SelfReviving) {
            GameplayModern::Instance().StartSelfRevive(account);
            if (pawn) {
                auto& r = ReflectionResolver::Instance();
                r.SetBoolProperty(pawn, "bIsDBNO", true);
                r.SetBoolProperty(pawn, "bIsSelfReviving", true);
            }
        }
    }
}

} // namespace ProjectR::Server
