#include "auto_update_manifest.h"

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <utility>

namespace ProjectR::Server {

namespace {

namespace fs = std::filesystem;

std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string TrimCopy(std::string s) {
    size_t start = 0;
    while (start < s.size() && std::isspace(static_cast<unsigned char>(s[start]))) ++start;
    size_t end = s.size();
    while (end > start && std::isspace(static_cast<unsigned char>(s[end - 1]))) --end;
    return s.substr(start, end - start);
}

std::string EnvVar(const char* name) {
#ifdef _WIN32
    char buffer[2048]{};
    const DWORD length = GetEnvironmentVariableA(name, buffer, static_cast<DWORD>(sizeof(buffer)));
    if (length == 0 || length >= static_cast<DWORD>(sizeof(buffer))) return std::string();
    return std::string(buffer, length);
#else
    const char* value = std::getenv(name);
    return value ? std::string(value) : std::string();
#endif
}

std::string ReadFileText(const fs::path& path) {
    std::ifstream in(path, std::ios::binary);
    if (!in) return "";
    std::ostringstream ss;
    ss << in.rdbuf();
    return ss.str();
}

// ---------------------------------------------------------------------------
// Small JSON reader (objects, arrays, strings, numbers, booleans, null).
// ---------------------------------------------------------------------------

struct JsonValue {
    enum class Kind { Null, Bool, Number, String, Array, Object };
    Kind Type = Kind::Null;
    bool Bool = false;
    double Number = 0.0;
    std::string Text;
    std::vector<JsonValue> Items;
    std::vector<std::pair<std::string, JsonValue>> Fields;

    const JsonValue* Find(const std::string& key) const {
        if (Type != Kind::Object) return nullptr;
        for (const auto& field : Fields) {
            if (field.first == key) return &field.second;
        }
        return nullptr;
    }
};

class JsonReader {
public:
    explicit JsonReader(const std::string& text) : s_(text) {}

    bool Parse(JsonValue& out) {
        Skip();
        if (!Value(out, 0)) return false;
        Skip();
        return pos_ == s_.size();
    }

private:
    const std::string& s_;
    size_t pos_ = 0;

    void Skip() {
        while (pos_ < s_.size() &&
               (s_[pos_] == ' ' || s_[pos_] == '\t' || s_[pos_] == '\n' || s_[pos_] == '\r')) {
            ++pos_;
        }
    }

    bool Literal(const char* lit) {
        const size_t n = std::char_traits<char>::length(lit);
        if (s_.compare(pos_, n, lit) != 0) return false;
        pos_ += n;
        return true;
    }

    static void AppendUtf8(std::string& out, unsigned int cp) {
        if (cp <= 0x7F) {
            out.push_back(static_cast<char>(cp));
        } else if (cp <= 0x7FF) {
            out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        } else {
            out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
    }

    bool String(std::string& out) {
        if (pos_ >= s_.size() || s_[pos_] != '"') return false;
        ++pos_;
        out.clear();
        while (pos_ < s_.size()) {
            const char c = s_[pos_++];
            if (c == '"') return true;
            if (c != '\\') {
                out.push_back(c);
                continue;
            }
            if (pos_ >= s_.size()) return false;
            const char esc = s_[pos_++];
            switch (esc) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case '/': out.push_back('/'); break;
                case 'b': out.push_back('\b'); break;
                case 'f': out.push_back('\f'); break;
                case 'n': out.push_back('\n'); break;
                case 'r': out.push_back('\r'); break;
                case 't': out.push_back('\t'); break;
                case 'u': {
                    if (pos_ + 4 > s_.size()) return false;
                    unsigned int cp = 0;
                    for (int i = 0; i < 4; ++i) {
                        const char h = s_[pos_++];
                        cp <<= 4;
                        if (h >= '0' && h <= '9') cp |= static_cast<unsigned int>(h - '0');
                        else if (h >= 'a' && h <= 'f') cp |= static_cast<unsigned int>(h - 'a' + 10);
                        else if (h >= 'A' && h <= 'F') cp |= static_cast<unsigned int>(h - 'A' + 10);
                        else return false;
                    }
                    AppendUtf8(out, cp);
                    break;
                }
                default: return false;
            }
        }
        return false;
    }

    bool Number(JsonValue& out) {
        const size_t start = pos_;
        if (pos_ < s_.size() && (s_[pos_] == '-' || s_[pos_] == '+')) ++pos_;
        while (pos_ < s_.size()) {
            const char c = s_[pos_];
            if ((c >= '0' && c <= '9') || c == '.' || c == 'e' || c == 'E' || c == '-' || c == '+') {
                ++pos_;
            } else {
                break;
            }
        }
        if (pos_ == start) return false;
        out.Type = JsonValue::Kind::Number;
        out.Number = std::strtod(s_.substr(start, pos_ - start).c_str(), nullptr);
        return true;
    }

    bool Value(JsonValue& out, int depth) {
        if (depth > 32) return false;
        Skip();
        if (pos_ >= s_.size()) return false;
        const char c = s_[pos_];
        if (c == '{') {
            ++pos_;
            out.Type = JsonValue::Kind::Object;
            Skip();
            if (pos_ < s_.size() && s_[pos_] == '}') {
                ++pos_;
                return true;
            }
            while (true) {
                Skip();
                std::string key;
                if (!String(key)) return false;
                Skip();
                if (pos_ >= s_.size() || s_[pos_] != ':') return false;
                ++pos_;
                JsonValue value;
                if (!Value(value, depth + 1)) return false;
                out.Fields.emplace_back(std::move(key), std::move(value));
                Skip();
                if (pos_ >= s_.size()) return false;
                if (s_[pos_] == ',') {
                    ++pos_;
                    continue;
                }
                if (s_[pos_] == '}') {
                    ++pos_;
                    return true;
                }
                return false;
            }
        }
        if (c == '[') {
            ++pos_;
            out.Type = JsonValue::Kind::Array;
            Skip();
            if (pos_ < s_.size() && s_[pos_] == ']') {
                ++pos_;
                return true;
            }
            while (true) {
                JsonValue value;
                if (!Value(value, depth + 1)) return false;
                out.Items.push_back(std::move(value));
                Skip();
                if (pos_ >= s_.size()) return false;
                if (s_[pos_] == ',') {
                    ++pos_;
                    continue;
                }
                if (s_[pos_] == ']') {
                    ++pos_;
                    return true;
                }
                return false;
            }
        }
        if (c == '"') {
            out.Type = JsonValue::Kind::String;
            return String(out.Text);
        }
        if (Literal("true")) {
            out.Type = JsonValue::Kind::Bool;
            out.Bool = true;
            return true;
        }
        if (Literal("false")) {
            out.Type = JsonValue::Kind::Bool;
            out.Bool = false;
            return true;
        }
        if (Literal("null")) {
            out.Type = JsonValue::Kind::Null;
            return true;
        }
        return Number(out);
    }
};

std::string FieldText(const JsonValue& object, const char* key) {
    const JsonValue* value = object.Find(key);
    if (!value) return "";
    if (value->Type == JsonValue::Kind::String) return TrimCopy(value->Text);
    if (value->Type == JsonValue::Kind::Number) {
        std::ostringstream os;
        os << value->Number;
        return os.str();
    }
    return "";
}

std::string NameFromPath(const std::string& path) {
    if (path.empty()) return "";
    std::string tail = path;
    const size_t slash = tail.find_last_of("/\\");
    if (slash != std::string::npos) tail = tail.substr(slash + 1);
    const size_t dot = tail.find('.');
    if (dot != std::string::npos) tail = tail.substr(0, dot);
    if (tail.size() > 2 && tail.compare(tail.size() - 2, 2, "_C") == 0) {
        tail.resize(tail.size() - 2);
    }
    return tail;
}

void ParseAssetArray(const JsonValue* array, std::vector<AutoAsset>& out) {
    if (!array || array->Type != JsonValue::Kind::Array) return;
    for (const JsonValue& item : array->Items) {
        if (item.Type != JsonValue::Kind::Object) continue;
        AutoAsset asset;
        asset.Id = FieldText(item, "id");
        asset.Name = FieldText(item, "name");
        asset.Kind = FieldText(item, "kind");
        asset.TemplateId = FieldText(item, "templateId");
        if (asset.TemplateId.empty()) asset.TemplateId = FieldText(item, "template_id");
        asset.Path = FieldText(item, "path");
        asset.Source = FieldText(item, "source");
        if (asset.Name.empty()) asset.Name = NameFromPath(asset.Path);
        if (asset.Name.empty()) asset.Name = asset.Id;
        if (asset.Id.empty()) asset.Id = NameFromPath(asset.Path);
        if (asset.Id.empty()) asset.Id = asset.Name;
        if (asset.Name.empty() && asset.Path.empty()) continue;
        out.push_back(std::move(asset));
    }
}

bool ContainsIgnoreCase(const std::string& haystack, const std::string& needle) {
    if (needle.empty()) return true;
    return LowerCopy(haystack).find(LowerCopy(needle)) != std::string::npos;
}

bool MatchesAsset(const AutoAsset& asset, const std::string& query) {
    const std::string q = LowerCopy(TrimCopy(query));
    if (q.empty()) return true;
    const std::string lower_id = LowerCopy(asset.Id);
    const std::string lower_name = LowerCopy(asset.Name);
    const std::string lower_template = LowerCopy(asset.TemplateId);
    const std::string lower_path = LowerCopy(asset.Path);
    const std::string lower_kind = LowerCopy(asset.Kind);
    if (lower_id == q || lower_name == q || lower_template == q || lower_path == q) return true;
    if (lower_template.size() > q.size() + 1 && lower_template.compare(lower_template.size() - q.size(), q.size(), q) == 0) {
        return true;
    }
    return lower_id.find(q) != std::string::npos || lower_name.find(q) != std::string::npos ||
           lower_template.find(q) != std::string::npos || lower_path.find(q) != std::string::npos ||
           lower_kind.find(q) != std::string::npos;
}

} // namespace

const char* AutoCategoryName(AutoAssetCategory category) {
    switch (category) {
        case AutoAssetCategory::Weapons: return "weapons";
        case AutoAssetCategory::Bots: return "bots";
        case AutoAssetCategory::Bosses: return "bosses";
        case AutoAssetCategory::Vehicles: return "vehicles";
        case AutoAssetCategory::Sidekicks: return "sidekicks";
        case AutoAssetCategory::Abilities: return "abilities";
        case AutoAssetCategory::Cosmetics: return "cosmetics";
        case AutoAssetCategory::Passes: return "passes";
        case AutoAssetCategory::Storefront: return "storefront";
        case AutoAssetCategory::Count: break;
    }
    return "weapons";
}

bool ParseAutoCategory(const std::string& text, AutoAssetCategory& out) {
    std::string key = LowerCopy(TrimCopy(text));
    if (key == "weapon" || key == "weapons" || key == "wids" || key == "items" ||
        key == "gameplayweapons") {
        out = AutoAssetCategory::Weapons;
        return true;
    }
    if (key == "bot" || key == "bots" || key == "ai" || key == "aibots" ||
        key == "customizationdata") {
        out = AutoAssetCategory::Bots;
        return true;
    }
    if (key == "boss" || key == "bosses") {
        out = AutoAssetCategory::Bosses;
        return true;
    }
    if (key == "vehicle" || key == "vehicles" || key == "cars") {
        out = AutoAssetCategory::Vehicles;
        return true;
    }
    if (key == "sidekick" || key == "sidekicks" || key == "companion" || key == "companions" ||
        key == "pets") {
        out = AutoAssetCategory::Sidekicks;
        return true;
    }
    if (key == "ability" || key == "abilities" || key == "gameplayabilities") {
        out = AutoAssetCategory::Abilities;
        return true;
    }
    if (key == "cosmetic" || key == "cosmetics" || key == "skins" || key == "locker") {
        out = AutoAssetCategory::Cosmetics;
        return true;
    }
    if (key == "pass" || key == "passes" || key == "battlepass" || key == "season") {
        out = AutoAssetCategory::Passes;
        return true;
    }
    if (key == "storefront" || key == "shop" || key == "offers" || key == "offer" ||
        key == "bundles") {
        out = AutoAssetCategory::Storefront;
        return true;
    }
    return false;
}

std::vector<AutoAssetCategory> AllAutoCategories() {
    return {AutoAssetCategory::Weapons, AutoAssetCategory::Bots, AutoAssetCategory::Bosses,
            AutoAssetCategory::Vehicles, AutoAssetCategory::Sidekicks, AutoAssetCategory::Abilities,
            AutoAssetCategory::Cosmetics, AutoAssetCategory::Passes, AutoAssetCategory::Storefront};
}

size_t AutoUpdateManifest::Count(AutoAssetCategory category) const {
    return Categories[static_cast<size_t>(category)].size();
}

size_t AutoUpdateManifest::TotalCount() const {
    size_t total = 0;
    for (const auto& list : Categories) total += list.size();
    return total;
}

AutoAsset AutoUpdateManifestStore::BuiltinAsset(const char* id, const char* kind, const char* template_id) {
    AutoAsset asset;
    asset.Id = id ? id : "";
    asset.Name = asset.Id;
    asset.Kind = kind ? kind : "";
    asset.TemplateId = template_id ? template_id : "";
    asset.Source = "builtin";
    return asset;
}

std::vector<AutoAsset> AutoUpdateManifestStore::BuiltinAssets(AutoAssetCategory category) {
    std::vector<AutoAsset> out;
    switch (category) {
        case AutoAssetCategory::Weapons: {
            const char* ids[] = {
                "WID_Assault_Auto_Athena_Mythic", "WID_Shotgun_Combat_Athena_Legendary",
                "WID_Rifle_Assault_Athena_Epic", "WID_SMG_Compact_Athena_Uncommon",
                "WID_Pistol_HandCannon_Athena_Rare", "WID_Pistol_Default_Athena_Common",
                "WID_Pickaxe_Default", "WID_Midas_DualPistol_Athena_Mythic",
                "WID_Shotgun_Athena_Rare", "WID_Rifle_Assault_Athena_Uncommon",
            };
            for (const char* id : ids) {
                out.push_back(BuiltinAsset(id, "FortWeaponRangedItemDefinition",
                                           ("AthenaWeapon:" + std::string(id)).c_str()));
            }
            break;
        }
        case AutoAssetCategory::Bots: {
            const char* ids[] = {"CombatBot_Ch1", "Guard_IO", "Henchman_IO", "Husk_Default",
                                 "Husk_Smasher", "MistMonster_Default", "Hire_Combat", "Hire_Medic"};
            for (const char* id : ids) {
                out.push_back(BuiltinAsset(id, "FortAthenaAIBotCustomizationData"));
            }
            break;
        }
        case AutoAssetCategory::Bosses: {
            const char* ids[] = {
                "Boss_Midas", "Boss_Brutus", "Boss_Skye", "Boss_Meowscles", "Boss_Valeria",
                "Boss_Highcard", "Boss_Zeus", "Boss_Hades", "Boss_MegaloDon", "Boss_Shogun",
                "Boss_IceKing", "Boss_StormKing",
            };
            for (const char* id : ids) {
                out.push_back(BuiltinAsset(id, "FortAthenaAIBotCustomizationData"));
            }
            break;
        }
        case AutoAssetCategory::Vehicles: {
            const char* ids[] = {"Vehicle_SUV", "Vehicle_SportCar", "Vehicle_RebootVan",
                                 "Vehicle_Dirtbike", "Vehicle_Boar", "Vehicle_Mech"};
            for (const char* id : ids) {
                out.push_back(BuiltinAsset(id, "FortAthenaVehicle"));
            }
            break;
        }
        case AutoAssetCategory::Sidekicks: {
            const char* ids[] = {"Sidekick_Default", "Sidekick_Athena_Dog", "Sidekick_Athena_Cat"};
            for (const char* id : ids) {
                out.push_back(BuiltinAsset(id, "FortSidekick"));
            }
            break;
        }
        case AutoAssetCategory::Abilities: {
            out.push_back(BuiltinAsset("Athena_Wingsuit", "FortGameplayAbility",
                                       "AthenaAbility:Athena_Wingsuit"));
            out.push_back(BuiltinAsset("Athena_SelfRevive", "FortGameplayAbility",
                                       "AthenaAbility:Athena_SelfRevive"));
            out.push_back(BuiltinAsset("Athena_RebootVan", "FortGameplayAbility",
                                       "AthenaAbility:Athena_RebootVan"));
            break;
        }
        case AutoAssetCategory::Cosmetics:
        case AutoAssetCategory::Passes:
        case AutoAssetCategory::Storefront:
        case AutoAssetCategory::Count:
            break;
    }
    return out;
}

std::string AutoUpdateManifestStore::ExecutableDir() {
#ifdef _WIN32
    char path[MAX_PATH]{};
    const DWORD len = GetModuleFileNameA(nullptr, path, static_cast<DWORD>(sizeof(path)));
    if (len == 0 || len >= static_cast<DWORD>(sizeof(path))) return "";
    const std::string full(path, len);
    const size_t slash = full.find_last_of("\\/");
    return slash == std::string::npos ? "" : full.substr(0, slash);
#else
    std::error_code ec;
    const fs::path exe = fs::read_symlink("/proc/self/exe", ec);
    if (ec) return "";
    return exe.parent_path().string();
#endif
}

std::vector<std::string> AutoUpdateManifestStore::CandidatePaths(const std::string& base_dir) {
    std::vector<std::string> candidates;
    auto add = [&candidates](const fs::path& path) {
        if (path.empty()) return;
        const std::string normalized = path.lexically_normal().string();
        if (normalized.empty()) return;
        const std::string lower = LowerCopy(normalized);
        for (const std::string& existing : candidates) {
            if (LowerCopy(existing) == lower) return;
        }
        candidates.push_back(normalized);
    };

    const std::string env_path = TrimCopy(EnvVar("PROJECTR_AUTO_UPDATE_MANIFEST"));
    if (!env_path.empty()) add(fs::path(env_path));

    std::error_code ec;
    const fs::path cwd = fs::current_path(ec);
    if (!ec) {
        add(cwd / "data" / "auto_update_manifest.json");
        add(cwd / "ProjectR_Data" / "auto_update_manifest.json");
    }
    std::string base = TrimCopy(base_dir);
    if (base.empty()) base = ExecutableDir();
    if (!base.empty()) {
        const fs::path base_path(base);
        add(base_path / "data" / "auto_update_manifest.json");
        add(base_path / "ProjectR_Data" / "auto_update_manifest.json");
        add(base_path.parent_path() / "data" / "auto_update_manifest.json");
        add(base_path.parent_path() / "ProjectR_Data" / "auto_update_manifest.json");
    }
    return candidates;
}

bool AutoUpdateManifestStore::ParseManifestJson(const std::string& json, AutoUpdateManifest& out) {
    JsonValue root;
    JsonReader reader(json);
    if (!reader.Parse(root) || root.Type != JsonValue::Kind::Object) return false;

    AutoUpdateManifest manifest;
    if (const JsonValue* schema = root.Find("schema")) {
        if (schema->Type == JsonValue::Kind::Number) manifest.Schema = static_cast<int>(schema->Number);
    }
    manifest.UpdatedAt = FieldText(root, "updatedAt");
    manifest.BuildVersion = FieldText(root, "buildVersion");
    if (const JsonValue* keys = root.Find("aesKeyCount")) {
        if (keys->Type == JsonValue::Kind::Number) manifest.AesKeyCount = static_cast<int>(keys->Number);
    }
    ParseAssetArray(root.Find("cosmetics"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Cosmetics)]);
    ParseAssetArray(root.Find("passes"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Passes)]);
    ParseAssetArray(root.Find("storefront"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Storefront)]);
    if (const JsonValue* gameplay = root.Find("gameplay")) {
        if (gameplay->Type == JsonValue::Kind::Object) {
            ParseAssetArray(gameplay->Find("weapons"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Weapons)]);
            ParseAssetArray(gameplay->Find("bots"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Bots)]);
            ParseAssetArray(gameplay->Find("bosses"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Bosses)]);
            ParseAssetArray(gameplay->Find("vehicles"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Vehicles)]);
            ParseAssetArray(gameplay->Find("sidekicks"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Sidekicks)]);
            ParseAssetArray(gameplay->Find("abilities"), manifest.Categories[static_cast<size_t>(AutoAssetCategory::Abilities)]);
        }
    }
    manifest.Loaded = true;
    out = std::move(manifest);
    return true;
}

AutoUpdateManifestStore& AutoUpdateManifestStore::Instance() {
    static AutoUpdateManifestStore inst;
    return inst;
}

void AutoUpdateManifestStore::SetBaseDir(const std::string& dir) {
    std::lock_guard<std::mutex> lock(Mutex_);
    BaseDir_ = dir;
    LastWriteTicks_ = 0;
    LastSize_ = 0;
}

void AutoUpdateManifestStore::Clear() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Manifest_ = AutoUpdateManifest{};
    LastWriteTicks_ = 0;
    LastSize_ = 0;
}

bool AutoUpdateManifestStore::ReloadFromJson(const std::string& json, const std::string& source) {
    AutoUpdateManifest manifest;
    if (!ParseManifestJson(json, manifest)) return false;
    manifest.Loaded = true;
    manifest.SourcePath = source;
    std::lock_guard<std::mutex> lock(Mutex_);
    Manifest_ = std::move(manifest);
    LastWriteTicks_ = 0;
    LastSize_ = 0;
    return true;
}

bool AutoUpdateManifestStore::ReloadFromFile(const std::string& path) {
    std::error_code ec;
    const fs::path file(path);
    if (!fs::is_regular_file(file, ec)) return false;
    const std::string body = ReadFileText(file);
    if (body.empty()) return false;
    AutoUpdateManifest manifest;
    if (!ParseManifestJson(body, manifest)) return false;
    manifest.Loaded = true;
    manifest.SourcePath = path;
    long long ticks = 0;
    uintmax_t size = body.size();
    const auto write_time = fs::last_write_time(file, ec);
    if (!ec) ticks = static_cast<long long>(write_time.time_since_epoch().count());
    std::lock_guard<std::mutex> lock(Mutex_);
    Manifest_ = std::move(manifest);
    LastWriteTicks_ = ticks;
    LastSize_ = size;
    return true;
}

bool AutoUpdateManifestStore::Reload() {
    std::string base;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        base = BaseDir_;
    }
    for (const std::string& candidate : CandidatePaths(base)) {
        if (ReloadFromFile(candidate)) return true;
    }
    return false;
}

void AutoUpdateManifestStore::EnsureFresh() const {
    std::string current_path;
    long long known_ticks = 0;
    uintmax_t known_size = 0;
    bool loaded = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        current_path = Manifest_.SourcePath;
        known_ticks = LastWriteTicks_;
        known_size = LastSize_;
        loaded = Manifest_.Loaded;
    }
    if (!loaded || current_path.empty()) {
        // Try a first load if nothing is loaded yet.
        std::string base;
        {
            std::lock_guard<std::mutex> lock(Mutex_);
            base = BaseDir_;
        }
        for (const std::string& candidate : CandidatePaths(base)) {
            std::error_code ec;
            if (!fs::is_regular_file(candidate, ec)) continue;
            const std::string body = ReadFileText(candidate);
            if (body.empty()) continue;
            AutoUpdateManifest manifest;
            if (!ParseManifestJson(body, manifest)) continue;
            manifest.Loaded = true;
            manifest.SourcePath = candidate;
            long long ticks = 0;
            const auto write_time = fs::last_write_time(candidate, ec);
            if (!ec) ticks = static_cast<long long>(write_time.time_since_epoch().count());
            std::lock_guard<std::mutex> lock(Mutex_);
            Manifest_ = std::move(manifest);
            LastWriteTicks_ = ticks;
            LastSize_ = body.size();
            break;
        }
        return;
    }

    std::error_code ec;
    const fs::path file(current_path);
    if (!fs::is_regular_file(file, ec)) return;
    const auto write_time = fs::last_write_time(file, ec);
    const long long ticks = ec ? 0 : static_cast<long long>(write_time.time_since_epoch().count());
    const uintmax_t size = fs::file_size(file, ec);
    if (!ec && ticks == known_ticks && size == known_size) return;
    // File changed on disk: reload it in place.
    const std::string body = ReadFileText(file);
    if (body.empty()) return;
    AutoUpdateManifest manifest;
    if (!ParseManifestJson(body, manifest)) return;
    manifest.Loaded = true;
    manifest.SourcePath = current_path;
    std::lock_guard<std::mutex> lock(Mutex_);
    Manifest_ = std::move(manifest);
    LastWriteTicks_ = ticks;
    LastSize_ = size;
}

AutoUpdateManifest AutoUpdateManifestStore::Snapshot() const {
    EnsureFresh();
    std::lock_guard<std::mutex> lock(Mutex_);
    return Manifest_;
}

std::string AutoUpdateManifestStore::ManifestPath() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Manifest_.SourcePath;
}

bool AutoUpdateManifestStore::Loaded() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Manifest_.Loaded;
}

std::vector<AutoAsset> AutoUpdateManifestStore::RawAssets(AutoAssetCategory category) const {
    EnsureFresh();
    std::lock_guard<std::mutex> lock(Mutex_);
    return Manifest_.Categories[static_cast<size_t>(category)];
}

std::vector<AutoAsset> AutoUpdateManifestStore::Assets(AutoAssetCategory category) const {
    std::vector<AutoAsset> out = RawAssets(category);
    if (out.empty()) out = BuiltinAssets(category);
    return out;
}

std::vector<std::string> AutoUpdateManifestStore::AssetNames(AutoAssetCategory category,
                                                             const std::string& filter) const {
    std::vector<std::string> names;
    const std::string needle = LowerCopy(TrimCopy(filter));
    for (const AutoAsset& asset : Assets(category)) {
        if (!needle.empty() && !ContainsIgnoreCase(asset.Name, needle) &&
            !ContainsIgnoreCase(asset.Path, needle) && !ContainsIgnoreCase(asset.Id, needle) &&
            !ContainsIgnoreCase(asset.TemplateId, needle)) {
            continue;
        }
        const std::string& name = asset.Name.empty() ? asset.Id : asset.Name;
        if (name.empty()) continue;
        if (std::find(names.begin(), names.end(), name) == names.end()) names.push_back(name);
    }
    return names;
}

bool AutoUpdateManifestStore::FindAsset(AutoAssetCategory category, const std::string& query,
                                        AutoAsset& out) const {
    const std::string q = TrimCopy(query);
    if (q.empty()) return false;
    const std::vector<AutoAsset> assets = RawAssets(category);
    // Prefer exact id / name / template matches before substring matches.
    for (const AutoAsset& asset : assets) {
        const std::string ql = LowerCopy(q);
        if (LowerCopy(asset.Id) == ql || LowerCopy(asset.Name) == ql ||
            LowerCopy(asset.TemplateId) == ql || LowerCopy(asset.Path) == ql) {
            out = asset;
            return true;
        }
    }
    for (const AutoAsset& asset : assets) {
        if (MatchesAsset(asset, q)) {
            out = asset;
            return true;
        }
    }
    if (assets.empty()) {
        for (const AutoAsset& asset : BuiltinAssets(category)) {
            if (MatchesAsset(asset, q)) {
                out = asset;
                return true;
            }
        }
    }
    return false;
}

bool AutoUpdateManifestStore::FindAssetAny(const std::vector<AutoAssetCategory>& categories,
                                           const std::string& query, AutoAsset& out) const {
    for (AutoAssetCategory category : categories) {
        if (FindAsset(category, query, out)) return true;
    }
    return false;
}

} // namespace ProjectR::Server
