#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

namespace ProjectR::Rpc {

// Legacy raw layouts for incoming UE ProcessEvent RPCs. The dispatcher reads
// reflected UFunction parameters by name and uses these layouts only as a
// safe fallback when UE reflection is unavailable.
struct StwMissionStartRpc {
    uint8_t zone = 1;
    uint8_t objective = 0;
    int32_t ssd_level = 1;
};

struct SchematicCraftRpc {
    const char* schematic_id = nullptr;
    int32_t tier = 1;
};

struct HeroLoadoutRpc {
    const char* commander_id = nullptr;
    const char* team_perk_id = nullptr;
    const char* const* support_heroes = nullptr;
    uint32_t support_count = 0;
};

struct FollowerHireRpc {
    const char* npc_template = nullptr;
};

struct FollowerCommandRpc {
    uint8_t command = 0;
    void* target_actor = nullptr;
};

struct RebootPulseRpc {
    void* instigator_controller = nullptr;
};

struct WingsuitFlightRpc {
    float pitch_degrees = 0.0f;
    float delta_seconds = 0.0f;
};

struct SimpleBuildRpc {
    float camera_pitch_degrees = 0.0f;
    float trace_distance_cm = 0.0f;
};

// Dispatches one incoming UE ProcessEvent RPC to the STW campaign manager or
// the modern mechanics manager. Returns true only when this module handled the
// function name; unknown names return false so existing hooks keep working.
bool DispatchIncomingProcessEventRpc(const std::string& function_name,
                                     void* object,
                                     const void* params,
                                     size_t params_size);

} // namespace ProjectR::Rpc
