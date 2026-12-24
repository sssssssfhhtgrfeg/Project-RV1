#pragma once
#include <cstdint>
#include <string>
#include <unordered_map>

namespace ProjectR::Gameplay {

enum class FollowerCommand : uint8_t {
    Follow,
    HoldPosition,
    AttackTarget,
    ReviveTeammate,
    Dismiss
};

enum class SimpleBuildPiece : uint8_t {
    Wall,
    Floor,
    Ramp,
    Roof
};

struct SelfReviveState {
    bool active = false;
    float remaining_sec = 10.0f;
};

class ModernMechanicsManager {
public:
    static ModernMechanicsManager& Get();

    void HireFollowerNpc(void* player_controller, const std::string& npc_template);
    void IssueFollowerCommand(void* player_controller, FollowerCommand cmd, void* target_actor = nullptr);

    bool TryStartSelfRevive(void* player_pawn);
    void OnPawnDamaged(void* player_pawn);
    void TickSelfRevives(float delta_seconds);

    void EnableDrivableRebootVan(void* reboot_van_actor);
    void TriggerMobileRebootPulse(void* reboot_van_actor, void* instigator_controller);

    void DeployWingsuit(void* player_pawn);
    void UpdateWingsuitFlight(void* player_pawn, float pitch_degrees, float delta_seconds);

    SimpleBuildPiece ResolveSimpleBuildPiece(float camera_pitch_degrees, float trace_distance_cm) const;
    void ExecuteSimpleBuild(void* player_controller, float camera_pitch_degrees, float trace_distance_cm);

private:
    ModernMechanicsManager() = default;
    std::unordered_map<void*, void*> player_followers_;
    std::unordered_map<void*, SelfReviveState> self_revives_;
};

} // namespace ProjectR::Gameplay
