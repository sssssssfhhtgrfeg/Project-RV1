#pragma once

// Live map events (`!event <name>` and admin API). The catalog mirrors
// `project-r-backend/src/events.rs`; modifiers are applied to the active
// match runtime and reflected world actors are spawned when a world exists.

#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

struct LiveEventDefinition {
    std::string Id;
    std::string Name;
    std::string Kind;       // "live" or "ltm"
    std::string MinVersion; // e.g. "OT1", "12.00"
    std::string MaxVersion; // e.g. "44.10+"
    std::string Modifier;   // low_gravity, storm_surge, sky_fire, ...
    std::string Description;
    double DurationSeconds = 90.0;
};

class EventsManager {
public:
    static EventsManager& Instance();

    const std::vector<LiveEventDefinition>& Catalog() const;
    static std::string Normalize(const std::string& raw);
    const LiveEventDefinition* Find(const std::string& raw) const;

    /// Trigger an event by id or display name. Returns false when unknown.
    bool Trigger(const std::string& raw_name);
    bool TriggerById(const std::string& id);
    void EndActive();
    void Tick(double delta_seconds);
    void Reset();

    bool HasActive() const;
    std::string ActiveId() const;
    std::string ActiveName() const;
    std::string ActiveModifier() const;
    double RemainingSeconds() const;
    uint64_t TriggerCount() const;
    int SpawnedActors() const;

    /// JSON array of the full catalog (used by exports and e2e tests).
    std::string CatalogJson() const;
    /// JSON object describing the active event, or `{}` when idle.
    std::string ActiveJson() const;

private:
    EventsManager();

    mutable std::mutex Mutex_;
    std::vector<LiveEventDefinition> Catalog_;
    bool Active_ = false;
    std::string ActiveId_;
    std::string ActiveName_;
    std::string ActiveModifier_;
    double RemainingSeconds_ = 0.0;
    double DurationSeconds_ = 0.0;
    double PulseAccum_ = 0.0;
    uint64_t TriggerCount_ = 0;
    int SpawnedActors_ = 0;
    int SpawnAttempts_ = 0;
};

} // namespace ProjectR::Server
