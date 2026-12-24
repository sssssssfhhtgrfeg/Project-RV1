#include "mcp_loadout_applier.h"

#include "gameserver_net.h"
#include "src/cosmetics/CosmeticLockPolicy.hpp"

#include <algorithm>
#include <cctype>
#include <functional>
#include <sstream>

namespace ProjectR::STW {
extern void ProcessEventSafe(void* object, const char* function_name, void* params);
}

namespace ProjectR::Server {

namespace {

struct McpLoadoutReflectionParams {
    const char* CharacterId;
    const char* BackpackId;
    const char* PickaxeId;
    const char* GliderId;
    const char* ContrailId;
    const char* WrapId;
    const char* MusicPackId;
    const char* BannerIconId;
    const char* BannerColorId;
    int32_t Level;
};

std::string JsonEscape(const std::string& input) {
    std::string out;
    out.reserve(input.size() + 8);
    for (char c : input) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (static_cast<unsigned char>(c) >= 0x20) out.push_back(c);
                break;
        }
    }
    return out;
}

} // namespace

McpLoadoutApplier& McpLoadoutApplier::Instance() {
    static McpLoadoutApplier instance;
    return instance;
}

std::string McpLoadoutApplier::NormalizeTemplate(const std::string& template_id) {
    std::string out;
    out.reserve(template_id.size());
    size_t start = 0;
    while (start < template_id.size() && std::isspace(static_cast<unsigned char>(template_id[start]))) {
        ++start;
    }
    size_t end = template_id.size();
    while (end > start && std::isspace(static_cast<unsigned char>(template_id[end - 1]))) {
        --end;
    }
    for (size_t i = start; i < end; ++i) {
        out.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(template_id[i]))));
    }
    return out;
}

uint64_t McpLoadoutApplier::HashLoadout(const McpLoadout& loadout) {
    std::string joined = loadout.CharacterId + "|" + loadout.BackpackId + "|" +
                         loadout.PickaxeId + "|" + loadout.GliderId + "|" +
                         loadout.ContrailId + "|" + loadout.WrapId + "|" +
                         loadout.MusicPackId + "|" + loadout.LoadingScreenId + "|" +
                         loadout.BannerIconId + "|" + loadout.BannerColorId;
    return static_cast<uint64_t>(std::hash<std::string>{}(joined));
}

void McpLoadoutApplier::SetActiveBuild(const std::string& build_version) {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::string trimmed = build_version;
    if (trimmed.rfind("v", 0) == 0 || trimmed.rfind("V", 0) == 0) trimmed.erase(0, 1);
    ActiveBuild_ = trimmed.empty() ? "10.40" : trimmed;
}

std::string McpLoadoutApplier::ActiveBuild() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return ActiveBuild_;
}

void McpLoadoutApplier::RegisterBackportTemplateForBuild(const std::string& build_version,
                                                         const std::string& template_id) {
    const std::string normalized = NormalizeTemplate(template_id);
    if (normalized.empty()) return;
    std::lock_guard<std::mutex> lock(Mutex_);
    std::string build = build_version;
    if (!build.empty() && (build[0] == 'v' || build[0] == 'V')) build.erase(0, 1);
    if (build.empty()) build = ActiveBuild_;
    RegisteredBackportTemplates_.insert(normalized);
    VerifiedByBuild_[build].insert(normalized);
}

void McpLoadoutApplier::SetVerifiedTemplatesForBuild(
    const std::string& build_version, const std::vector<std::string>& template_ids) {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::string build = build_version;
    if (!build.empty() && (build[0] == 'v' || build[0] == 'V')) build.erase(0, 1);
    if (build.empty()) build = ActiveBuild_;
    auto& set = VerifiedByBuild_[build];
    for (const auto& raw : template_ids) {
        const std::string normalized = NormalizeTemplate(raw);
        if (normalized.empty()) continue;
        RegisteredBackportTemplates_.insert(normalized);
        set.insert(normalized);
    }
}

bool McpLoadoutApplier::IsBackportTemplateRegistered(const std::string& template_id) const {
    const std::string normalized = NormalizeTemplate(template_id);
    if (normalized.empty()) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    return RegisteredBackportTemplates_.count(normalized) > 0;
}

bool McpLoadoutApplier::IsTemplateVerifiedLocked(const std::string& normalized) const {
    if (normalized.empty()) return true;
    const bool gated = RegisteredBackportTemplates_.count(normalized) > 0 ||
                       normalized.find("backport") != std::string::npos;
    if (!gated) return true; // Core catalog template present in every build.
    auto it = VerifiedByBuild_.find(ActiveBuild_);
    if (it == VerifiedByBuild_.end()) return false;
    return it->second.count(normalized) > 0;
}

bool McpLoadoutApplier::IsTemplateVerifiedForActiveBuild(const std::string& template_id) const {
    const std::string normalized = NormalizeTemplate(template_id);
    if (normalized.empty()) return true;
    std::lock_guard<std::mutex> lock(Mutex_);
    return IsTemplateVerifiedLocked(normalized);
}

bool McpLoadoutApplier::ApplyLoadoutToPlayer(void* player_controller,
                                             const McpLoadout& loadout,
                                             McpLoadoutReport* out_report) {
    McpLoadoutReport report;
    report.AccountId = loadout.AccountId;
    report.LegacyBuildSafe = true;

    std::vector<std::pair<std::string, std::string>> slots = {
        {"character", loadout.CharacterId},
        {"backpack", loadout.BackpackId},
        {"pickaxe", loadout.PickaxeId},
        {"glider", loadout.GliderId},
        {"contrail", loadout.ContrailId},
        {"wrap", loadout.WrapId},
        {"music_pack", loadout.MusicPackId},
        {"loading_screen", loadout.LoadingScreenId},
        {"banner_icon", loadout.BannerIconId},
        {"banner_color", loadout.BannerColorId},
    };

    McpLoadout filtered = loadout;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        report.ActiveBuild = ActiveBuild_;
        auto verify = [&](std::string template_id, std::string& field) {
            if (template_id.empty()) return;
            if (IsTemplateVerifiedLocked(NormalizeTemplate(template_id))) {
                report.AppliedTemplates.push_back(template_id);
            } else {
                report.SkippedTemplates.push_back(template_id);
                field.clear();
            }
        };
        verify(filtered.CharacterId, filtered.CharacterId);
        verify(filtered.BackpackId, filtered.BackpackId);
        verify(filtered.PickaxeId, filtered.PickaxeId);
        verify(filtered.GliderId, filtered.GliderId);
        verify(filtered.ContrailId, filtered.ContrailId);
        verify(filtered.WrapId, filtered.WrapId);
        verify(filtered.MusicPackId, filtered.MusicPackId);
        verify(filtered.LoadingScreenId, filtered.LoadingScreenId);
        verify(filtered.BannerIconId, filtered.BannerIconId);
        verify(filtered.BannerColorId, filtered.BannerColorId);

        // Enforce outfit-exclusive cosmetic locks on the game server as well as
        // the backend. A locked item owned by the player is skipped (never
        // applied) unless the active outfit is one of its allowed owners.
        const auto lock_policy = ProjectR::Cosmetics::CosmeticLockPolicy::Default();
        auto enforce_lock = [&](const std::string& template_id, std::string& field) {
            if (template_id.empty()) return;
            if (lock_policy.IsAllowed(template_id, filtered.CharacterId)) return;
            report.SkippedTemplates.push_back(template_id);
            field.clear();
            auto applied = std::find(report.AppliedTemplates.begin(), report.AppliedTemplates.end(), template_id);
            if (applied != report.AppliedTemplates.end()) report.AppliedTemplates.erase(applied);
        };
        enforce_lock(filtered.BackpackId, filtered.BackpackId);
        enforce_lock(filtered.PickaxeId, filtered.PickaxeId);
        enforce_lock(filtered.GliderId, filtered.GliderId);
        enforce_lock(filtered.WrapId, filtered.WrapId);
        enforce_lock(filtered.ContrailId, filtered.ContrailId);
        for (const auto& template_id : loadout.TemplateIds) {
            if (template_id.empty()) continue;
            if (IsTemplateVerifiedLocked(NormalizeTemplate(template_id))) {
                if (std::find(report.AppliedTemplates.begin(), report.AppliedTemplates.end(),
                              template_id) == report.AppliedTemplates.end()) {
                    report.AppliedTemplates.push_back(template_id);
                }
            } else {
                report.SkippedTemplates.push_back(template_id);
            }
        }
        filtered.Revision = HashLoadout(filtered);
        if (!filtered.AccountId.empty()) {
            AppliedByAccount_[filtered.AccountId] = filtered;
        }
        LastReport_ = report;
    }

    if (player_controller) {
        McpLoadoutReflectionParams params{
            filtered.CharacterId.empty() ? nullptr : filtered.CharacterId.c_str(),
            filtered.BackpackId.empty() ? nullptr : filtered.BackpackId.c_str(),
            filtered.PickaxeId.empty() ? nullptr : filtered.PickaxeId.c_str(),
            filtered.GliderId.empty() ? nullptr : filtered.GliderId.c_str(),
            filtered.ContrailId.empty() ? nullptr : filtered.ContrailId.c_str(),
            filtered.WrapId.empty() ? nullptr : filtered.WrapId.c_str(),
            filtered.MusicPackId.empty() ? nullptr : filtered.MusicPackId.c_str(),
            filtered.BannerIconId.empty() ? nullptr : filtered.BannerIconId.c_str(),
            filtered.BannerColorId.empty() ? nullptr : filtered.BannerColorId.c_str(),
            std::clamp(filtered.Level, 1, 1000),
        };
        ProjectR::STW::ProcessEventSafe(player_controller, "ApplyMcpLoadout", &params);
    }

    report.Applied = !report.AppliedTemplates.empty() || report.SkippedTemplates.empty();
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        LastReport_ = report;
    }
    if (out_report) *out_report = report;
    return report.Applied;
}

size_t McpLoadoutApplier::ReplicateLoadoutToConnected(const McpLoadout& loadout) {
    size_t applied = 0;
    const auto players = GameServerNet::Instance().Players();
    for (const auto& player : players) {
        if (!player.Connected || player.Bot || player.AccountId.empty()) continue;
        McpLoadout copy = loadout;
        copy.AccountId = player.AccountId;
        ApplyLoadoutToPlayer(nullptr, copy, nullptr);
        ++applied;
    }
    if (applied == 0) {
        ApplyLoadoutToPlayer(nullptr, loadout, nullptr);
        applied = 1;
    }
    return applied;
}

std::vector<McpLoadout> McpLoadoutApplier::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::vector<McpLoadout> out;
    out.reserve(AppliedByAccount_.size());
    for (const auto& entry : AppliedByAccount_) out.push_back(entry.second);
    return out;
}

McpLoadoutReport McpLoadoutApplier::LastReport() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return LastReport_;
}

std::string McpLoadoutApplier::StatusJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream out;
    out << "{\"activeBuild\":\"" << JsonEscape(ActiveBuild_)
        << "\",\"verifiedBackportTemplates\":" << RegisteredBackportTemplates_.size()
        << ",\"appliedLoadouts\":" << AppliedByAccount_.size()
        << ",\"lastSkipped\":[";
    for (size_t i = 0; i < LastReport_.SkippedTemplates.size(); ++i) {
        if (i) out << ",";
        out << "\"" << JsonEscape(LastReport_.SkippedTemplates[i]) << "\"";
    }
    out << "],\"legacyBuildSafe\":"
        << (LastReport_.LegacyBuildSafe ? "true" : "false") << "}";
    return out.str();
}

void McpLoadoutApplier::ResetForTests() {
    std::lock_guard<std::mutex> lock(Mutex_);
    ActiveBuild_ = "10.40";
    VerifiedByBuild_.clear();
    RegisteredBackportTemplates_.clear();
    AppliedByAccount_.clear();
    LastReport_ = McpLoadoutReport{};
}

} // namespace ProjectR::Server
