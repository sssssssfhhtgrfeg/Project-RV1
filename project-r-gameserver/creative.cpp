#include "creative.h"

#include "gamemodes.h"
#include "playlist_registry.h"
#include "rewards.h"
#include "ue_helpers.h"

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace ProjectR::Server {

namespace {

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
                if (c < 0x20) {
                    out += ' ';
                } else {
                    out.push_back(static_cast<char>(c));
                }
        }
    }
    return out;
}

std::string ExtractJsonString(const std::string& json, const std::string& key, size_t start = 0) {
    const std::string needle = "\"" + key + "\"";
    size_t pos = json.find(needle, start);
    if (pos == std::string::npos) return "";
    pos = json.find(':', pos + needle.size());
    if (pos == std::string::npos) return "";
    pos = json.find('"', pos);
    if (pos == std::string::npos) return "";
    std::string out;
    for (size_t i = pos + 1; i < json.size(); ++i) {
        const char c = json[i];
        if (c == '\\' && i + 1 < json.size()) {
            out.push_back(json[++i]);
            continue;
        }
        if (c == '"') break;
        out.push_back(c);
    }
    return out;
}

bool ExtractJsonNumber(const std::string& json, const std::string& key, size_t start, double& out) {
    const std::string needle = "\"" + key + "\"";
    size_t pos = json.find(needle, start);
    if (pos == std::string::npos) return false;
    pos = json.find(':', pos + needle.size());
    if (pos == std::string::npos) return false;
    ++pos;
    while (pos < json.size() && (json[pos] == ' ' || json[pos] == '\t')) ++pos;
    char* end = nullptr;
    const double value = std::strtod(json.c_str() + pos, &end);
    if (end == json.c_str() + pos) return false;
    out = value;
    return true;
}

std::string IslandFileFor(const std::string& directory, const std::string& code) {
    namespace fs = std::filesystem;
    fs::path p(directory);
    if (p.filename() != "creative_islands") p /= "creative_islands";
    p /= (code + ".json");
    return p.string();
}

} // namespace

CreativeManager& CreativeManager::Instance() {
    static CreativeManager inst;
    return inst;
}

void CreativeManager::Initialize() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Initialized_) return;
    Initialized_ = true;

    auto& registry = PlaylistRegistry::Instance();
    Playsets_ = registry.AssetsByKind("FortPlaysetItemDefinition");
    // Fallback playset gallery when the mounted build exposes no playsets yet.
    if (Playsets_.empty()) {
        Playsets_ = {
            "PID_Playset_FlatGrass", "PID_Playset_ZoneWars", "PID_Playset_Boxfight",
            "PID_Playset_PropTown", "PID_Playset_Deathrun", "PID_Playset_CreativeHub",
        };
    }
    char code[128]{};
    const DWORD len = GetEnvironmentVariableA("PROJECTR_CREATIVE_ISLAND", code, static_cast<DWORD>(sizeof(code)));
    if (len > 0 && len < static_cast<DWORD>(sizeof(code))) IslandCode_ = code;
    Actors_.clear();
    Revision_ = 0;
    Dirty_ = false;
}

void CreativeManager::ResetForMatch() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Actors_.clear();
    Revision_ = 0;
    Dirty_ = false;
    AutoSaveTimer_ = 0.0;
    NextActorId_ = 1;
}

bool CreativeManager::GrantCreativePhone(ProjectR::UE::UObject* player_controller) {
    if (!player_controller) return false;
    const auto rules = GameModeManager::Instance().CurrentRules();
    if (!rules.Creative && !rules.CreativePhone) return false;
    return ProjectR::UE::GiveItemToController(player_controller, "WID_CreativeTool", 1, 0);
}

std::vector<std::string> CreativeManager::AvailablePlaysets() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Playsets_;
}

bool CreativeManager::LoadPlayset(const std::string& playset_id_or_name, const FVector& origin) {
    if (playset_id_or_name.empty()) return false;
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    ProjectR::UE::UObject* playset = nullptr;
    if (r.IsInitialized()) {
        playset = r.FindObject(playset_id_or_name);
        if (!playset) playset = r.FindObject("Default__" + playset_id_or_name);
    }

    // Load through the playset item definition when the engine exposes it.
    if (playset && r.IsInitialized()) {
        ProjectR::UE::UObject* world = r.GetWorld();
        if (world) {
            std::vector<ProjectR::UE::FunctionArg> args;
            args.push_back(ProjectR::UE::FunctionArg::Ptr("Playset", playset));
            args.push_back(ProjectR::UE::FunctionArg::Ptr("PlaysetItemDefinition", playset));
            args.push_back(ProjectR::UE::FunctionArg::Raw("Location", &origin, sizeof(FVector)));
            r.CallFunction(world, "LoadPlayset", args);
            r.CallFunction(world, "SpawnPlayset", args);
        }
    }

    std::lock_guard<std::mutex> lock(Mutex_);
    CreativePlacedActor anchor;
    anchor.Id = "playset_" + std::to_string(NextActorId_++);
    anchor.AssetPath = playset ? r.GetObjectPath(playset) : playset_id_or_name;
    anchor.DeviceClass = "PlaysetAnchor";
    anchor.Location = origin;
    anchor.PropertiesJson = "{\"playset\":\"" + JsonEscape(playset_id_or_name) + "\"}";
    Actors_.push_back(std::move(anchor));
    ++Revision_;
    Dirty_ = true;
    return true;
}

bool CreativeManager::OpenPlaysetPortal(ProjectR::UE::UObject* player_controller,
                                        const std::string& playset_name, const FVector& origin) {
    if (!LoadPlayset(playset_name, origin)) return false;
    if (player_controller) {
        auto& r = ProjectR::UE::ReflectionResolver::Instance();
        std::vector<ProjectR::UE::FunctionArg> args;
        args.push_back(ProjectR::UE::FunctionArg::Ptr("PlayerController", player_controller));
        r.CallFunction(player_controller, "LoadPlaysetByName", args);
        r.CallFunction(player_controller, "ServerLoadPlayset", args);
    }
    return true;
}

ProjectR::UE::UObject* CreativeManager::SpawnBuildingActorReflected(const CreativePlacedActor& actor) {
    auto& r = ProjectR::UE::ReflectionResolver::Instance();
    if (!r.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = r.GetWorld();
    if (!world) return nullptr;
    ProjectR::UE::UObject* cls = r.FindClass("BuildingActor");
    if (!cls) cls = r.FindClass("FortBuildingActor");
    if (!cls) return nullptr;
    return ProjectR::UE::SpawnActorThroughWorld(world, cls, actor.Location, actor.Rotation);
}

bool CreativeManager::SpawnPlacedActor(const CreativePlacedActor& actor) {
    if (actor.AssetPath.empty() && actor.DeviceClass.empty()) return false;
    ProjectR::UE::UObject* spawned = SpawnBuildingActorReflected(actor);
    std::lock_guard<std::mutex> lock(Mutex_);
    CreativePlacedActor stored = actor;
    if (stored.Id.empty()) stored.Id = "actor_" + std::to_string(NextActorId_++);
    stored.DeviceClass = actor.DeviceClass.empty() ? "BuildingActor" : actor.DeviceClass;
    Actors_.push_back(stored);
    ++Revision_;
    Dirty_ = true;
    (void)spawned;
    return true;
}

bool CreativeManager::RegisterBuildingActor(const std::string& asset_path, const FVector& location,
                                            const FRotator& rotation, const FVector& scale,
                                            const std::string& properties_json) {
    CreativePlacedActor actor;
    actor.AssetPath = asset_path;
    actor.Location = location;
    actor.Rotation = rotation;
    actor.Scale = scale;
    actor.PropertiesJson = properties_json;
    const std::string lower = ProjectR::UE::LowerCopy(asset_path);
    const bool is_device = lower.find("device") != std::string::npos ||
                           lower.find("props_") != std::string::npos ||
                           lower.find("trap") != std::string::npos ||
                           lower.find("vehicle") != std::string::npos;
    actor.DeviceClass = is_device ? "CreativeDevice" : "BuildingActor";
    return SpawnPlacedActor(actor);
}

size_t CreativeManager::PlacedCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Actors_.size();
}

std::vector<CreativePlacedActor> CreativeManager::PlacedActors() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Actors_;
}

void CreativeManager::MarkDirty() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Dirty_ = true;
    ++Revision_;
}

void CreativeManager::Tick(double delta_seconds) {
    bool should_save = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!Dirty_) return;
        AutoSaveTimer_ += delta_seconds;
        // Auto-save every 30 seconds of play and any time the creative session ends.
        should_save = AutoSaveTimer_ >= 30.0 ||
                      GameModeManager::Instance().CurrentRules().Creative == false;
        if (should_save) AutoSaveTimer_ = 0.0;
    }
    if (should_save) {
        SaveIslandToBackend();
        std::lock_guard<std::mutex> lock(Mutex_);
        Dirty_ = false;
    }
}

std::string CreativeManager::SaveIslandJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream os;
    os << "{";
    os << "\"islandCode\":\"" << JsonEscape(IslandCode_) << "\",";
    os << "\"title\":\"Project R Island " << JsonEscape(IslandCode_) << "\",";
    os << "\"description\":\"Saved by the Project R game server.\",";
    os << "\"creator\":\"ProjectR_OfflineUser\",";
    os << "\"maxPlayers\":16,";
    os << "\"mode\":\"creative\",";
    os << "\"placedActors\":[";
    bool first = true;
    for (const auto& a : Actors_) {
        if (!first) os << ",";
        first = false;
        os << "{\"id\":\"" << JsonEscape(a.Id) << "\",\"assetPath\":\"" << JsonEscape(a.AssetPath)
           << "\",\"deviceClass\":\"" << JsonEscape(a.DeviceClass) << "\",\"location\":{\"x\":"
           << a.Location.X << ",\"y\":" << a.Location.Y << ",\"z\":" << a.Location.Z << "},\"rotation\":{"
           << "\"pitch\":" << a.Rotation.Pitch << ",\"yaw\":" << a.Rotation.Yaw << ",\"roll\":"
           << a.Rotation.Roll << "},\"scale\":{\"x\":" << a.Scale.X << ",\"y\":" << a.Scale.Y
           << ",\"z\":" << a.Scale.Z << "},\"properties\":"
           << (a.PropertiesJson.empty() ? std::string("{}") : a.PropertiesJson) << "}";
    }
    os << "],\"devices\":[";
    first = true;
    for (const auto& a : Actors_) {
        if (a.DeviceClass != "CreativeDevice") continue;
        if (!first) os << ",";
        first = false;
        os << "{\"id\":\"" << JsonEscape(a.Id) << "\",\"deviceClass\":\"" << JsonEscape(a.DeviceClass)
           << "\",\"properties\":"
           << (a.PropertiesJson.empty() ? std::string("{}") : a.PropertiesJson) << "}";
    }
    os << "],\"metadata\":{\"revision\":" << Revision_ << ",\"source\":\"project-r-gameserver\"}}";
    return os.str();
}

bool CreativeManager::LoadIslandJson(const std::string& json) {
    if (json.find("placedActors") == std::string::npos && json.find("actors") == std::string::npos) {
        return false;
    }
    const std::string code = ExtractJsonString(json, "islandCode");
    std::vector<CreativePlacedActor> loaded;
    // Walk each placed actor object.
    size_t pos = 0;
    while (true) {
        pos = json.find("\"assetPath\"", pos);
        if (pos == std::string::npos) break;
        const size_t obj_start = json.rfind('{', pos);
        const size_t obj_end = json.find('}', pos);
        if (obj_start == std::string::npos || obj_end == std::string::npos) break;
        const std::string chunk = json.substr(obj_start, obj_end - obj_start + 1);
        CreativePlacedActor a;
        a.AssetPath = ExtractJsonString(chunk, "assetPath");
        a.Id = ExtractJsonString(chunk, "id");
        a.DeviceClass = ExtractJsonString(chunk, "deviceClass");
        a.Location.X = 0; a.Location.Y = 0; a.Location.Z = 0;
        a.Rotation.Pitch = 0; a.Rotation.Yaw = 0; a.Rotation.Roll = 0;
        a.Scale = FVector(1, 1, 1);
        ExtractJsonNumber(chunk, "x", 0, a.Location.X);
        ExtractJsonNumber(chunk, "y", 0, a.Location.Y);
        ExtractJsonNumber(chunk, "z", 0, a.Location.Z);
        ExtractJsonNumber(chunk, "pitch", 0, a.Rotation.Pitch);
        ExtractJsonNumber(chunk, "yaw", 0, a.Rotation.Yaw);
        ExtractJsonNumber(chunk, "roll", 0, a.Rotation.Roll);
        if (a.DeviceClass.empty()) a.DeviceClass = "BuildingActor";
        loaded.push_back(std::move(a));
        pos = obj_end + 1;
    }
    if (loaded.empty() && code.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!code.empty()) IslandCode_ = code;
    Actors_ = std::move(loaded);
    ++Revision_;
    Dirty_ = false;
    for (const auto& a : Actors_) SpawnBuildingActorReflected(a);
    return true;
}

bool CreativeManager::SaveIslandToBackend(const std::string& island_code) {
    std::string code;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        code = island_code.empty() ? IslandCode_ : island_code;
        if (code.empty()) code = "projectr-island";
    }
    const std::string body = SaveIslandJson();
    const std::string path = "/fortnite/api/game/v2/creative/island/" + code + "/save";
    return RewardReporter::Instance().PostJson(path, body);
}

bool CreativeManager::WriteLocalSave(const std::string& directory) {
    if (directory.empty()) return false;
    const std::string file = IslandFileFor(directory, IslandCode());
    try {
        std::filesystem::create_directories(std::filesystem::path(file).parent_path());
        std::ofstream out(file, std::ios::binary | std::ios::trunc);
        if (!out) return false;
        out << SaveIslandJson();
        return out.good();
    } catch (...) {
        return false;
    }
}

bool CreativeManager::LoadLocalSave(const std::string& directory) {
    if (directory.empty()) return false;
    std::ifstream in(IslandFileFor(directory, IslandCode_), std::ios::binary);
    if (!in) return false;
    std::ostringstream ss;
    ss << in.rdbuf();
    return LoadIslandJson(ss.str());
}

std::string CreativeManager::IslandCode() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return IslandCode_;
}

void CreativeManager::SetIslandCode(const std::string& code) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!code.empty()) IslandCode_ = code;
}

uint64_t CreativeManager::Revision() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Revision_;
}

std::string CreativeManager::Describe() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream os;
    os << "{\"islandCode\":\"" << JsonEscape(IslandCode_) << "\",\"revision\":" << Revision_
       << ",\"placedActors\":" << Actors_.size() << ",\"playsets\":" << Playsets_.size() << "}";
    return os.str();
}

} // namespace ProjectR::Server
