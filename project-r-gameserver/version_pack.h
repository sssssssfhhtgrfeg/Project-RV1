#pragma once

// Version pack loading for ProjectR_GS.
//
// Reads the same `version-packs/<version>.json` files as the Rust backend
// (see version-packs/README.md), registers the pack playlists in the playlist
// registry and exposes the pack default playlist and feature flags.

#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

struct VersionPackInfo {
    bool Loaded = false;
    bool Exact = false;
    std::string RequestedVersion;
    std::string Version;
    std::string Source = "none"; // directory, fallback, none
    std::string FilePath;
    std::string Label;
    std::string EngineLabel;
    int SeasonNum = 0;
    std::string DefaultPlaylist;
    std::vector<std::string> Playlists;
    bool LockerV4 = false;
    bool IoStore = false;
    bool CreativeV2 = false;
    bool MobileBridge = false;
    bool ShopAi = false;
    std::string OfflineArgs;
    std::string Notes;
};

class VersionPackStore {
public:
    static VersionPackStore& Instance();

    // Base folder that holds `version-packs/` (for example the DLL folder).
    void SetBaseDir(const std::string& dir);

    // Loads the pack for `build_version`:
    // 1. exact `<version>.json` from the first folder that has it
    // 2. nearest lower pack from any searched folder (`Exact = false`)
    //
    // Search order: <base_dir>/version-packs,
    // <base_dir>/ProjectR_Data/version-packs, PROJECTR_VERSION_PACKS_DIR,
    // PROJECTR_AUTO_PACKS_DIR, ./version-packs, ./ProjectR_Data/version-packs.
    VersionPackInfo LoadForBuild(const std::string& build_version,
                                 const std::string& extra_dir = "");

    void Clear();
    bool Loaded() const;
    VersionPackInfo Current() const;

    // JSON summary of the loaded pack (or `{"loaded":false,...}`).
    std::string CurrentJson() const;

    // Parses one pack JSON document. Returns false on invalid or incomplete data.
    static bool ParsePackJson(const std::string& json, VersionPackInfo& out);
    static int VersionRank(const std::string& version);
    static std::string NormalizeVersion(const std::string& raw);

private:
    VersionPackStore() = default;

    mutable std::mutex Mutex_;
    VersionPackInfo Current_;
    std::string BaseDir_;
};

} // namespace ProjectR::Server
