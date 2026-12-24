#include "events.h"

#include "gamemodes.h"
#include "ue_helpers.h"
#include "ue_reflection.h"

#include <algorithm>
#include <cctype>
#include <sstream>

namespace ProjectR::Server {

namespace {

std::string LowerEvent(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string JsonEscape(const std::string& in) {
    std::string out;
    out.reserve(in.size() + 8);
    for (char c : in) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': break;
            case '\t': out += " "; break;
            default: out += c; break;
        }
    }
    return out;
}

// Tries to spawn a reflected live-event actor when a real world is present.
// Builds without that class simply get the runtime modifier.
ProjectR::UE::UObject* TrySpawnEventActor(const LiveEventDefinition& def) {
    (void)def;
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* world = resolver.GetWorld();
    if (!world) return nullptr;
    const char* candidates[] = {"FortLiveEvent", "FortniteLiveEvent", "BP_LiveEvent_C", "FortAthenaLiveEvent"};
    for (const char* name : candidates) {
        ProjectR::UE::UObject* cls = resolver.FindClass(name);
        if (!cls || cls == world->ClassPrivate) continue;
        ProjectR::UE::FVector origin(0.0, 0.0, 5000.0);
        ProjectR::UE::FRotator rot{};
        if (ProjectR::UE::UObject* actor = SpawnActorThroughWorld(world, cls, origin, rot)) {
            resolver.SetBoolProperty(actor, "bEnabled", true);
            return actor;
        }
    }
    return nullptr;
}

} // namespace

EventsManager& EventsManager::Instance() {
    static EventsManager inst;
    return inst;
}

EventsManager::EventsManager() {
    // Mirrors project-r-backend/src/events.rs EVENT_TABLE.
    struct Row {
        const char* Id;
        const char* Name;
        const char* Kind;
        const char* MinVersion;
        const char* MaxVersion;
        const char* Modifier;
        double Duration;
    };
    static const Row kEvents[] = {
        {"storm_surge", "Storm Surge", "ltm", "OT1", "44.10+", "storm_surge", 120.0},
        {"supply_drop", "Supply Drop", "ltm", "OT1", "44.10+", "supply_drop", 90.0},
        {"meteor_shower", "Meteor Shower", "ltm", "OT5", "44.10+", "meteor_shower", 100.0},
        {"gold_rush", "Gold Rush", "ltm", "OT1", "44.10+", "gold_rush", 90.0},
        {"zero_point", "Zero Point", "live", "13.00", "44.10+", "low_gravity", 90.0},
        {"doomsday", "Doomsday Device", "live", "12.00", "44.10+", "storm_surge", 120.0},
        {"galactus", "Galactus Event", "live", "14.00", "44.10+", "low_gravity", 150.0},
        {"travis_scott", "Astronomical", "live", "12.50", "44.10+", "low_gravity", 120.0},
        {"rift_tour", "Rift Tour", "live", "17.40", "44.10+", "sky_fire", 120.0},
        {"collision", "Collision", "live", "20.40", "44.10+", "meteor_shower", 120.0},
        {"fracture", "Fracture", "live", "22.30", "44.10+", "the_end", 150.0},
        {"the_end", "The End", "live", "OT11", "14.10", "the_end", 150.0},
        {"butter_barn", "Butter Barn Live", "live", "OT1", "44.10+", "supply_drop", 90.0},
        {"device", "The Device", "live", "12.00", "44.10+", "storm_surge", 120.0},
        {"sky_fire", "Sky Fire", "live", "19.00", "44.10+", "sky_fire", 90.0},
        {"ice_storm", "Ice Storm", "ltm", "7.20", "44.10+", "ice_storm", 120.0},
        {"kamehameha", "Kamehameha", "live", "21.40", "44.10+", "gold_rush", 90.0},
        {"star_wars", "Star Wars Awakening", "live", "OT1", "44.10+", "supply_drop", 90.0},
    };
    for (const Row& r : kEvents) {
        LiveEventDefinition def;
        def.Id = r.Id;
        def.Name = r.Name;
        def.Kind = r.Kind;
        def.MinVersion = r.MinVersion;
        def.MaxVersion = r.MaxVersion;
        def.Modifier = r.Modifier;
        def.DurationSeconds = r.Duration;
        def.Description = std::string(r.Name) + ": applies the " + r.Modifier +
                          " gameplay modifier and spawns its reflected world actors when available.";
        Catalog_.push_back(def);
    }
}

std::string EventsManager::Normalize(const std::string& raw) {
    std::string out;
    bool last_us = false;
    for (char c : raw) {
        if (std::isalnum(static_cast<unsigned char>(c))) {
            out.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
            last_us = false;
        } else if (!last_us && !out.empty()) {
            out.push_back('_');
            last_us = true;
        }
    }
    while (!out.empty() && out.back() == '_') out.pop_back();
    return out;
}

const LiveEventDefinition* EventsManager::Find(const std::string& raw) const {
    const std::string wanted = Normalize(raw);
    if (wanted.empty()) return nullptr;
    for (const auto& def : Catalog_) {
        if (def.Id == wanted || Normalize(def.Name) == wanted) return &def;
    }
    return nullptr;
}

bool EventsManager::Trigger(const std::string& raw_name) {
    const LiveEventDefinition* def = Find(raw_name);
    if (!def) return false;
    return TriggerById(def->Id);
}

bool EventsManager::TriggerById(const std::string& id) {
    const LiveEventDefinition* def = Find(id);
    if (!def) return false;
    // Runtime modifier (gravity, storm, loot, mutators).
    GameModeManager::Instance().ApplyEventModifier(def->Modifier, def->Id);
    // Reflected actor spawn is best-effort and only runs with a live world.
    int spawned = 0;
    if (TrySpawnEventActor(*def)) spawned = 1;
    std::lock_guard<std::mutex> lock(Mutex_);
    Active_ = true;
    ActiveId_ = def->Id;
    ActiveName_ = def->Name;
    ActiveModifier_ = def->Modifier;
    DurationSeconds_ = def->DurationSeconds;
    RemainingSeconds_ = def->DurationSeconds;
    PulseAccum_ = 0.0;
    ++TriggerCount_;
    SpawnAttempts_ += 1;
    SpawnedActors_ += spawned;
    return true;
}

void EventsManager::EndActive() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Active_ = false;
    RemainingSeconds_ = 0.0;
    ActiveId_.clear();
    ActiveName_.clear();
    ActiveModifier_.clear();
}

void EventsManager::Tick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    std::string pulse_id;
    std::string pulse_modifier;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (!Active_) return;
        RemainingSeconds_ -= delta_seconds;
        PulseAccum_ += delta_seconds;
        if (RemainingSeconds_ <= 0.0) {
            Active_ = false;
            RemainingSeconds_ = 0.0;
            ActiveId_.clear();
            ActiveName_.clear();
            ActiveModifier_.clear();
            return;
        }
        // Periodic pulse keeps timers and modifiers alive on long events.
        if (PulseAccum_ >= 15.0) {
            PulseAccum_ = 0.0;
            pulse_id = ActiveId_;
            pulse_modifier = ActiveModifier_;
        }
    }
    if (!pulse_id.empty()) {
        GameModeManager::Instance().ApplyEventModifier("pulse:" + pulse_modifier, pulse_id);
    }
}

void EventsManager::Reset() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Active_ = false;
    RemainingSeconds_ = 0.0;
    DurationSeconds_ = 0.0;
    PulseAccum_ = 0.0;
    ActiveId_.clear();
    ActiveName_.clear();
    ActiveModifier_.clear();
}

const std::vector<LiveEventDefinition>& EventsManager::Catalog() const {
    return Catalog_;
}

bool EventsManager::HasActive() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Active_;
}

std::string EventsManager::ActiveId() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return ActiveId_;
}

std::string EventsManager::ActiveName() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return ActiveName_;
}

std::string EventsManager::ActiveModifier() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return ActiveModifier_;
}

double EventsManager::RemainingSeconds() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return RemainingSeconds_;
}

uint64_t EventsManager::TriggerCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return TriggerCount_;
}

int EventsManager::SpawnedActors() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return SpawnedActors_;
}

std::string EventsManager::CatalogJson() const {
    std::ostringstream os;
    os << "[";
    for (size_t i = 0; i < Catalog_.size(); ++i) {
        const auto& e = Catalog_[i];
        if (i) os << ",";
        os << "{\"id\":\"" << JsonEscape(e.Id) << "\",\"name\":\"" << JsonEscape(e.Name)
           << "\",\"kind\":\"" << JsonEscape(e.Kind) << "\",\"minVersion\":\"" << JsonEscape(e.MinVersion)
           << "\",\"maxVersion\":\"" << JsonEscape(e.MaxVersion) << "\",\"modifier\":\""
           << JsonEscape(e.Modifier) << "\",\"durationSeconds\":" << e.DurationSeconds << "}";
    }
    os << "]";
    return os.str();
}

std::string EventsManager::ActiveJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Active_) return "{}";
    std::ostringstream os;
    os << "{\"id\":\"" << JsonEscape(ActiveId_) << "\",\"name\":\"" << JsonEscape(ActiveName_)
       << "\",\"modifier\":\"" << JsonEscape(ActiveModifier_) << "\",\"remainingSeconds\":"
       << RemainingSeconds_ << ",\"durationSeconds\":" << DurationSeconds_ << "}";
    return os.str();
}

} // namespace ProjectR::Server
