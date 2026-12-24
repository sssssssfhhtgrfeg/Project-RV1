#include "ProcessEventRpcBindings.h"

#include "../gameplay/ModernMechanics.h"
#include "../stw/StwCampaignManager.h"
#include "../../ue_helpers.h"
#include "../../ue_reflection.h"

#include <algorithm>
#include <cctype>
#include <cstring>
#include <initializer_list>
#include <string>
#include <utility>

namespace ProjectR::Rpc {

namespace {

template <typename T>
bool ReadStruct(const void* params, size_t params_size, T& out) {
    if (!params || params_size < sizeof(T)) return false;
    std::memcpy(&out, params, sizeof(T));
    return true;
}

std::string ReadBoundedCString(const char* ptr, size_t max_len = 160) {
    if (!ptr) return {};
    const uintptr_t base = reinterpret_cast<uintptr_t>(ptr);
    if (base < 0x10000) return {};
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    std::string out;
    out.reserve(32);
    for (size_t i = 0; i < max_len; ++i) {
        char c = '\0';
        if (!reflection.ReadBytes(reinterpret_cast<const void*>(base + i), &c, 1)) {
            out.clear();
            break;
        }
        if (c == '\0') break;
        if (static_cast<unsigned char>(c) < 0x20 || c == 0x7F) {
            out.clear();
            break;
        }
        out.push_back(c);
    }
    return out;
}

std::string ReadInlineString(const void* params, size_t params_size, size_t max_len = 160) {
    if (!params || params_size == 0) return {};
    const size_t limit = std::min(params_size, max_len);
    const uintptr_t base = reinterpret_cast<uintptr_t>(params);
    if (base < 0x10000) return {};
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    std::string out;
    out.reserve(limit);
    bool found_terminator = false;
    for (size_t i = 0; i < limit; ++i) {
        char c = '\0';
        if (!reflection.ReadBytes(reinterpret_cast<const void*>(base + i), &c, 1)) return {};
        if (c == '\0') {
            found_terminator = true;
            break;
        }
        if (static_cast<unsigned char>(c) < 0x20 || c == 0x7F) return {};
        out.push_back(c);
    }
    if (!found_terminator && params_size > max_len) return {};
    return out;
}

std::string ReadStringField(const void* params, size_t params_size) {
    if (!params || params_size == 0) return {};
    if (params_size >= sizeof(const char*)) {
        const char* ptr = nullptr;
        std::memcpy(&ptr, params, sizeof(ptr));
        std::string value = ReadBoundedCString(ptr);
        if (!value.empty()) return value;
    }
    return ReadInlineString(params, params_size);
}

uint8_t ReadByteAt(const void* params, size_t params_size, size_t offset, uint8_t fallback) {
    if (!params || offset >= params_size) return fallback;
    uint8_t value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

int32_t ReadIntAt(const void* params, size_t params_size, size_t offset, int32_t fallback) {
    if (!params || offset + sizeof(int32_t) > params_size) return fallback;
    int32_t value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

float ReadFloatAt(const void* params, size_t params_size, size_t offset, float fallback) {
    if (!params || offset + sizeof(float) > params_size) return fallback;
    float value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

bool IsName(const std::string& function_name, std::initializer_list<const char*> names) {
    for (const char* name : names) {
        if (function_name == name) return true;
    }
    return false;
}

void UpdateStwAccountFromObject(ProjectR::STW::StwCampaignManager& stw, void* object) {
    if (!object) return;
    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
    if (!reflection.IsInitialized()) return;
    auto* controller = static_cast<ProjectR::UE::UObject*>(object);
    if (!reflection.IsValidObject(controller)) return;
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    if (!account.empty()) stw.SetPlayerAccount(account);
}

} // namespace

bool DispatchIncomingProcessEventRpc(const std::string& function_name,
                                     void* object,
                                     const void* params,
                                     size_t params_size) {
    if (function_name.empty()) return false;

    auto& stw = ProjectR::STW::StwCampaignManager::Get();
    auto& modern = ProjectR::Gameplay::ModernMechanicsManager::Get();

    // ----- Save the World campaign RPCs -----
    if (IsName(function_name, {"ServerStartSTWMission", "ServerStartStwMission", "ServerStartMission",
                               "StartSTWMission", "StartMission"})) {
        StwMissionStartRpc start{};
        if (params && params_size > 0) {
            start.zone = ReadByteAt(params, params_size, 0, start.zone);
            start.objective = ReadByteAt(params, params_size, 1, start.objective);
            start.ssd_level = ReadIntAt(params, params_size, 4, start.ssd_level);
        }
        const uint8_t zone_value = std::clamp<uint8_t>(start.zone, 1, 7);
        const uint8_t objective_value = std::clamp<uint8_t>(start.objective, 0, 5);
        UpdateStwAccountFromObject(stw, object);
        stw.StartMission(static_cast<ProjectR::STW::StwZone>(zone_value),
                         static_cast<ProjectR::STW::MissionObjectiveType>(objective_value),
                         start.ssd_level);
        return true;
    }
    if (IsName(function_name, {"ServerCompleteSTWMission", "ServerCompleteStwMission",
                               "ServerCompleteMission", "CompleteSTWMission", "CompleteStwMission"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.CompleteMission();
        return true;
    }
    if (IsName(function_name, {"OnMskCrystalDestroyed", "ServerMskCrystalDestroyed",
                               "ServerDamageMskCrystal", "DamageMskCrystal"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.OnMskCrystalDestroyed();
        return true;
    }
    if (IsName(function_name, {"OnMskHornBroken", "ServerMskHornBroken", "ServerDamageMskHorn",
                               "DamageMskHorn"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.OnMskHornBroken();
        return true;
    }
    if (IsName(function_name, {"OnMskDefeated", "ServerMskDefeated", "ServerMskVictory", "MskVictory"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.GrantMskMythicCache();
        return true;
    }
    if (IsName(function_name, {"ServerCraftSchematic", "CraftSchematic"})) {
        SchematicCraftRpc craft{};
        std::string schematic_id;
        if (ReadStruct(params, params_size, craft) && craft.schematic_id) {
            schematic_id = ReadBoundedCString(craft.schematic_id);
        }
        if (schematic_id.empty()) schematic_id = ReadStringField(params, params_size);
        const int32_t tier = ReadIntAt(params, params_size, 8, craft.tier > 0 ? craft.tier : 1);
        return schematic_id.empty() ? false : stw.CraftSchematic(object, schematic_id, tier);
    }
    if (IsName(function_name, {"ServerApplyHeroLoadout", "ApplyHeroLoadout"})) {
        HeroLoadoutRpc rpc{};
        ProjectR::STW::HeroLoadout loadout;
        if (ReadStruct(params, params_size, rpc)) {
            loadout.commander_id = ReadBoundedCString(rpc.commander_id);
            loadout.team_perk_id = ReadBoundedCString(rpc.team_perk_id);
            if (rpc.support_heroes && rpc.support_count > 0) {
                const uint32_t count = std::min<uint32_t>(rpc.support_count, 6);
                for (uint32_t i = 0; i < count; ++i) {
                    const char* hero = nullptr;
                    auto& reflection = ProjectR::UE::ReflectionResolver::Instance();
                    if (!reflection.ReadBytes(rpc.support_heroes + i, &hero, sizeof(hero)) || !hero) continue;
                    std::string hero_id = ReadBoundedCString(hero);
                    if (!hero_id.empty()) loadout.support_heroes.push_back(std::move(hero_id));
                }
            }
        }
        if (loadout.commander_id.empty()) loadout.commander_id = ReadStringField(params, params_size);
        if (loadout.commander_id.empty()) return false;
        stw.ApplyHeroLoadout(object, loadout);
        return true;
    }

    // ----- Followers, DBNO, Reboot Van, Wingsuit and Simple Building RPCs -----
    if (IsName(function_name, {"ServerSpawnHireableFollower", "ServerHireFollowerNpc", "HireFollowerNpc"})) {
        FollowerHireRpc rpc{};
        std::string npc_template;
        if (ReadStruct(params, params_size, rpc) && rpc.npc_template) {
            npc_template = ReadBoundedCString(rpc.npc_template);
        }
        if (npc_template.empty()) npc_template = ReadStringField(params, params_size);
        modern.HireFollowerNpc(object, npc_template);
        return true;
    }
    if (IsName(function_name, {"ExecuteFollowerCommand", "ServerExecuteFollowerCommand",
                               "ServerIssueFollowerCommand", "IssueFollowerCommand"})) {
        FollowerCommandRpc rpc{};
        const uint8_t default_command = ReadByteAt(params, params_size, 0, static_cast<uint8_t>(ProjectR::Gameplay::FollowerCommand::Follow));
        void* target_actor = nullptr;
        if (ReadStruct(params, params_size, rpc)) {
            target_actor = rpc.target_actor;
        } else if (params_size >= sizeof(void*) * 2) {
            std::memcpy(&target_actor, static_cast<const uint8_t*>(params) + sizeof(void*), sizeof(void*));
        }
        const uint8_t command_id = std::clamp<uint8_t>(params_size >= 1 ? ReadByteAt(params, params_size, 0, default_command) : default_command, 0, 4);
        modern.IssueFollowerCommand(object, static_cast<ProjectR::Gameplay::FollowerCommand>(command_id), target_actor);
        return true;
    }
    if (IsName(function_name, {"ServerStartSelfRevive", "ServerSelfRevive", "TryStartSelfRevive",
                               "ServerTryStartSelfRevive"})) {
        modern.TryStartSelfRevive(object);
        return true;
    }
    if (IsName(function_name, {"ServerCancelSelfRevive", "ServerDamageCancelSelfRevive",
                               "ServerOnPawnDamaged", "OnPawnDamaged"})) {
        modern.OnPawnDamaged(object);
        return true;
    }
    if (IsName(function_name, {"EnableDrivableRebootVan", "ServerEnableDrivableRebootVan",
                               "ServerSetDrivableRebootVanMode"})) {
        modern.EnableDrivableRebootVan(object);
        return true;
    }
    if (IsName(function_name, {"ServerExecuteSquadReboot", "ServerTriggerMobileRebootPulse",
                               "TriggerMobileRebootPulse", "ServerRebootVanPulse"})) {
        RebootPulseRpc rpc{};
        void* instigator = nullptr;
        if (ReadStruct(params, params_size, rpc)) {
            instigator = rpc.instigator_controller;
        } else if (params && params_size >= sizeof(void*)) {
            std::memcpy(&instigator, params, sizeof(void*));
        }
        modern.TriggerMobileRebootPulse(object, instigator);
        return true;
    }
    if (IsName(function_name, {"ServerActivateWingsuitGlide", "ServerDeployWingsuit", "DeployWingsuit"})) {
        modern.DeployWingsuit(object);
        return true;
    }
    if (IsName(function_name, {"ServerUpdateWingsuitKinematics", "ServerUpdateWingsuitFlight",
                               "UpdateWingsuitFlight"})) {
        float pitch = ReadFloatAt(params, params_size, 0, 0.0f);
        float delta_seconds = ReadFloatAt(params, params_size, 4, 0.0f);
        if (params && params_size >= sizeof(float) * 3) {
            // Raw kinematics payload (ForwardSpeed, SinkRate, DeltaTime):
            // invert forward speed into a pitch in the wingsuit clamp range.
            const float forward_speed = ReadFloatAt(params, params_size, 0, 1450.0f);
            delta_seconds = ReadFloatAt(params, params_size, 8, 0.0f);
            pitch = std::clamp((1450.0f - forward_speed) / 18.0f, -65.0f, 45.0f);
        } else if (params && params_size >= sizeof(WingsuitFlightRpc)) {
            WingsuitFlightRpc rpc{};
            std::memcpy(&rpc, params, sizeof(rpc));
            pitch = rpc.pitch_degrees;
            delta_seconds = rpc.delta_seconds;
        }
        modern.UpdateWingsuitFlight(object, pitch, delta_seconds);
        return true;
    }
    if (IsName(function_name, {"ServerPlaceSimpleBuildingPiece", "ServerExecuteSimpleBuild",
                               "ExecuteSimpleBuild"})) {
        SimpleBuildRpc rpc{};
        if (ReadStruct(params, params_size, rpc)) {
            modern.ExecuteSimpleBuild(object, rpc.camera_pitch_degrees, rpc.trace_distance_cm);
        } else {
            const float pitch = ReadFloatAt(params, params_size, 0, 0.0f);
            const float trace = ReadFloatAt(params, params_size, 4, 0.0f);
            modern.ExecuteSimpleBuild(object, pitch, trace);
        }
        return true;
    }

    return false;
}

} // namespace ProjectR::Rpc
