#pragma once

// Dynamic playlist and asset discovery for the mounted Fortnite build.
// Sources: Unreal GObjects reflection, mounted build files (.pak/.utoc
// identifier scan) and the built-in cross-build catalog. Everything found is
// exposed to the Rust backend for its playlist selector.

#include "ue_reflection.h"
#include "version_pack.h"

#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

struct DiscoveredAsset {
    std::string Name;
    std::string ClassName;
    std::string Path;
};

struct DiscoveredPlaylist {
    std::string Id;
    std::string DisplayName;
    std::string ClassName;
    std::string Path;
    std::string Family;
    std::vector<std::string> Tags;
    bool FromBuild = false;
};

class PlaylistRegistry {
public:
    static PlaylistRegistry& Instance();

    // Scans GObjects through the reflection layer and refreshes the registry.
    void Scan(ProjectR::UE::ReflectionResolver& resolver);

    // Scans mounted build files (*.pak, *.utoc, *.ucas, *.ini, *.json) for
    // playlist / playset / weapon / AI / NPC / zone identifiers.
    void ScanMountedBuildDirectory(const std::string& directory, int max_files = 512,
                                   size_t max_bytes_per_file = 4 * 1024 * 1024);

    // Scans the directory from PROJECTR_FORTNITE_DIR when set.
    void ScanConfiguredBuildDirectory();

    // Registers the playlists of a version pack (version-packs/<version>.json).
    void ApplyVersionPack(const VersionPackInfo& pack);

    void AddPlaylistCandidate(const std::string& raw_name, const std::string& class_name,
                              const std::string& path, bool from_build,
                              const std::vector<std::string>& extra_tags = {});
    void AddAsset(const DiscoveredAsset& asset, bool from_build);

    const std::vector<DiscoveredPlaylist>& Playlists() const;
    const DiscoveredPlaylist* Find(const std::string& id) const;
    const std::vector<DiscoveredAsset>& Assets() const;
    std::vector<std::string> AssetsByKind(const std::string& kind) const;
    std::vector<std::string> PlaylistTagsFor(const std::string& id) const;

    size_t PlaylistCount() const;
    size_t AssetCount() const;
    size_t BuildPlaylistCount() const;
    bool HasBuildAssets() const;

    // JSON accepted by POST /api/projectr/registry/discovered.
    std::string BuildDiscoveryJson(const std::string& build_version = "") const;
    // POSTs the snapshot to the local Rust backend.
    bool PushDiscoveryToBackend(const std::string& build_version = "", int port = 3551) const;

    void Clear();

private:
    PlaylistRegistry() = default;
    void SeedBuiltinCatalogLocked();

    mutable std::mutex Mutex_;
    std::vector<DiscoveredPlaylist> Playlists_;
    std::vector<DiscoveredAsset> Assets_;
    bool Seeded_ = false;
};

} // namespace ProjectR::Server
