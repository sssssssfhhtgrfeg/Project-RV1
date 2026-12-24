#pragma once

// McpLoadoutApplier: applies verified MCP/backport cosmetic loadouts (skins,
// edit styles, pickaxes, back blings, gliders, wraps, contrails, music packs,
// banners) to connected players on the active chapter build.
//
// Backported templates are only applied when the template is verified for the
// active build, so legacy builds (v10.40, v18.40, ...) never try to load an
// asset that does not exist in that build and never crash.

#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ProjectR::Server {

struct McpLoadout {
    std::string AccountId;
    std::string CharacterId;
    std::string BackpackId;
    std::string PickaxeId;
    std::string GliderId;
    std::string ContrailId;
    std::string WrapId;
    std::string MusicPackId;
    std::string LoadingScreenId;
    std::string BannerIconId;
    std::string BannerColorId;
    std::string Source; // "catalog", "arena", "cup", "fncs", "backport"
    int Level = 1;
    uint64_t Revision = 0;
    std::vector<std::string> TemplateIds;
};

struct McpLoadoutReport {
    std::string AccountId;
    std::string ActiveBuild;
    std::vector<std::string> AppliedTemplates;
    std::vector<std::string> SkippedTemplates;
    bool Applied = false;
    bool LegacyBuildSafe = true;
};

class McpLoadoutApplier {
public:
    static McpLoadoutApplier& Instance();

    void SetActiveBuild(const std::string& build_version);
    std::string ActiveBuild() const;

    // Register a backport template that is verified to exist on `build_version`.
    // Templates registered for any build become "backport-gated": they are only
    // applied on builds in their verified list.
    void RegisterBackportTemplateForBuild(const std::string& build_version,
                                          const std::string& template_id);
    void SetVerifiedTemplatesForBuild(const std::string& build_version,
                                      const std::vector<std::string>& template_ids);

    bool IsBackportTemplateRegistered(const std::string& template_id) const;
    bool IsTemplateVerifiedForActiveBuild(const std::string& template_id) const;

    // Applies only verified cosmetic slots to the given player controller (or
    // records the loadout when no live UE controller is attached).
    bool ApplyLoadoutToPlayer(void* player_controller, const McpLoadout& loadout,
                              McpLoadoutReport* out_report = nullptr);

    // Replicates a verified loadout to every connected human player. Returns
    // the number of players that received the loadout.
    size_t ReplicateLoadoutToConnected(const McpLoadout& loadout);
    size_t ApplyLoadoutToConnectedPlayers(const McpLoadout& loadout) {
        return ReplicateLoadoutToConnected(loadout);
    }

    std::vector<McpLoadout> Snapshot() const;
    McpLoadoutReport LastReport() const;
    std::string StatusJson() const;

    void ResetForTests();

private:
    McpLoadoutApplier() = default;

    static std::string NormalizeTemplate(const std::string& template_id);
    static uint64_t HashLoadout(const McpLoadout& loadout);
    bool IsTemplateVerifiedLocked(const std::string& normalized) const;

    mutable std::mutex Mutex_;
    std::string ActiveBuild_ = "10.40";
    std::unordered_map<std::string, std::unordered_set<std::string>> VerifiedByBuild_;
    std::unordered_set<std::string> RegisteredBackportTemplates_;
    std::unordered_map<std::string, McpLoadout> AppliedByAccount_;
    McpLoadoutReport LastReport_{};
};

} // namespace ProjectR::Server
