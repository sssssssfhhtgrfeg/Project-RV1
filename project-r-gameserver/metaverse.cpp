#include "metaverse.h"

#include "gamemodes.h"
#include "playlist_registry.h"
#include "rewards.h"
#include "ue_helpers.h"

#include <algorithm>
#include <cmath>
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
                if (c < 0x20) out += ' ';
                else out.push_back(static_cast<char>(c));
        }
    }
    return out;
}

struct LegoRecipe {
    const char* Name;
    int64_t Bricks;
    int Level;
};

const LegoRecipe kLegoRecipes[] = {
    {"Wooden Sword", 3, 1}, {"Stone Pickaxe", 4, 1}, {"Torch", 2, 1},
    {"Wooden Wall", 2, 1}, {"Stone Wall", 3, 1}, {"Crafting Bench", 8, 1},
    {"Stone Sword", 5, 2}, {"Iron Pickaxe", 6, 2}, {"Campfire", 4, 1},
    {"Glider", 6, 2}, {"Village Plaza", 20, 3}, {"Ballista", 12, 3},
    {"Metal Sword", 8, 3}, {"Iron Wall", 5, 2}, {"Oven", 6, 2},
    {"Furnace", 10, 2}, {"Toy Box", 6, 2}, {"Spinning Dancer", 15, 3},
};

struct SongEntry {
    const char* Name;
    double Length;
};

const SongEntry kFestivalSongs[] = {
    {"Project R Anthem", 180.0}, {"Sunny Day Jam", 165.0}, {"Neon Sprint", 200.0},
    {"Storm Chaser", 190.0}, {"Brick by Brick", 175.0}, {"Coral Chorus", 210.0},
    {"Zero Build Bass", 185.0},
};

const char* kJamLoops[] = {
    "Drum Kit A", "Drum Kit B", "Bass A", "Bass B", "Lead A", "Lead B",
    "Synth Pad", "Vocal Chops", "Guitar Riff", "Keytar Hook",
};

double SnapToGrid(double value, double grid) {
    if (grid <= 0.0) return value;
    return std::round(value / grid) * grid;
}

} // namespace

MetaverseManager& MetaverseManager::Instance() {
    static MetaverseManager inst;
    return inst;
}

void MetaverseManager::Initialize() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Initialized_) return;
    Initialized_ = true;
    Lego_ = LegoWorldState{};
    Lego_.Villagers = {
        {"Brite", "Farmer", "Village Plaza", 70.0},
        {"Moss", "Lumberjack", "Lumber Mill", 65.0},
        {"Flint", "Miner", "", 60.0},
    };
    Lego_.Jobs = {"Farmer", "Lumberjack", "Miner", "Guard", "Cook", "Blacksmith"};
    Lego_.Housing = {"Village Plaza", "Lumber Mill", "Stone Cabin", "Grassland House", "Brick Bay Loft"};
    Lego_.CreatureCount = 6;
    Festival_ = FestivalState{};
    Ballistic_ = BallisticState{};
    Cars_.clear();
    Active_ = MetaverseExperience::None;
}

void MetaverseManager::Reset() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Active_ = MetaverseExperience::None;
    Festival_ = FestivalState{};
    Ballistic_ = BallisticState{};
    Cars_.clear();
    Lego_ = LegoWorldState{};
    Lego_.Villagers = {
        {"Brite", "Farmer", "Village Plaza", 70.0},
        {"Moss", "Lumberjack", "Lumber Mill", 65.0},
        {"Flint", "Miner", "", 60.0},
    };
    Lego_.Jobs = {"Farmer", "Lumberjack", "Miner", "Guard", "Cook", "Blacksmith"};
    Lego_.CreatureCount = 6;
}

MetaverseExperience MetaverseManager::ExperienceForPlaylist(const std::string& playlist_id) {
    const auto rules = BuildRulesForPlaylist(playlist_id);
    if (rules.MetaverseKind == "lego_odyssey") return MetaverseExperience::LEGO_Odyssey;
    if (rules.MetaverseKind == "lego_brick_life") return MetaverseExperience::LEGO_BrickLife;
    if (rules.MetaverseKind == "festival") {
        const std::string lower = ProjectR::UE::LowerCopy(playlist_id);
        if (lower.find("fmclub") != std::string::npos || lower.find("jam") != std::string::npos) {
            return MetaverseExperience::FestivalJamStage;
        }
        return MetaverseExperience::FestivalMainStage;
    }
    if (rules.MetaverseKind == "ballistic") return MetaverseExperience::Ballistic;
    if (rules.MetaverseKind == "rocket_racing") return MetaverseExperience::RocketRacing;
    return MetaverseExperience::None;
}

const char* MetaverseManager::ExperienceName(MetaverseExperience exp) {
    switch (exp) {
        case MetaverseExperience::LEGO_Odyssey: return "lego_odyssey";
        case MetaverseExperience::LEGO_BrickLife: return "lego_brick_life";
        case MetaverseExperience::FestivalMainStage: return "festival_main_stage";
        case MetaverseExperience::FestivalJamStage: return "festival_jam_stage";
        case MetaverseExperience::FestivalBattleStage: return "festival_battle_stage";
        case MetaverseExperience::Ballistic: return "ballistic";
        case MetaverseExperience::RocketRacing: return "rocket_racing";
        default: return "none";
    }
}

bool MetaverseManager::StartFromPlaylist(const std::string& playlist_id) {
    const MetaverseExperience exp = ExperienceForPlaylist(playlist_id);
    if (exp == MetaverseExperience::None) return false;
    return StartExperience(exp, 16);
}

bool MetaverseManager::StartExperience(MetaverseExperience exp, int player_count) {
    if (exp == MetaverseExperience::None) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    Active_ = exp;
    switch (exp) {
        case MetaverseExperience::LEGO_Odyssey:
        case MetaverseExperience::LEGO_BrickLife:
            Lego_.CreatureCount = exp == MetaverseExperience::LEGO_Odyssey ? 8 : 4;
            break;
        case MetaverseExperience::FestivalMainStage:
            Festival_ = FestivalState{};
            Festival_.Stage = "Main Stage";
            break;
        case MetaverseExperience::FestivalJamStage:
            Festival_ = FestivalState{};
            Festival_.Stage = "Jam Stage";
            Festival_.Playing = true;
            Festival_.SongLength = 9e9; // endless jam loop
            Festival_.CurrentSong = "Jam Loop";
            Festival_.JamLoop = {"Drum Kit A", "Bass A", "Lead A", "Synth Pad"};
            break;
        case MetaverseExperience::FestivalBattleStage:
            Festival_ = FestivalState{};
            Festival_.Stage = "Battle Stage";
            break;
        case MetaverseExperience::Ballistic:
            Ballistic_ = BallisticState{};
            Ballistic_.BuyPhase = true;
            Ballistic_.PhaseTimeRemaining = 20.0;
            Ballistic_.FirstPersonViewmodel = true;
            Ballistic_.Team0Loadout = {"WID_Pistol_Default", "WID_SMG_Default"};
            Ballistic_.Team1Loadout = {"WID_Pistol_Default", "WID_SMG_Default"};
            break;
        case MetaverseExperience::RocketRacing:
            Cars_.clear();
            for (int i = 0; i < std::max(1, player_count); ++i) {
                RaceCarState car;
                car.CarId = "car_" + std::to_string(i + 1);
                car.TotalLaps = 3;
                Cars_.push_back(car);
            }
            break;
        default:
            break;
    }
    return true;
}

MetaverseExperience MetaverseManager::Active() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Active_;
}

bool MetaverseManager::IsActive(MetaverseExperience exp) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Active_ == exp;
}

void MetaverseManager::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    switch (Active()) {
        case MetaverseExperience::LEGO_Odyssey:
        case MetaverseExperience::LEGO_BrickLife:
            TickLego(delta_seconds);
            break;
        case MetaverseExperience::FestivalMainStage:
        case MetaverseExperience::FestivalJamStage:
        case MetaverseExperience::FestivalBattleStage:
            TickFestival(delta_seconds);
            break;
        case MetaverseExperience::Ballistic:
            TickBallistic(delta_seconds);
            break;
        case MetaverseExperience::RocketRacing:
            TickRace(delta_seconds);
            break;
        default:
            break;
    }
}

// ---------------------------------------------------------------------------
// LEGO Fortnite Odyssey / Brick Life
// ---------------------------------------------------------------------------

static const LegoRecipe* FindLegoRecipe(const std::string& recipe) {
    const std::string lower = ProjectR::UE::LowerCopy(recipe);
    for (const auto& r : kLegoRecipes) {
        if (ProjectR::UE::LowerCopy(r.Name) == lower) return &r;
    }
    return nullptr;
}

std::vector<std::string> MetaverseManager::LegoRecipes() {
    std::vector<std::string> out;
    for (const auto& r : kLegoRecipes) out.emplace_back(r.Name);
    return out;
}

LegoWorldState MetaverseManager::Lego() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Lego_;
}

int64_t MetaverseManager::AddBricks(int64_t amount) {
    if (amount <= 0) return 0;
    std::lock_guard<std::mutex> lock(Mutex_);
    Lego_.Bricks += amount;
    Lego_.Xp += amount;
    const int64_t next_level = 100 + (Lego_.Level - 1) * 50;
    if (Lego_.Xp >= next_level) {
        Lego_.Xp -= next_level;
        ++Lego_.Level;
    }
    return Lego_.Bricks;
}

int64_t MetaverseManager::CraftLegoItem(const std::string& recipe) {
    const LegoRecipe* def = FindLegoRecipe(recipe);
    if (!def) return -1;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Lego_.Level < def->Level) return -1;
    if (Lego_.Bricks < def->Bricks) return -1;
    Lego_.Bricks -= def->Bricks;
    Lego_.Xp += def->Bricks;
    Lego_.PlacedBlueprints.push_back(def->Name);
    return Lego_.Bricks;
}

bool MetaverseManager::PlaceBlueprint(const std::string& piece, const FVector& location, FVector& out_snapped) {
    if (piece.empty()) return false;
    // Blueprint snapping to the 50-unit LEGO grid.
    out_snapped = FVector(SnapToGrid(location.X, 50.0), SnapToGrid(location.Y, 50.0),
                          SnapToGrid(location.Z, 25.0));
    std::lock_guard<std::mutex> lock(Mutex_);
    Lego_.PlacedBlueprints.push_back(piece);
    return true;
}

bool MetaverseManager::AddVillager(const std::string& name, const std::string& job, const std::string& home) {
    if (name.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& v : Lego_.Villagers) {
        if (v.Name == name) return false;
    }
    Lego_.Villagers.push_back({name, job.empty() ? "Unassigned" : job, home, 60.0});
    return true;
}

bool MetaverseManager::AssignJob(const std::string& villager_name, const std::string& job) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (job.empty()) return false;
    for (auto& v : Lego_.Villagers) {
        if (v.Name == villager_name) {
            v.Job = job;
            v.Happiness = std::min(100.0, v.Happiness + 5.0);
            return true;
        }
    }
    return false;
}

bool MetaverseManager::AssignHome(const std::string& villager_name, const std::string& home) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& v : Lego_.Villagers) {
        if (v.Name == villager_name) {
            v.Home = home;
            v.Happiness = std::min(100.0, v.Happiness + 10.0);
            return true;
        }
    }
    return false;
}

bool MetaverseManager::BuildCraftingStation(const std::string& type, const FVector& location) {
    if (type.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    Lego_.Stations.push_back({type, location, true});
    return true;
}

void MetaverseManager::TickLego(double delta_seconds) {
    std::lock_guard<std::mutex> lock(Mutex_);
    // Hunger and temperature ticks. Odyssey has survival needs; Brick Life is a social city.
    if (Active_ == MetaverseExperience::LEGO_Odyssey) {
        Lego_.Hunger = std::max(0.0, Lego_.Hunger - delta_seconds * 0.05);
        // Temperature drifts to 37C; cold/hot biomes push it away until campfires/food restore it.
        Lego_.Temperature += (37.0 - Lego_.Temperature) * std::min(1.0, delta_seconds * 0.1);
    } else {
        Lego_.Hunger = 100.0;
        Lego_.Temperature = 37.0;
    }
    for (auto& v : Lego_.Villagers) {
        if (!v.Home.empty()) v.Happiness = std::min(100.0, v.Happiness + delta_seconds * 0.01);
        else v.Happiness = std::max(0.0, v.Happiness - delta_seconds * 0.02);
    }
    for (const auto& s : Lego_.Stations) {
        if (s.Active) Lego_.Xp += static_cast<int64_t>(delta_seconds * 0.5);
    }
}

std::string MetaverseManager::SerializeLegoState() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream os;
    os << "{\"experience\":\"" << ExperienceName(Active_) << "\",\"bricks\":" << Lego_.Bricks
       << ",\"hunger\":" << Lego_.Hunger << ",\"temperature\":" << Lego_.Temperature
       << ",\"level\":" << Lego_.Level << ",\"xp\":" << Lego_.Xp << ",\"villagers\":[";
    bool first = true;
    for (const auto& v : Lego_.Villagers) {
        if (!first) os << ",";
        first = false;
        os << "{\"name\":\"" << JsonEscape(v.Name) << "\",\"job\":\"" << JsonEscape(v.Job) << "\",\"home\":\""
           << JsonEscape(v.Home) << "\",\"happiness\":" << v.Happiness << "}";
    }
    os << "],\"blueprints\":[";
    first = true;
    for (const auto& b : Lego_.PlacedBlueprints) {
        if (!first) os << ",";
        first = false;
        os << "\"" << JsonEscape(b) << "\"";
    }
    os << "],\"stations\":[";
    first = true;
    for (const auto& s : Lego_.Stations) {
        if (!first) os << ",";
        first = false;
        os << "{\"type\":\"" << JsonEscape(s.Type) << "\",\"x\":" << s.Location.X << ",\"y\":"
           << s.Location.Y << ",\"z\":" << s.Location.Z << "}";
    }
    os << "],\"creatures\":" << Lego_.CreatureCount << "}";
    return os.str();
}

bool MetaverseManager::PersistLegoState() {
    // LEGO world state is stored through the Rust backend's creative island
    // store under a dedicated island code so it survives server restarts.
    const std::string body = SerializeLegoState();
    std::string wrapped = "{\"islandCode\":\"lego-worlds\",\"title\":\"LEGO Fortnite Worlds\",\"description\":";
    wrapped += "\"Project R LEGO world state\",\"metadata\":" + body + "}";
    return RewardReporter::Instance().PostJson("/fortnite/api/game/v2/creative/island/lego-worlds/save", wrapped);
}

// ---------------------------------------------------------------------------
// Fortnite Festival
// ---------------------------------------------------------------------------

FestivalState MetaverseManager::Festival() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Festival_;
}

std::vector<std::string> MetaverseManager::SongCatalog() const {
    std::vector<std::string> out;
    for (const auto& s : kFestivalSongs) out.emplace_back(s.Name);
    return out;
}

std::vector<std::string> MetaverseManager::JamLoopCatalog() const {
    return std::vector<std::string>(std::begin(kJamLoops), std::end(kJamLoops));
}

bool MetaverseManager::StartSong(const std::string& song, const std::string& stage) {
    std::string resolved = song;
    double length = 180.0;
    bool found = false;
    for (const auto& s : kFestivalSongs) {
        if (ProjectR::UE::LowerCopy(s.Name) == ProjectR::UE::LowerCopy(song)) {
            resolved = s.Name;
            length = s.Length;
            found = true;
            break;
        }
    }
    if (!found && song.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    Festival_.CurrentSong = resolved;
    Festival_.SongLength = length;
    Festival_.SongTime = 0.0;
    Festival_.Score = 0;
    Festival_.Combo = 0;
    Festival_.MaxCombo = 0;
    Festival_.NotesHit = 0;
    Festival_.NotesMissed = 0;
    Festival_.Playing = true;
    if (!stage.empty()) Festival_.Stage = stage;
    Festival_.JamLoop.clear();
    return true;
}

int MetaverseManager::ScoreRhythmNote(int lane, int quality) {
    if (lane < 0 || lane > 4) return 0;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Festival_.Playing) return 0;
    static const int kQualityScore[4] = {0, 50, 100, 150};
    const int q = std::clamp(quality, 0, 3);
    if (q == 0) {
        Festival_.Combo = 0;
        Festival_.NotesMissed++;
        return 0;
    }
    Festival_.Combo++;
    Festival_.MaxCombo = std::max(Festival_.MaxCombo, Festival_.Combo);
    Festival_.NotesHit++;
    const double multiplier = 1.0 + std::min(Festival_.Combo, 50) * 0.02;
    const int points = static_cast<int>(kQualityScore[q] * multiplier);
    Festival_.Score += points;
    return points;
}

void MetaverseManager::TickFestival(double delta_seconds) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Festival_.Playing) return;
    Festival_.SongTime += delta_seconds;
    if (Festival_.Stage != "Jam Stage" && Festival_.SongTime >= Festival_.SongLength) {
        Festival_.Playing = false;
    }
}

// ---------------------------------------------------------------------------
// Ballistic 5v5
// ---------------------------------------------------------------------------

BallisticState MetaverseManager::Ballistic() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Ballistic_;
}

bool MetaverseManager::StartBuyPhase() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Ballistic_.BuyPhase = true;
    Ballistic_.PhaseTimeRemaining = 20.0;
    Ballistic_.PlantProgress = 0.0;
    Ballistic_.DefuseProgress = 0.0;
    Ballistic_.RiftPointPlanted = false;
    Ballistic_.RiftPointTeam = -1;
    return true;
}

bool MetaverseManager::BuyWeapon(int team_index, const std::string& weapon_id, int cost) {
    if (weapon_id.empty() || cost < 0) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Ballistic_.BuyPhase) return false;
    if (Ballistic_.Credits < cost) return false;
    Ballistic_.Credits -= cost;
    if (team_index == 0) Ballistic_.Team0Loadout.push_back(weapon_id);
    else Ballistic_.Team1Loadout.push_back(weapon_id);
    return true;
}

void MetaverseManager::EndBuyPhase() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Ballistic_.BuyPhase = false;
    Ballistic_.PhaseTimeRemaining = 100.0;
}

int MetaverseManager::PlantRiftPoint(int team_index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Ballistic_.RiftPointPlanted) return 0;
    Ballistic_.RiftPointTeam = team_index;
    Ballistic_.RiftPointPlanted = true;
    Ballistic_.PlantProgress = 100.0;
    return 100;
}

int MetaverseManager::DefuseRiftPoint(int team_index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Ballistic_.RiftPointPlanted || Ballistic_.RiftPointTeam == team_index) return 0;
    Ballistic_.RiftPointPlanted = false;
    Ballistic_.RiftPointTeam = -1;
    Ballistic_.DefuseProgress = 100.0;
    Ballistic_.RoundsPlayed++;
    if (team_index == 0) Ballistic_.ScoreTeam0++;
    else Ballistic_.ScoreTeam1++;
    return 100;
}

bool MetaverseManager::SetFirstPersonViewmodel(bool enabled) {
    std::lock_guard<std::mutex> lock(Mutex_);
    Ballistic_.FirstPersonViewmodel = enabled;
    return true;
}

int MetaverseManager::RoundScore(int team_index) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return team_index == 0 ? Ballistic_.ScoreTeam0 : Ballistic_.ScoreTeam1;
}

void MetaverseManager::TickBallistic(double delta_seconds) {
    std::lock_guard<std::mutex> lock(Mutex_);
    Ballistic_.PhaseTimeRemaining -= delta_seconds;
    if (Ballistic_.BuyPhase) {
        if (Ballistic_.PhaseTimeRemaining <= 0.0) {
            Ballistic_.BuyPhase = false;
            Ballistic_.PhaseTimeRemaining = 100.0;
        }
        return;
    }
    if (Ballistic_.RiftPointPlanted && Ballistic_.RiftPointTeam >= 0) {
        // 45 second fuse after plant; attackers win the round when it expires.
        if (Ballistic_.PhaseTimeRemaining <= 0.0) {
            if (Ballistic_.RiftPointTeam == 0) Ballistic_.ScoreTeam0++;
            else Ballistic_.ScoreTeam1++;
            Ballistic_.BuyPhase = true;
            Ballistic_.PhaseTimeRemaining = 20.0;
            Ballistic_.RiftPointPlanted = false;
            Ballistic_.RiftPointTeam = -1;
            Ballistic_.RoundsPlayed++;
        }
    } else if (Ballistic_.PhaseTimeRemaining <= 0.0) {
        // Defenders win when time runs out without a plant.
        if (Ballistic_.ScoreTeam1 < 99) Ballistic_.ScoreTeam1++;
        Ballistic_.BuyPhase = true;
        Ballistic_.PhaseTimeRemaining = 20.0;
        Ballistic_.RoundsPlayed++;
    }
}

// ---------------------------------------------------------------------------
// Rocket Racing
// ---------------------------------------------------------------------------

std::vector<RaceCarState> MetaverseManager::RaceCars() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Cars_;
}

bool MetaverseManager::RegisterRaceCar(const std::string& car_id, int total_laps) {
    if (car_id.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& car : Cars_) {
        if (car.CarId == car_id) return false;
    }
    RaceCarState car;
    car.CarId = car_id;
    car.TotalLaps = std::max(1, total_laps);
    Cars_.push_back(car);
    return true;
}

bool MetaverseManager::TriggerBoost(const std::string& car_id) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& car : Cars_) {
        if (car.CarId != car_id) continue;
        if (car.Finished || car.Boost < 15.0) return false;
        car.Boost = std::max(0.0, car.Boost - 15.0);
        car.Speed = std::min(5200.0, car.Speed + 1500.0);
        return true;
    }
    return false;
}

bool MetaverseManager::TriggerDrift(const std::string& car_id, bool start, double delta_seconds) {
    (void)delta_seconds;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& car : Cars_) {
        if (car.CarId != car_id) continue;
        if (car.Finished) return false;
        car.Drifting = start;
        if (start) {
            car.DriftCharge = std::min(100.0, car.DriftCharge + 25.0);
            car.Boost = std::min(100.0, car.Boost + 8.0);
        }
        return true;
    }
    return false;
}

bool MetaverseManager::RegisterCheckpoint(const std::string& car_id, int checkpoint_index) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& car : Cars_) {
        if (car.CarId != car_id || car.Finished) continue;
        if (checkpoint_index != car.NextCheckpoint && checkpoint_index != 0) {
            car.WrongWayCount++;
            return false;
        }
        car.CheckpointsHit++;
        if (checkpoint_index == 0) {
            // Crossed the start/finish line: complete a lap.
            if (car.NextCheckpoint > 0) {
                if (car.LastLapTime <= 0.0 || car.Lap <= 1) car.LastLapTime = car.RaceTime;
                if (car.BestLapTime <= 0.0 || car.RaceTime < car.BestLapTime) car.BestLapTime = car.RaceTime;
                car.RaceTime = 0.0;
                car.Lap++;
                if (car.Lap > car.TotalLaps) {
                    car.Finished = true;
                }
            }
            car.NextCheckpoint = 1;
        } else {
            car.NextCheckpoint = checkpoint_index + 1;
        }
        return true;
    }
    return false;
}

void MetaverseManager::TickRace(double delta_seconds) {
    std::lock_guard<std::mutex> lock(Mutex_);
    for (auto& car : Cars_) {
        if (car.Finished) {
            car.Speed = std::max(0.0, car.Speed - 2000.0 * delta_seconds);
            continue;
        }
        car.RaceTime += delta_seconds;
        if (!car.Drifting) {
            car.Speed = std::max(1200.0, car.Speed - 600.0 * delta_seconds);
        } else {
            car.Speed = std::max(1800.0, car.Speed - 300.0 * delta_seconds);
        }
        car.Boost = std::min(100.0, car.Boost + 2.0 * delta_seconds);
        car.Speed += 400.0 * delta_seconds; // throttle
        car.Speed = std::min(car.Speed, 6000.0);
        // Boost pads regenerate drift charge over time.
        car.DriftCharge = std::max(0.0, car.DriftCharge - 4.0 * delta_seconds);
    }
}

} // namespace ProjectR::Server
