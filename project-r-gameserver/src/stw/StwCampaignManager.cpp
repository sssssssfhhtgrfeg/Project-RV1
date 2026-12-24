#include "StwCampaignManager.h"
#include "../../rewards.h"
#include "../../ue_reflection.h"
#include <algorithm>
#include <cctype>
#include <string>
#include <utility>

namespace ProjectR::STW {

extern void* StaticFindObjectSafe(const char* class_name, const char* object_path);
extern void ProcessEventSafe(void* object, const char* function_name, void* params);

StwCampaignManager& StwCampaignManager::Get() {
    static StwCampaignManager instance;
    return instance;
}

bool StwCampaignManager::IsAllowedStwTemplate(const std::string& template_id) const {
    std::string lower = template_id;
    std::transform(lower.begin(), lower.end(), lower.begin(), [](unsigned char c) {
        return static_cast<char>(std::tolower(c));
    });

    const char* blocked_tokens[] = { "tbd", "test_", "dev_", "npc_", "placeholder", "unreleased", "debug_" };
    for (const char* token : blocked_tokens) {
        if (lower.find(token) != std::string::npos) {
            return false;
        }
    }
    return true;
}

void StwCampaignManager::SetPlayerAccount(const std::string& account_id) {
    std::string cleaned;
    cleaned.reserve(std::min<size_t>(account_id.size(), 64));
    for (unsigned char c : account_id) {
        if (cleaned.size() >= 64) break;
        if (std::isalnum(c) || c == '_' || c == '-' || c == '.') {
            cleaned.push_back(static_cast<char>(c));
        } else if (!cleaned.empty() && cleaned.back() != '_') {
            cleaned.push_back('_');
        }
    }
    while (!cleaned.empty() && (cleaned.front() == '.' || cleaned.front() == '_' || cleaned.front() == '-')) {
        cleaned.erase(cleaned.begin());
    }
    if (!cleaned.empty()) player_account_ = std::move(cleaned);
}

void StwCampaignManager::StartMission(StwZone zone, MissionObjectiveType objective, int ssd_level) {
    state_ = StwMissionState{};
    state_.zone = zone;
    state_.objective = objective;
    state_.ssd_level = std::clamp(ssd_level, 1, 10);
    state_.current_wave = 1;
    state_.total_waves = (objective == MissionObjectiveType::StormShieldDefense) ? std::min(5 + (ssd_level / 2), 10) : 3;
    state_.wave_timer_sec = 180.0f;
    state_.msk_phase = MskPhase::MiniBossWave;
    state_.active = true;
    spawn_accumulator_ = 0.0f;
    msk_reward_sent_ = false;
    mission_reward_sent_ = false;
}

void StwCampaignManager::Tick(float delta_seconds) {
    if (!state_.active) return;

    if (state_.objective == MissionObjectiveType::MythicStormKingBoss) {
        SpawnWaveDirector(delta_seconds);
        return;
    }

    state_.wave_timer_sec -= delta_seconds;
    SpawnWaveDirector(delta_seconds);

    if (state_.wave_timer_sec <= 0.0f) {
        if (state_.current_wave < state_.total_waves) {
            state_.current_wave++;
            state_.wave_timer_sec = 180.0f + (state_.current_wave * 15.0f);
        } else {
            state_.active = false;
            SendReward(false);
        }
    }
}

void StwCampaignManager::SpawnWaveDirector(float delta_seconds) {
    spawn_accumulator_ += delta_seconds;
    const float spawn_interval = std::max(1.5f, 5.0f - (static_cast<float>(state_.zone) * 0.5f));
    if (spawn_accumulator_ < spawn_interval) return;
    spawn_accumulator_ = 0.0f;

    const char* enemy_bp = "/Game/Characters/Enemies/Husk/Blueprints/HuskPawn.HuskPawn_C";
    if (state_.current_wave >= 2) {
        enemy_bp = "/Game/Characters/Enemies/Smasher/Blueprints/SmasherPawn.SmasherPawn_C";
    }
    if (state_.zone == StwZone::TwinePeaks || state_.zone == StwZone::MythicStormKing) {
        enemy_bp = "/Game/Characters/Enemies/Taker/Blueprints/TakerPawn.TakerPawn_C";
    }

    if (void* aidirector = StaticFindObjectSafe("FortAIDirector", "/Script/FortniteGame.Default__FortAIDirector")) {
        struct { const char* PawnClassPath; int Count; } params{ enemy_bp, 4 };
        ProcessEventSafe(aidirector, "SpawnHuskWaveBatch", &params);
    }
}

void StwCampaignManager::OnEnemyKilled(const std::string& /*enemy_class*/, bool is_miniboss) {
    if (!state_.active) return;
    if (state_.objective == MissionObjectiveType::MythicStormKingBoss && is_miniboss && state_.msk_phase == MskPhase::MiniBossWave) {
        state_.msk_phase = MskPhase::WeakpointCrystals;
        state_.msk_crystals_destroyed = 0;
    }
}

void StwCampaignManager::OnMskCrystalDestroyed() {
    if (!state_.active || state_.msk_phase != MskPhase::WeakpointCrystals) return;
    state_.msk_crystals_destroyed++;
    if (state_.msk_crystals_destroyed >= 3) {
        state_.msk_phase = MskPhase::HornDamageWindow;
    }
}

void StwCampaignManager::OnMskHornBroken() {
    if (!state_.active || state_.msk_phase != MskPhase::HornDamageWindow) return;
    state_.msk_horns_broken++;
    if (state_.msk_horns_broken >= 2) {
        state_.msk_phase = MskPhase::FinalEnrage;
        GrantMskMythicCache();
    } else {
        state_.msk_phase = MskPhase::MiniBossWave;
    }
}

void StwCampaignManager::CompleteMission() {
    if (!state_.active) return;
    if (state_.objective == MissionObjectiveType::MythicStormKingBoss) {
        GrantMskMythicCache();
        return;
    }
    state_.current_wave = state_.total_waves;
    state_.wave_timer_sec = 0.0f;
    state_.active = false;
    SendReward(false);
}

void StwCampaignManager::GrantMskMythicCache() {
    state_.msk_phase = MskPhase::Victory;
    state_.active = false;
    if (msk_reward_sent_) return;
    msk_reward_sent_ = true;
    mission_reward_sent_ = true;
    SendReward(true);
}

void StwCampaignManager::SendReward(bool msk_cache) {
    if (msk_cache) {
        if (!msk_reward_sent_) {
            msk_reward_sent_ = true;
            mission_reward_sent_ = true;
        }
    } else {
        if (mission_reward_sent_) return;
        mission_reward_sent_ = true;
    }

    ProjectR::Server::MatchRewardPayload payload;
    payload.mode = "save_the_world";
    payload.account_id = player_account_.empty() ? std::string("ProjectR_OfflineUser") : player_account_;
    payload.playlist_id = "SaveTheWorld";
    payload.is_bot = false;
    payload.stw_mission_completed = true;
    if (msk_cache) {
        payload.msk_mythic_cache = true;
        payload.reward_source = "msk_mythic_cache";
        payload.stw_mission_id = "MythicStormKing";
        payload.hero_xp = 2500;
        payload.schematics = {
            "Schematic:SID_Launcher_StormKing_WRATH_T05",
            "Schematic:SID_Sword_StormKing_RAVAGER_T05",
            "Schematic:SID_Pistol_StormKing_ONSLAUGHT_T05",
            "Schematic:SID_Hardware_StormKing_FURY_T05",
            "Schematic:SID_Launcher_StormKing_SCOURGE_T05",
        };
    } else if (state_.zone == StwZone::Ventures) {
        payload.reward_source = "venture_mission_completion";
        payload.stw_mission_id = "Ventures_Mission";
        payload.hero_xp = 250 + static_cast<uint64_t>(state_.ssd_level) * 25;
        payload.venture_xp = 1500 + static_cast<uint64_t>(state_.ssd_level) * 100;
        payload.schematics = {"Schematic:Schematic_Ventures_ProjectR"};
    } else if (state_.objective == MissionObjectiveType::StormShieldDefense) {
        payload.reward_source = "ssd_completion";
        payload.stw_mission_id = "SSD_" + std::to_string(state_.ssd_level);
        payload.hero_xp = 1000 + static_cast<uint64_t>(state_.ssd_level) * 250;
        payload.schematics = {"Schematic:Schematic_SSD_ProjectR"};
    } else {
        payload.reward_source = "stw_mission_completion";
        payload.stw_mission_id = "STW_Mission";
        payload.hero_xp = 500;
        payload.venture_xp = 100;
        payload.schematics = {"Schematic:Schematic_ProjectR_Reward"};
    }
    if (payload.schematics.empty()) {
        payload.schematics.push_back("Schematic:Schematic_ProjectR_Reward");
    }
    ProjectR::Server::RewardReporter::Instance().PostMatchReward(payload);
}

bool StwCampaignManager::CraftSchematic(void* player_controller, const std::string& schematic_id, int tier) {
    if (!player_controller || !IsAllowedStwTemplate(schematic_id)) return false;
    struct {
        const char* SchematicId;
        int Tier;
        int Quantity;
    } params{ schematic_id.c_str(), std::clamp(tier, 1, 5), 1 };
    ProcessEventSafe(player_controller, "ServerCraftSchematic", &params);
    return true;
}

bool StwCampaignManager::CraftWorldItem(void* player_controller, const std::string& schematic_id, int tier) {
    if (!player_controller || !IsAllowedStwTemplate(schematic_id)) return false;
    struct {
        const char* SchematicId;
        int Tier;
        int Quantity;
    } params{ schematic_id.c_str(), std::clamp(tier, 1, 5), 1 };
    // `CraftWorldItem` is the MCP operation name; route it to the same safe
    // reflected craft call used by STW gameplay so crafted weapons/traps land
    // in the persisted campaign backpack.
    ProcessEventSafe(player_controller, "CraftWorldItem", &params);
    ProcessEventSafe(player_controller, "ServerCraftSchematic", &params);
    return true;
}

void StwCampaignManager::ApplyHeroLoadout(void* player_controller, const HeroLoadout& loadout) {
    if (!player_controller || !IsAllowedStwTemplate(loadout.commander_id)) return;
    struct {
        const char* CommanderId;
        const char* TeamPerkId;
    } params{ loadout.commander_id.c_str(), loadout.team_perk_id.c_str() };
    ProcessEventSafe(player_controller, "ServerApplyHeroLoadout", &params);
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

} // namespace ProjectR::STW
