#pragma once

// Hardware-adaptive server/client performance scaling.
// Phones/tablets (iOS, Android), low-power handhelds (Steam Deck, ROG Ally,
// Legion Go, MSI Claw), virtual machines (VMware, VirtualBox, Hyper-V, KVM,
// QEMU, Proxmox, Parallels) and older consoles (PS4, Xbox One) lower the tick
// rate, AI frequency, replication distance and actor budget when present in a
// session.

#include "ue_reflection.h"

#include <atomic>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

enum class HardwareTier {
    Mobile = 0,
    LowEndHandheld = 1,
    VirtualMachine = 2,
    LegacyConsole = 3,
    CurrentConsole = 4,
    DesktopStandard = 5,
    HighEnd = 6,
};

struct PerformanceSettings {
    HardwareTier Tier = HardwareTier::DesktopStandard;
    std::string ProfileName = "desktop";
    double TickRateHz = 60.0;
    double CullDistance = 300000.0;
    double CullDistanceSquared = 300000.0 * 300000.0;
    double AiUpdateHz = 20.0;
    double NpcUpdateHz = 12.0;
    int MaxReplicatedActors = 200;
    int ActivePlayers = 0;
    double PlayerCountScale = 1.0;
    std::string WeakestClientPlatform = "windows_pc";
};

class HardwareScaler {
public:
    static HardwareScaler& Instance();

    /// Reads PROJECTR_PERF_PROFILE, PROJECTR_TICK_RATE, PROJECTR_CULL_DISTANCE,
    /// PROJECTR_AI_HZ and optional PROJECTR_HARDWARE_CORES (tests).
    void ConfigureFromEnvironment();
    void ResetForTests();

    /// Client platforms seen in the session; the weakest one caps the profile.
    void RegisterClientPlatform(const std::string& platform_id);
    void UnregisterClientPlatform(const std::string& platform_id);
    void ClearClientPlatforms();

    void SetActivePlayerCount(int count);
    int ActivePlayerCount() const;
    void Recalculate();

    PerformanceSettings Current() const;
    /// Cheap immutable snapshot for hot loops: one short lock and one
    /// shared_ptr copy, with no string copies. Hold the returned pointer while
    /// using it; it stays valid even if the scaler recalculates.
    std::shared_ptr<const PerformanceSettings> Snapshot() const;
    HardwareTier Tier() const;
    std::string ProfileName() const;
    double EffectiveTickRate(double base_tick_rate) const;
    double CurrentTickRateHz() const;

    /// Same-team replication is always allowed; other actors replicate only
    /// within the adaptive NetCullDistanceSquared radius.
    bool ShouldReplicate(const ProjectR::UE::FVector& viewer, const ProjectR::UE::FVector& actor,
                         bool always_relevant) const;
    bool ShouldReplicateActor(const ProjectR::UE::FVector& viewer, const ProjectR::UE::FVector& actor,
                              bool same_team) const;

    std::string SummaryJson() const;

    static HardwareTier TierForPlatform(const std::string& platform_id);
    static HardwareTier WorstTier(HardwareTier a, HardwareTier b);
    static const char* TierName(HardwareTier tier);

private:
    HardwareScaler() = default;

    /// Caller must hold Mutex_. Publishes Current_, the shared snapshot and the
    /// lock-free scalar caches atomically with respect to other writers.
    void PublishLocked(const PerformanceSettings& s);

    mutable std::mutex Mutex_;
    std::string ProfileOverride_ = "auto";
    double TickOverride_ = 0.0;
    double CullOverride_ = 0.0;
    double AiOverride_ = 0.0;
    int CpuTier_ = static_cast<int>(HardwareTier::DesktopStandard);
    std::vector<std::string> ClientPlatforms_;
    int ActivePlayers_ = 0;
    PerformanceSettings Current_{};
    std::shared_ptr<const PerformanceSettings> Published_;
    std::atomic<double> CullDistanceSquaredCache_{300000.0 * 300000.0};
    std::atomic<double> TickRateHzCache_{60.0};
    std::atomic<bool> ConfiguredCache_{false};
    bool Configured_ = false;
};

} // namespace ProjectR::Server
