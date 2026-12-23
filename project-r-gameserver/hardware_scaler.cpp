#include "hardware_scaler.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <thread>

namespace ProjectR::Server {

namespace {

std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string GetEnvString(const char* name, const std::string& fallback = "") {
    char buf[256]{};
    const DWORD len = GetEnvironmentVariableA(name, buf, static_cast<DWORD>(sizeof(buf)));
    if (len > 0 && len < static_cast<DWORD>(sizeof(buf))) return std::string(buf, len);
    return fallback;
}

double GetEnvDouble(const char* name, double fallback) {
    const std::string raw = GetEnvString(name);
    if (raw.empty()) return fallback;
    char* end = nullptr;
    const double v = std::strtod(raw.c_str(), &end);
    if (end == raw.c_str() || !std::isfinite(v) || v <= 0.0) return fallback;
    return v;
}

struct TierPreset {
    double TickRate;
    double CullDistance;
    double AiHz;
    double NpcHz;
    int MaxActors;
};

TierPreset PresetFor(HardwareTier tier) {
    switch (tier) {
        case HardwareTier::Mobile:         return {30.0, 100000.0, 8.0, 5.0, 48};
        case HardwareTier::LowEndHandheld: return {30.0, 120000.0, 10.0, 6.0, 64};
        case HardwareTier::VirtualMachine:  return {45.0, 200000.0, 12.0, 8.0, 120};
        case HardwareTier::LegacyConsole:  return {30.0, 150000.0, 10.0, 8.0, 80};
        case HardwareTier::CurrentConsole: return {45.0, 200000.0, 15.0, 10.0, 120};
        case HardwareTier::HighEnd:        return {60.0, 400000.0, 30.0, 16.0, 256};
        case HardwareTier::DesktopStandard:
        default:                           return {60.0, 300000.0, 20.0, 12.0, 200};
    }
}

bool ParseTierName(const std::string& raw, HardwareTier& out) {
    const std::string s = LowerCopy(raw);
    if (s == "mobile" || s == "ios" || s == "android" || s == "phone" || s == "tablet") {
        out = HardwareTier::Mobile; return true;
    }
    if (s == "low_end_handheld" || s == "handheld" || s == "low_end" || s == "steam_deck" || s == "rog_ally") {
        out = HardwareTier::LowEndHandheld; return true;
    }
    if (s == "vm" || s == "virtual_machine" || s == "virtualmachine" || s == "virtual" ||
        s == "vmware" || s == "virtualbox" || s == "hyperv" || s == "hyper_v" || s == "hyper-v" ||
        s == "qemu" || s == "kvm" || s == "proxmox" || s == "parallels" || s == "cloud_vm" ||
        s == "guest_vm") {
        out = HardwareTier::VirtualMachine; return true;
    }
    if (s == "legacy_console" || s == "ps4" || s == "xbox_one") {
        out = HardwareTier::LegacyConsole; return true;
    }
    if (s == "current_console" || s == "ps5" || s == "xbox_series") {
        out = HardwareTier::CurrentConsole; return true;
    }
    if (s == "desktop" || s == "desktop_standard" || s == "windows_pc") {
        out = HardwareTier::DesktopStandard; return true;
    }
    if (s == "high_end" || s == "highend" || s == "workstation") {
        out = HardwareTier::HighEnd; return true;
    }
    return false;
}

} // namespace

HardwareScaler& HardwareScaler::Instance() {
    static HardwareScaler inst;
    return inst;
}

const char* HardwareScaler::TierName(HardwareTier tier) {
    switch (tier) {
        case HardwareTier::Mobile: return "mobile";
        case HardwareTier::LowEndHandheld: return "low_end_handheld";
        case HardwareTier::VirtualMachine: return "vm";
        case HardwareTier::LegacyConsole: return "legacy_console";
        case HardwareTier::CurrentConsole: return "current_console";
        case HardwareTier::HighEnd: return "high_end";
        case HardwareTier::DesktopStandard:
        default: return "desktop";
    }
}

HardwareTier HardwareScaler::TierForPlatform(const std::string& platform_id) {
    const std::string s = LowerCopy(platform_id);
    if (s.find("ios") != std::string::npos || s.find("android") != std::string::npos ||
        s.find("iphone") != std::string::npos || s.find("ipad") != std::string::npos) {
        return HardwareTier::Mobile;
    }
    if (s.find("handheld") != std::string::npos || s.find("rog") != std::string::npos ||
        s.find("legion") != std::string::npos || s.find("claw") != std::string::npos) {
        return HardwareTier::LowEndHandheld;
    }
    if (s == "vm" || s == "cloud_vm" || s == "guest_vm" || s.find("virtual_machine") != std::string::npos ||
        s.find("virtual machine") != std::string::npos || s.find("virtualmachine") != std::string::npos ||
        s.find("vmware") != std::string::npos || s.find("virtualbox") != std::string::npos ||
        s.find("hyper-v") != std::string::npos || s.find("hyper_v") != std::string::npos ||
        s.find("hyperv") != std::string::npos || s.find("qemu") != std::string::npos ||
        s.find("kvm") != std::string::npos || s.find("proxmox") != std::string::npos ||
        s.find("parallels") != std::string::npos) {
        return HardwareTier::VirtualMachine;
    }
    if (s.find("steam_deck") != std::string::npos || s.find("steamdeck") != std::string::npos ||
        s.find("steam deck") != std::string::npos || s.find("linux") != std::string::npos) {
        return HardwareTier::LegacyConsole;
    }
    if (s.find("ps4") != std::string::npos || s.find("orbis") != std::string::npos ||
        s.find("xbox_one") != std::string::npos || s.find("xboxone") != std::string::npos ||
        s.find("xbox one") != std::string::npos || s.find("switch") != std::string::npos) {
        return HardwareTier::LegacyConsole;
    }
    if (s.find("ps5") != std::string::npos || s.find("prospero") != std::string::npos ||
        s.find("xbox_series") != std::string::npos || s.find("xbox series") != std::string::npos ||
        s.find("scarlett") != std::string::npos || s.find("xbox_dev_mode") != std::string::npos ||
        s.find("xbox") != std::string::npos) {
        return HardwareTier::CurrentConsole;
    }
    if (s.find("mac") != std::string::npos || s.find("apple") != std::string::npos) {
        return HardwareTier::DesktopStandard;
    }
    if (s.find("high_end") != std::string::npos) {
        return HardwareTier::HighEnd;
    }
    return HardwareTier::DesktopStandard;
}

HardwareTier HardwareScaler::WorstTier(HardwareTier a, HardwareTier b) {
    return static_cast<int>(a) <= static_cast<int>(b) ? a : b;
}

void HardwareScaler::PublishLocked(const PerformanceSettings& s) {
    Current_ = s;
    Published_ = std::make_shared<const PerformanceSettings>(s);
    CullDistanceSquaredCache_.store(s.CullDistanceSquared, std::memory_order_relaxed);
    TickRateHzCache_.store(s.TickRateHz, std::memory_order_relaxed);
}

void HardwareScaler::ConfigureFromEnvironment() {
    std::lock_guard<std::mutex> lock(Mutex_);
    ProfileOverride_ = LowerCopy(GetEnvString("PROJECTR_PERF_PROFILE", "auto"));
    if (ProfileOverride_.empty()) ProfileOverride_ = "auto";
    TickOverride_ = GetEnvDouble("PROJECTR_TICK_RATE", 0.0);
    CullOverride_ = GetEnvDouble("PROJECTR_CULL_DISTANCE", 0.0);
    AiOverride_ = GetEnvDouble("PROJECTR_AI_HZ", 0.0);

    int cores = static_cast<int>(std::thread::hardware_concurrency());
    const std::string core_env = GetEnvString("PROJECTR_HARDWARE_CORES");
    if (!core_env.empty()) {
        const int forced = std::atoi(core_env.c_str());
        if (forced > 0) cores = forced;
    }
    CpuTier_ = cores >= 16 ? static_cast<int>(HardwareTier::HighEnd)
                            : static_cast<int>(HardwareTier::DesktopStandard);
    Configured_ = true;
    // Recalculate without re-locking (inline logic).
    {
        HardwareTier tier = static_cast<HardwareTier>(CpuTier_);
        HardwareTier explicit_tier{};
        if (ProfileOverride_ != "auto" && ParseTierName(ProfileOverride_, explicit_tier)) {
            tier = explicit_tier;
        }
        for (const std::string& platform : ClientPlatforms_) {
            tier = WorstTier(tier, TierForPlatform(platform));
        }
        TierPreset preset = PresetFor(tier);
        double tick = TickOverride_ > 0.0 ? TickOverride_ : preset.TickRate;
        double cull = CullOverride_ > 0.0 ? CullOverride_ : preset.CullDistance;
        double ai = AiOverride_ > 0.0 ? AiOverride_ : preset.AiHz;
        double npc = preset.NpcHz;
        int max_actors = preset.MaxActors;

        double scale = 1.0;
        if (ActivePlayers_ >= 64) scale = 0.65;
        else if (ActivePlayers_ >= 40) scale = 0.80;
        else if (ActivePlayers_ >= 20) scale = 0.92;
        tick = std::max(20.0, tick * (scale < 0.75 ? 0.67 : scale));
        cull = std::max(60000.0, cull * scale);
        ai = std::max(5.0, ai * (scale < 0.75 ? 0.60 : scale));
        npc = std::max(4.0, npc * (scale < 0.75 ? 0.60 : scale));
        max_actors = std::max(32, static_cast<int>(std::lround(max_actors * (scale < 0.75 ? 0.67 : scale))));

        PerformanceSettings s;
        s.Tier = tier;
        s.ProfileName = TierName(tier);
        s.TickRateHz = tick;
        s.CullDistance = cull;
        s.CullDistanceSquared = cull * cull;
        s.AiUpdateHz = ai;
        s.NpcUpdateHz = npc;
        s.MaxReplicatedActors = max_actors;
        s.ActivePlayers = ActivePlayers_;
        s.PlayerCountScale = scale;
        s.WeakestClientPlatform = ClientPlatforms_.empty() ? "windows_pc" : ClientPlatforms_.front();
        PublishLocked(s);
        ConfiguredCache_.store(true, std::memory_order_release);
    }
}

void HardwareScaler::ResetForTests() {
    std::lock_guard<std::mutex> lock(Mutex_);
    ProfileOverride_ = "auto";
    TickOverride_ = 0.0;
    CullOverride_ = 0.0;
    AiOverride_ = 0.0;
    CpuTier_ = static_cast<int>(HardwareTier::DesktopStandard);
    ClientPlatforms_.clear();
    ActivePlayers_ = 0;
    Current_ = PerformanceSettings{};
    Published_.reset();
    CullDistanceSquaredCache_.store(300000.0 * 300000.0, std::memory_order_relaxed);
    TickRateHzCache_.store(60.0, std::memory_order_relaxed);
    ConfiguredCache_.store(false, std::memory_order_release);
    Configured_ = false;
}

void HardwareScaler::RegisterClientPlatform(const std::string& platform_id) {
    if (platform_id.empty()) return;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (std::find(ClientPlatforms_.begin(), ClientPlatforms_.end(), platform_id) == ClientPlatforms_.end()) {
            ClientPlatforms_.push_back(platform_id);
        }
    }
    Recalculate();
}

void HardwareScaler::UnregisterClientPlatform(const std::string& platform_id) {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        ClientPlatforms_.erase(std::remove(ClientPlatforms_.begin(), ClientPlatforms_.end(), platform_id),
                               ClientPlatforms_.end());
    }
    Recalculate();
}

void HardwareScaler::ClearClientPlatforms() {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        ClientPlatforms_.clear();
    }
    Recalculate();
}

void HardwareScaler::SetActivePlayerCount(int count) {
    const int clamped = std::max(0, count);
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (ActivePlayers_ == clamped) return;
        ActivePlayers_ = clamped;
    }
    Recalculate();
}

int HardwareScaler::ActivePlayerCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return ActivePlayers_;
}

void HardwareScaler::Recalculate() {
    bool need_config = false;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        need_config = !Configured_;
    }
    if (need_config) {
        ConfigureFromEnvironment();
        return;
    }
    // Re-run the same pure calculation as ConfigureFromEnvironment.
    std::lock_guard<std::mutex> lock(Mutex_);
    HardwareTier tier = static_cast<HardwareTier>(CpuTier_);
    HardwareTier explicit_tier{};
    if (ProfileOverride_ != "auto" && ParseTierName(ProfileOverride_, explicit_tier)) tier = explicit_tier;
    for (const std::string& platform : ClientPlatforms_) {
        tier = WorstTier(tier, TierForPlatform(platform));
    }
    TierPreset preset = PresetFor(tier);
    double tick = TickOverride_ > 0.0 ? TickOverride_ : preset.TickRate;
    double cull = CullOverride_ > 0.0 ? CullOverride_ : preset.CullDistance;
    double ai = AiOverride_ > 0.0 ? AiOverride_ : preset.AiHz;
    double npc = preset.NpcHz;
    int max_actors = preset.MaxActors;
    double scale = 1.0;
    if (ActivePlayers_ >= 64) scale = 0.65;
    else if (ActivePlayers_ >= 40) scale = 0.80;
    else if (ActivePlayers_ >= 20) scale = 0.92;
    tick = std::max(20.0, tick * (scale < 0.75 ? 0.67 : scale));
    cull = std::max(60000.0, cull * scale);
    ai = std::max(5.0, ai * (scale < 0.75 ? 0.60 : scale));
    npc = std::max(4.0, npc * (scale < 0.75 ? 0.60 : scale));
    max_actors = std::max(32, static_cast<int>(std::lround(max_actors * (scale < 0.75 ? 0.67 : scale))));
    PerformanceSettings s;
    s.Tier = tier;
    s.ProfileName = TierName(tier);
    s.TickRateHz = tick;
    s.CullDistance = cull;
    s.CullDistanceSquared = cull * cull;
    s.AiUpdateHz = ai;
    s.NpcUpdateHz = npc;
    s.MaxReplicatedActors = max_actors;
    s.ActivePlayers = ActivePlayers_;
    s.PlayerCountScale = scale;
    s.WeakestClientPlatform = ClientPlatforms_.empty() ? "windows_pc" : ClientPlatforms_.front();
    PublishLocked(s);
}

PerformanceSettings HardwareScaler::Current() const {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Configured_ && Published_) return *Published_;
    }
    const_cast<HardwareScaler*>(this)->ConfigureFromEnvironment();
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Published_) return *Published_;
    return Current_;
}

std::shared_ptr<const PerformanceSettings> HardwareScaler::Snapshot() const {
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        if (Configured_ && Published_) return Published_;
    }
    const_cast<HardwareScaler*>(this)->ConfigureFromEnvironment();
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Published_) return Published_;
    return std::make_shared<const PerformanceSettings>(Current_);
}

HardwareTier HardwareScaler::Tier() const {
    return Current().Tier;
}

std::string HardwareScaler::ProfileName() const {
    return Current().ProfileName;
}

double HardwareScaler::EffectiveTickRate(double base_tick_rate) const {
    if (!ConfiguredCache_.load(std::memory_order_acquire)) (void)Current();
    const double tick_hz = TickRateHzCache_.load(std::memory_order_relaxed);
    const double base = base_tick_rate > 0.0 ? base_tick_rate : 60.0;
    return std::max(20.0, std::min(base, tick_hz));
}

double HardwareScaler::CurrentTickRateHz() const {
    if (!ConfiguredCache_.load(std::memory_order_acquire)) (void)Current();
    return TickRateHzCache_.load(std::memory_order_relaxed);
}

bool HardwareScaler::ShouldReplicate(const ProjectR::UE::FVector& viewer, const ProjectR::UE::FVector& actor,
                                     bool always_relevant) const {
    if (always_relevant) return true;
    if (!ConfiguredCache_.load(std::memory_order_acquire)) (void)Current();
    const double cull_sq = CullDistanceSquaredCache_.load(std::memory_order_relaxed);
    const double dx = actor.X - viewer.X;
    const double dy = actor.Y - viewer.Y;
    const double dz = actor.Z - viewer.Z;
    return (dx * dx + dy * dy + dz * dz) <= cull_sq;
}

bool HardwareScaler::ShouldReplicateActor(const ProjectR::UE::FVector& viewer, const ProjectR::UE::FVector& actor,
                                          bool same_team) const {
    return ShouldReplicate(viewer, actor, same_team);
}

std::string HardwareScaler::SummaryJson() const {
    const PerformanceSettings s = Current();
    std::ostringstream os;
    os << "{"
       << "\"tier\":" << static_cast<int>(s.Tier) << ","
       << "\"profile\":\"" << s.ProfileName << "\","
       << "\"tickRateHz\":" << s.TickRateHz << ","
       << "\"cullDistance\":" << s.CullDistance << ","
       << "\"aiUpdateHz\":" << s.AiUpdateHz << ","
       << "\"npcUpdateHz\":" << s.NpcUpdateHz << ","
       << "\"maxReplicatedActors\":" << s.MaxReplicatedActors << ","
       << "\"activePlayers\":" << s.ActivePlayers << ","
       << "\"playerCountScale\":" << s.PlayerCountScale << ","
       << "\"weakestClientPlatform\":\"" << s.WeakestClientPlatform << "\""
       << "}";
    return os.str();
}

} // namespace ProjectR::Server
