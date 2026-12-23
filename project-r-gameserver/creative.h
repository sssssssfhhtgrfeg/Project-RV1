#pragma once

// Creative Mode: Creative Phone grant (WID_CreativeTool), playset loading
// (PID_Playset_*), placed prop/device tracking with auto-save and backend
// island save/load through /fortnite/api/game/v2/creative/island/<code>/save.

#include "ue_reflection.h"

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

namespace ProjectR::Server {

using ProjectR::UE::FVector;
using ProjectR::UE::FQuat;
using ProjectR::UE::FRotator;
using ProjectR::UE::FTransform;
using ProjectR::UE::UObject;

struct CreativePlacedActor {
    std::string Id;
    std::string AssetPath;
    std::string DeviceClass;
    FVector Location{};
    FRotator Rotation{};
    FVector Scale{1.0, 1.0, 1.0};
    std::string PropertiesJson;
};

class CreativeManager {
public:
    static CreativeManager& Instance();

    void Initialize();
    void ResetForMatch();

    // Grants WID_CreativeTool through K2_GiveItemToPlayer on Creative playlists.
    bool GrantCreativePhone(ProjectR::UE::UObject* player_controller);
    // Kept for hook naming compatibility.
    void OnPlayerGrantCreativePhone(ProjectR::UE::UObject* player_controller) {
        (void)GrantCreativePhone(player_controller);
    }

    // Playsets discovered from the mounted build (PID_Playset_*).
    std::vector<std::string> AvailablePlaysets() const;
    bool LoadPlayset(const std::string& playset_id_or_name, const FVector& origin);

    // Loading via Playground portals / consoles.
    bool OpenPlaysetPortal(ProjectR::UE::UObject* player_controller, const std::string& playset_name,
                           const FVector& origin);

    // Placed actors and devices.
    bool SpawnPlacedActor(const CreativePlacedActor& actor);
    bool RegisterBuildingActor(const std::string& asset_path, const FVector& location,
                               const FRotator& rotation, const FVector& scale = FVector(1, 1, 1),
                               const std::string& properties_json = "");
    size_t PlacedCount() const;
    std::vector<CreativePlacedActor> PlacedActors() const;

    void MarkDirty();
    void Tick(double delta_seconds);

    // Save format matches the Rust creative.rs CreativeIslandDocument.
    std::string SaveIslandJson() const;
    bool LoadIslandJson(const std::string& json);
    bool SaveIslandToBackend(const std::string& island_code = "");
    bool WriteLocalSave(const std::string& directory);
    bool LoadLocalSave(const std::string& directory);

    std::string IslandCode() const;
    void SetIslandCode(const std::string& code);
    uint64_t Revision() const;

    // Snapshot of the JSON for backend `/api/projectr/creative/islands` debug.
    std::string Describe() const;

private:
    CreativeManager() = default;
    ProjectR::UE::UObject* SpawnBuildingActorReflected(const CreativePlacedActor& actor);

    mutable std::mutex Mutex_;
    std::vector<CreativePlacedActor> Actors_;
    std::vector<std::string> Playsets_;
    std::string IslandCode_ = "projectr-island";
    uint64_t Revision_ = 0;
    bool Dirty_ = false;
    double AutoSaveTimer_ = 0.0;
    uint64_t NextActorId_ = 1;
    bool Initialized_ = false;
};

} // namespace ProjectR::Server
