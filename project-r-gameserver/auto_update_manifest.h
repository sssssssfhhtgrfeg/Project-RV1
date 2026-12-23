#pragma once

// Auto-update manifest reader for ProjectR_GS.
//
// The Rust auto-updater writes data/auto_update_manifest.json (and mirrors it
// in ProjectR_Data/) keyed by Fortnite build version. The game server reads
// that manifest so new weapons, bots, bosses, vehicles, sidekicks, abilities
// and cosmetics are available to the sandbox commands without rebuilding.

#include <array>
#include <cstddef>
#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

struct AutoAsset {
    std::string Id;
    std::string Name;
    std::string Kind;
    std::string TemplateId;
    std::string Path;
    std::string Source;
};

enum class AutoAssetCategory : size_t {
    Weapons = 0,
    Bots,
    Bosses,
    Vehicles,
    Sidekicks,
    Abilities,
    Cosmetics,
    Passes,
    Storefront,
    Count,
};

constexpr size_t kAutoAssetCategoryCount = static_cast<size_t>(AutoAssetCategory::Count);

const char* AutoCategoryName(AutoAssetCategory category);
bool ParseAutoCategory(const std::string& text, AutoAssetCategory& out);
std::vector<AutoAssetCategory> AllAutoCategories();

struct AutoUpdateManifest {
    bool Loaded = false;
    int Schema = 1;
    std::string UpdatedAt;
    std::string BuildVersion;
    std::string SourcePath;
    int AesKeyCount = 0;
    std::array<std::vector<AutoAsset>, kAutoAssetCategoryCount> Categories;

    size_t Count(AutoAssetCategory category) const;
    size_t TotalCount() const;
};

class AutoUpdateManifestStore {
public:
    static AutoUpdateManifestStore& Instance();

    // Base folder checked first (usually the DLL / EXE folder).
    void SetBaseDir(const std::string& dir);

    // Search PROJECTR_AUTO_UPDATE_MANIFEST, data/auto_update_manifest.json and
    // ProjectR_Data/auto_update_manifest.json under cwd and the base dir.
    bool Reload();
    bool ReloadFromFile(const std::string& path);
    bool ReloadFromJson(const std::string& json, const std::string& source = "");

    AutoUpdateManifest Snapshot() const;
    std::string ManifestPath() const;
    bool Loaded() const;
    void Clear();

    std::vector<AutoAsset> RawAssets(AutoAssetCategory category) const;
    // Manifest entries, or built-in fallbacks when the manifest has none.
    std::vector<AutoAsset> Assets(AutoAssetCategory category) const;
    std::vector<std::string> AssetNames(AutoAssetCategory category,
                                        const std::string& filter = "") const;
    bool FindAsset(AutoAssetCategory category, const std::string& query, AutoAsset& out) const;
    bool FindAssetAny(const std::vector<AutoAssetCategory>& categories, const std::string& query,
                      AutoAsset& out) const;

    static bool ParseManifestJson(const std::string& json, AutoUpdateManifest& out);
    static std::vector<std::string> CandidatePaths(const std::string& base_dir);
    static std::vector<AutoAsset> BuiltinAssets(AutoAssetCategory category);
    static AutoAsset BuiltinAsset(const char* id, const char* kind, const char* template_id = "");

private:
    AutoUpdateManifestStore() = default;
    void EnsureFresh() const;
    static std::string ExecutableDir();

    mutable std::mutex Mutex_;
    mutable AutoUpdateManifest Manifest_;
    mutable std::string BaseDir_;
    mutable long long LastWriteTicks_ = 0;
    mutable uintmax_t LastSize_ = 0;
};

} // namespace ProjectR::Server
