#include "ModernMechanics.h"
#include "../../ue_reflection.h"
#include <algorithm>

namespace ProjectR::Gameplay {

extern void* StaticFindObjectSafe(const char* class_name, const char* object_path);
extern void ProcessEventSafe(void* object, const char* function_name, void* params);

ModernMechanicsManager& ModernMechanicsManager::Get() {
    static ModernMechanicsManager instance;
    return instance;
}

void ModernMechanicsManager::HireFollowerNpc(void* player_controller, const std::string& npc_template) {
    if (!player_controller) return;
    struct {
        const char* NpcTemplate;
        void* OutSpawnedFollower;
    } params{ npc_template.c_str(), nullptr };

    ProcessEventSafe(player_controller, "ServerSpawnHireableFollower", &params);
    if (params.OutSpawnedFollower) {
        player_followers_[player_controller] = params.OutSpawnedFollower;
    }
}

void ModernMechanicsManager::IssueFollowerCommand(void* player_controller, FollowerCommand cmd, void* target_actor) {
    auto it = player_followers_.find(player_controller);
    if (it == player_followers_.end() || !it->second) return;

    struct {
        uint8_t CommandId;
        void* TargetActor;
    } params{ static_cast<uint8_t>(cmd), target_actor };

    ProcessEventSafe(it->second, "ExecuteFollowerCommand", &params);
    if (cmd == FollowerCommand::Dismiss) {
        player_followers_.erase(it);
    }
}

bool ModernMechanicsManager::TryStartSelfRevive(void* player_pawn) {
    if (!player_pawn) return false;
    self_revives_[player_pawn] = SelfReviveState{ true, 10.0f };
    ProcessEventSafe(player_pawn, "MulticastStartSelfReviveAnim", nullptr);
    return true;
}

void ModernMechanicsManager::OnPawnDamaged(void* player_pawn) {
    auto it = self_revives_.find(player_pawn);
    if (it != self_revives_.end() && it->second.active) {
        it->second.active = false;
        ProcessEventSafe(player_pawn, "MulticastCancelSelfReviveAnim", nullptr);
    }
}

void ModernMechanicsManager::TickSelfRevives(float delta_seconds) {
    for (auto it = self_revives_.begin(); it != self_revives_.end();) {
        if (!it->second.active) {
            it = self_revives_.erase(it);
            continue;
        }
        it->second.remaining_sec -= delta_seconds;
        if (it->second.remaining_sec <= 0.0f) {
            void* pawn = it->first;
            struct {
                float NewHealth;
                float NewShield;
            } revive_params{ 100.0f, 50.0f };
            ProcessEventSafe(pawn, "ServerCompleteSelfRevive", &revive_params);
            it = self_revives_.erase(it);
        } else {
            ++it;
        }
    }
}

void ModernMechanicsManager::EnableDrivableRebootVan(void* reboot_van_actor) {
    if (!reboot_van_actor) return;
    struct { bool bEnableVehiclePhysics; bool bKeepRebootBeaconActive; } params{ true, true };
    ProcessEventSafe(reboot_van_actor, "SetDrivableRebootVanMode", &params);
}

void ModernMechanicsManager::TriggerMobileRebootPulse(void* reboot_van_actor, void* instigator_controller) {
    if (!reboot_van_actor || !instigator_controller) return;
    struct { void* Instigator; } params{ instigator_controller };
    ProcessEventSafe(reboot_van_actor, "ServerExecuteSquadReboot", &params);
}

void ModernMechanicsManager::DeployWingsuit(void* player_pawn) {
    if (!player_pawn) return;
    ProcessEventSafe(player_pawn, "ServerActivateWingsuitGlide", nullptr);
}

void ModernMechanicsManager::UpdateWingsuitFlight(void* player_pawn, float pitch_degrees, float delta_seconds) {
    if (!player_pawn) return;
    const float clamped_pitch = std::clamp(pitch_degrees, -65.0f, 45.0f);
    const float forward_speed = 1450.0f + (-clamped_pitch * 18.0f);
    const float sink_rate = std::max(80.0f, 320.0f + (-clamped_pitch * 14.0f));

    struct {
        float ForwardSpeed;
        float SinkRate;
        float DeltaTime;
    } params{ forward_speed, sink_rate, delta_seconds };

    ProcessEventSafe(player_pawn, "ServerUpdateWingsuitKinematics", &params);
}

SimpleBuildPiece ModernMechanicsManager::ResolveSimpleBuildPiece(float camera_pitch_degrees, float trace_distance_cm) const {
    if (camera_pitch_degrees <= -48.0f) {
        return SimpleBuildPiece::Floor;
    }
    if (camera_pitch_degrees >= 45.0f) {
        return SimpleBuildPiece::Roof;
    }
    if (camera_pitch_degrees <= -15.0f && trace_distance_cm > 260.0f) {
        return SimpleBuildPiece::Ramp;
    }
    return SimpleBuildPiece::Wall;
}

void ModernMechanicsManager::ExecuteSimpleBuild(void* player_controller, float camera_pitch_degrees, float trace_distance_cm) {
    if (!player_controller) return;
    const SimpleBuildPiece piece = ResolveSimpleBuildPiece(camera_pitch_degrees, trace_distance_cm);
    struct {
        uint8_t PieceType;
    } params{ static_cast<uint8_t>(piece) };

    ProcessEventSafe(player_controller, "ServerPlaceSimpleBuildingPiece", &params);
}

// Runtime reflection bridge: routes the safe helpers above through the existing
// universal UE4.16-UE5.5 reflection core (object array, class checks, validated
// ProcessEvent pointer, and SEH-guarded memory reads).
void* StaticFindObjectSafe(const char* class_name, const char* object_path) {
    if (!object_path || !*object_path) return nullptr;
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    if (!reflection.IsInitialized()) return nullptr;
    ProjectR::UE::UObject* object = reflection.FindObject(object_path);
    if (!object) {
        const std::string raw(object_path);
        const size_t sep = raw.find_last_of("./");
        const std::string leaf = sep == std::string::npos ? raw : raw.substr(sep + 1);
        if (!leaf.empty()) object = reflection.FindObjectFast(leaf);
    }
    if (!object) return nullptr;
    if (class_name && *class_name && !reflection.IsA(object, class_name)) return nullptr;
    return object;
}

void ProcessEventSafe(void* object, const char* function_name, void* params) {
    if (!object || !function_name || !*function_name) return;
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    if (!reflection.IsInitialized()) return;
    auto* target = static_cast<ProjectR::UE::UObject*>(object);
    if (!reflection.IsValidObject(target)) return;
    ProjectR::UE::UObject* cls = reflection.GetClass(target);
    if (!cls) return;
    ProjectR::UE::UObject* function = nullptr;
    if (!reflection.FindFunctionChecked(cls, function_name, &function) || !function) return;
    reflection.ProcessEvent(target, function, params);
}

} // namespace ProjectR::Gameplay
