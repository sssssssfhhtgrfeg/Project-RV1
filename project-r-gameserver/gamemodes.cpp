#include "gamemodes.h"

#include "bots.h"
#include "crash_handler.h"
#include "creative.h"
#include "events.h"
#include "fncs.h"
#include "gameserver_net.h"
#include "hardware_scaler.h"
#include "gameplay_modern.h"
#include "metaverse.h"
#include "mcp_loadout_applier.h"
#include "npcs.h"
#include "playlist_registry.h"
#include "replays.h"
#include "rewards.h"
#include "sandbox.h"
#include "stw.h"
#include "version_pack.h"
#include "src/stw/StwCampaignManager.h"
#include "src/gameplay/ModernMechanics.h"

#include <algorithm>
#include <atomic>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <mutex>
#include <thread>

namespace ProjectR::Server {

namespace {
CompetitiveRuleSet CompetitiveRulesForPlaylist(const std::string& build_version,
                                               const PlaylistRules& rules);
void ApplyCompetitiveRulesToRuntime(const std::string& build_version, const PlaylistRules& rules);
} // namespace

namespace {

std::atomic<bool> g_running{false};
std::atomic<uint32_t> g_tick_rate{60};
std::atomic<uint64_t> g_tick_count{0};
std::mutex g_playlist_mtx;
std::string g_playlist_id = "Playlist_DefaultSolo";
std::string g_build_version = "31.40";
std::atomic<bool> g_playlist_explicit{false};
PlaylistRules g_rules;
MatchRuntime g_runtime;
std::thread g_tick_thread;
std::atomic<bool> g_replay_started{false};

std::string Lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

bool IsLateGamePlaylist(const std::string& playlist_id) {
    const std::string id = Lower(playlist_id);
    return id.find("lategame") != std::string::npos ||
           id.find("late_game") != std::string::npos ||
           id.find("bluecheese") != std::string::npos ||
           id.find("late game") != std::string::npos;
}

void StartReplayForMatch(const std::string& playlist, const std::string& build_version,
                         const PlaylistRules& rules, int human_players, int starting_phase,
                         bool late_game_drop) {
    if (g_replay_started.exchange(true)) return;
    const auto bots = BotManager::Instance().Snapshot();
    const int bot_count = static_cast<int>(bots.size());
    const int max_players = rules.MaxPlayers > 0 ? rules.MaxPlayers : 100;
    int player_count = std::clamp(std::max(0, human_players) + bot_count, 0, max_players);
    if (late_game_drop) player_count = std::max(player_count, max_players);
    ReplayRecorder::Instance().OnMatchStarted(playlist, build_version, player_count, bot_count,
                                              starting_phase, late_game_drop);
}

std::vector<std::string> DefaultDowngradeChain() {
    return {"WID_Shotgun_Combat_Athena_Legendary", "WID_Rifle_Assault_Athena_Epic",
            "WID_Pistol_HandCannon_Athena_Rare", "WID_SMG_Compact_Athena_Uncommon",
            "WID_Pistol_Default_Athena_Common", "WID_Pickaxe_Default"};
}

// Applies the subsystem transitions that SetPlaylist performs, without
// changing the explicit-playlist flag. Version-pack default switches use the
// same path so match state, STW/Creative/Metaverse and bot fill stay in sync.
void ApplyPlaylistRuntime(const std::string& playlist_id, const PlaylistRules& rules) {
    GameplayModern::Instance().ResetMatch();
    MetaverseManager::Instance().Reset();
    if (!rules.MetaverseKind.empty()) {
        MetaverseManager::Instance().StartFromPlaylist(playlist_id);
    }
    if (rules.Stw) {
        StwManager::Instance().StartMission(playlist_id, "", 0);
    } else {
        StwManager::Instance().EndMission();
    }
    if (rules.Creative) {
        CreativeManager::Instance().ResetForMatch();
    }
    BotManager::Instance().ConfigureBotFill(static_cast<uint32_t>(std::clamp(rules.BotFillCap, 0, 99)));
}

} // namespace

PlaylistFamily ClassifyPlaylistFamily(const std::string& raw_id) {
    std::string id = Lower(raw_id);
    while (!id.empty() && std::isspace(static_cast<unsigned char>(id.front()))) id.erase(0, 1);
    while (!id.empty() && std::isspace(static_cast<unsigned char>(id.back()))) id.pop_back();
    if (id.rfind("default__", 0) == 0) id.erase(0, 9);
    if (id.empty()) return PlaylistFamily::Unknown;

    auto has = [&id](const char* needle) { return id.find(needle) != std::string::npos; };

    // Save the World first: "Campaign_StormKing" must not hit the BR Storm King LTM.
    if (has("campaign") || has("outpost") || has("theater") || has("stw") || has("stormking_campaign")) {
        return PlaylistFamily::SaveTheWorld;
    }
    // Metaverse modes.
    if (has("feral") || has("ballistic")) return PlaylistFamily::Ballistic;
    if (has("brickblife") || has("bricklife") || has("brick_life") || has("juno_brick") || has("junobrick")) {
        return PlaylistFamily::LEGO_BrickLife;
    }
    if (has("juno") || has("lego")) return PlaylistFamily::LEGO_Odyssey;
    if (has("pilgrim") || has("fmclub") || has("festival")) return PlaylistFamily::Festival;
    if (has("delmar")) return PlaylistFamily::RocketRacing;
    // Creative / sandbox.
    if (has("battlelab") || has("battle_lab") || has("playground") || has("creative") ||
        has("pid_playset")) {
        return PlaylistFamily::Creative;
    }
    // Social hubs.
    if (has("papaya") || has("legendslanding") || has("legends_landing") || has("partyroyale")) {
        return PlaylistFamily::PartyRoyale;
    }
    if (has("impostors")) return PlaylistFamily::Impostors;
    if (has("delulu")) return PlaylistFamily::Delulu;
    if (has("boxfight")) return PlaylistFamily::Boxfights;
    if (has("respawnrumble") || has("respawn_rumble")) return PlaylistFamily::RespawnRumble;
    if (has("figment") || has("og_") || has("fortniteog")) return PlaylistFamily::OG;
    // Reload before Zero Build so Reload Zero Build stays in the Reload family.
    if (has("blastberry") || has("reload_") || has("reloadsolo") || has("reloadduo") ||
        has("reloadsquad")) {
        return PlaylistFamily::Reload;
    }
    if (has("nobuild")) return PlaylistFamily::ZeroBuild;
    if (has("blitz")) return PlaylistFamily::Blitz;
    if (has("showdown") || has("arena") || has("ranked") || has("lategame") ||
        has("late_game") || has("bluecheese")) {
        return PlaylistFamily::Ranked;
    }
    if (has("teamrumble") || has("50v50") || has("teamsof20") || has("foodfight") ||
        has("discodomination") || has("respawn_24") || has("respawn_solo") ||
        has("respawn_duo") || has("respawn_squad")) {
        return PlaylistFamily::LargeTeam;
    }
    if (has("horderush") || has("stormking") || has("fortnitemares") || has("shadows") ||
        has("daybreak")) {
        return PlaylistFamily::PveBoss;
    }
    if (has("airroyale") || has("floorislava") || has("arsenal") || has("oneshot") ||
        has("one_shot") || has("low_solo") || has("solidgold") || has("solid_gold") ||
        has("unvaulted") || has("closeencounters") || has("snipershootout") ||
        has("sniper_shootout") || has("sniper_solo") || has("sniper_duo") ||
        has("sniper_squad") || has("getaway") || has("ltm")) {
        return PlaylistFamily::Specialty;
    }
    if (has("defaultsolo") || has("defaultduo") || has("defaulttrio") || has("defaultsquad") ||
        has("defaulttrios") || has("playlist_trios") || has("playlist_default")) {
        return PlaylistFamily::BattleRoyale;
    }
    return PlaylistFamily::Unknown;
}

const char* FamilyName(PlaylistFamily family) {
    switch (family) {
        case PlaylistFamily::BattleRoyale: return "battle_royale";
        case PlaylistFamily::Ranked: return "ranked";
        case PlaylistFamily::OG: return "og";
        case PlaylistFamily::ZeroBuild: return "zero_build";
        case PlaylistFamily::Reload: return "reload";
        case PlaylistFamily::Blitz: return "blitz";
        case PlaylistFamily::LargeTeam: return "large_team";
        case PlaylistFamily::RespawnRumble: return "respawn_rumble";
        case PlaylistFamily::Boxfights: return "boxfights";
        case PlaylistFamily::Delulu: return "delulu";
        case PlaylistFamily::PveBoss: return "pve_boss";
        case PlaylistFamily::Specialty: return "specialty";
        case PlaylistFamily::PartyRoyale: return "party_royale";
        case PlaylistFamily::Impostors: return "impostors";
        case PlaylistFamily::Creative: return "creative";
        case PlaylistFamily::SaveTheWorld: return "stw";
        case PlaylistFamily::LEGO_Odyssey: return "lego_odyssey";
        case PlaylistFamily::LEGO_BrickLife: return "lego_brick_life";
        case PlaylistFamily::Festival: return "festival";
        case PlaylistFamily::Ballistic: return "ballistic";
        case PlaylistFamily::RocketRacing: return "rocket_racing";
        default: return "unknown";
    }
}

GamePlaylistMode ModeForFamily(PlaylistFamily family) {
    switch (family) {
        case PlaylistFamily::ZeroBuild: return GamePlaylistMode::ZeroBuild;
        case PlaylistFamily::Reload: return GamePlaylistMode::Reload;
        case PlaylistFamily::OG: return GamePlaylistMode::OG;
        case PlaylistFamily::Blitz: return GamePlaylistMode::Blitz;
        case PlaylistFamily::LargeTeam: return GamePlaylistMode::LargeTeam;
        case PlaylistFamily::RespawnRumble: return GamePlaylistMode::RespawnRumble;
        case PlaylistFamily::Boxfights: return GamePlaylistMode::Boxfights;
        case PlaylistFamily::Delulu: return GamePlaylistMode::Delulu;
        case PlaylistFamily::PveBoss: return GamePlaylistMode::PveBoss;
        case PlaylistFamily::Specialty: return GamePlaylistMode::Specialty;
        case PlaylistFamily::PartyRoyale: return GamePlaylistMode::PartyRoyale;
        case PlaylistFamily::Impostors: return GamePlaylistMode::Impostors;
        case PlaylistFamily::Creative: return GamePlaylistMode::Creative;
        case PlaylistFamily::SaveTheWorld: return GamePlaylistMode::SaveTheWorld;
        case PlaylistFamily::LEGO_Odyssey:
        case PlaylistFamily::LEGO_BrickLife: return GamePlaylistMode::LEGO;
        case PlaylistFamily::Festival: return GamePlaylistMode::Festival;
        case PlaylistFamily::Ballistic: return GamePlaylistMode::Ballistic;
        case PlaylistFamily::RocketRacing: return GamePlaylistMode::RocketRacing;
        default: return GamePlaylistMode::BattleRoyale;
    }
}

PlaylistRules BuildRulesForPlaylist(const std::string& playlist_id) {
    PlaylistRules r;
    r.PlaylistId = playlist_id.empty() ? "Playlist_DefaultSolo" : playlist_id;
    const std::string id = Lower(playlist_id);
    auto has = [&id](const char* needle) { return id.find(needle) != std::string::npos; };

    r.Family = ClassifyPlaylistFamily(playlist_id);
    r.Mode = ModeForFamily(r.Family);
    r.DisplayName = playlist_id;
    if (r.DisplayName.rfind("Playlist_", 0) == 0) r.DisplayName.erase(0, 9);

    switch (r.Family) {
        case PlaylistFamily::BattleRoyale:
            break;
        case PlaylistFamily::Ranked:
            r.RankedPoints = true;
            r.RankedHypePerElim = 20;
            r.WoodMaterialCap = 500;
            r.StoneMaterialCap = 500;
            r.MetalMaterialCap = 500;
            r.ElimSiphonPercent = 25.0;
            r.StormSurgeEnabled = true;
            r.StormSurgeThreshold = 150.0;
            r.Notes.push_back("Ranked / Arena Hype points persist in redb.");
            break;
        case PlaylistFamily::OG:
            r.ClassicLoot = true;
            r.LootPool = "og_classic";
            r.StormSpeedMultiplier = 0.85;
            r.Notes.push_back("Classic Chapter 1/2 loot pools, movement and storm circles.");
            break;
        case PlaylistFamily::ZeroBuild:
            r.AllowBuilding = false;
            r.AllowEditing = false;
            r.TurboBuild = false;
            r.SimpleBuilding = false;
            r.OvershieldEnabled = true;
            r.OvershieldMax = 50.0;
            r.OvershieldRegenDelay = 5.0;
            r.LootPool = "br_standard_no_build";
            r.Notes.push_back("Building disabled; 50 point Overshield regenerates.");
            break;
        case PlaylistFamily::Reload:
            r.RespawnEnabled = true;
            r.RespawnOnTeamWipe = true;
            r.RespawnTimerSeconds = has("solo") ? 15.0 : 10.0;
            r.DisableRespawnLate = true;
            r.RespawnDisabledLateCircle = true;
            r.StormSpeedMultiplier = 1.35;
            r.StormPhases = 7;
            r.DownedBleedOut = 45.0;
            r.RebootVans = false;
            r.LootPool = "reload_small_map";
            r.Notes.push_back("Team-wipe reboot timers; faster storm; short downed timer; no respawn late.");
            break;
        case PlaylistFamily::Blitz:
            r.MaxPlayers = 100;
            r.MaxTeams = 100;
            r.TeamSize = 1;
            r.BotFillCap = 99;
            r.LobbyCountdownSeconds = 35.0;
            r.StormSpeedMultiplier = 1.9;
            r.StormPhases = 5;
            r.SmallZone = true;
            r.StartingWeapons = {"WID_Assault_Auto_Athena_SR"};
            r.StartingShield = 100.0;
            r.StartingHealth = 100.0;
            r.MaxWeaponTier = 5;
            r.DownedBleedOut = 30.0;
            r.HarvestMultiplier = 1.5;
            r.LootSpawnMultiplier = 2.0;
            r.LootPool = "blitz_fast";
            r.Notes.push_back("100 players, fast circles, boosted loot and harvesting, starting weapon, full shield spawn.");
            break;
        case PlaylistFamily::LargeTeam:
            r.RespawnEnabled = true;
            r.RespawnTimerSeconds = 5.0;
            r.MaxTeams = 2;
            r.TeamSize = 50;
            r.MaxPlayers = 100;
            r.BotFillCap = 99;
            r.LobbyCountdownSeconds = 35.0;
            r.LootPool = "large_team";
            r.GliderRedeploy = true;
            if (has("teamrumble") || has("respawn_24")) {
                r.TeamSize = 50;
                r.MaxTeams = 2;
                r.MaxPlayers = 100;
                r.ScoreLimit = 100;
                r.EliminationGoal = 100;
                r.InstantLoadoutRespawn = true;
                r.InventoryRetentionOnRespawn = true;
                r.GliderRedeploy = true;
                r.StartingWeapons = {"WID_Shotgun_Pump_Athena_Uncommon",
                                     "WID_Assault_Auto_Athena_Uncommon",
                                     "WID_Sniper_BoltAction_Scope_Athena_Uncommon"};
                r.Notes.push_back("Team Rumble: 50v50 respawn with loadout and inventory retention, first team to 100 wins.");
            } else if (has("50v50")) {
                r.TeamSize = 50;
                r.MaxTeams = 2;
                r.MaxPlayers = 100;
            } else if (has("teamsof20")) {
                r.TeamSize = 20;
                r.MaxTeams = 5;
                r.MaxPlayers = 100;
                r.GliderRedeploy = true;
            } else if (has("foodfight")) {
                r.BarrierEnabled = true;
                r.MascotCount = 2;
                r.TeamSize = 50;
                r.MaxTeams = 2;
                r.MaxPlayers = 100;
                r.Notes.push_back("Food Fight: two mascots, barrier, 50v50 team deathmatch.");
            } else if (has("discodomination")) {
                r.CapturePoints = 5;
                r.RespawnTimerSeconds = 5.0;
                r.TeamSize = 50;
                r.MaxTeams = 2;
                r.MaxPlayers = 100;
                r.Notes.push_back("Disco Domination: 50v50 dance floors capture points.");
            }
            break;
        case PlaylistFamily::RespawnRumble:
            r.RespawnEnabled = true;
            r.InstantLoadoutRespawn = true;
            r.InventoryRetentionOnRespawn = true;
            r.GliderRedeploy = true;
            r.RespawnTimerSeconds = 3.0;
            r.SmallZone = true;
            r.MaxTeams = 2;
            r.TeamSize = 50;
            r.MaxPlayers = 100;
            r.EliminationGoal = 30;
            r.ScoreLimit = 30;
            r.ElimSiphonPercent = 25.0;
            r.StormPhases = 4;
            r.StormSpeedMultiplier = 1.5;
            r.StartingWeapons = {"WID_Shotgun_Pump_Athena_Uncommon",
                                 "WID_Assault_Auto_Athena_Uncommon",
                                 "WID_Sniper_BoltAction_Scope_Athena_Uncommon"};
            r.LootPool = "respawn_rumble_loadout";
            r.BotFillCap = 99;
            r.LobbyCountdownSeconds = 35.0;
            r.Notes.push_back("Small-zone team deathmatch: instant loadout respawns, siphon, score limit 30.");
            break;
        case PlaylistFamily::Boxfights:
            r.LobbyCountdownSeconds = 0.0;
            r.RoundBased = true;
            r.RoundCount = 7;
            r.MaxTeams = 8;
            r.MaxPlayers = 8;
            r.TeamSize = 1;
            r.BoxRadius = 1200.0;
            r.BuildsResetOnRound = true;
            r.AllowBuilding = true;
            r.SimpleBuilding = true;
            r.TurboBuild = true;
            r.RebootVans = false;
            r.StormPhases = 0;
            r.BattleBus = false;
            r.StartingShield = 100.0;
            r.StartingHealth = 100.0;
            r.MaterialsStart = 500;
            r.LootPool = "boxfight_competitive";
            r.StartingWeapons = {"WID_Shotgun_Combat_Athena_Rare", "WID_SMG_Compact_Athena_Rare",
                                 "WID_Rifle_Assault_Athena_Rare"};
            r.Notes.push_back("Round-based 1v1 to 4v4 boxfights with preset loadouts and build resets.");
            break;
        case PlaylistFamily::Delulu:
            r.LobbyCountdownSeconds = 0.0;
            r.MaxTeams = 10;
            r.MaxPlayers = 10;
            r.VoiceRadiusUnits = 2500.0;
            r.TruceBetrayal = true;
            r.LootPool = "delulu";
            r.Notes.push_back("Proximity voice/text within 2500 units; truce and betrayal team swaps.");
            break;
        case PlaylistFamily::PveBoss:
            r.LobbyCountdownSeconds = 0.0;
            r.RespawnEnabled = true;
            r.RespawnTimerSeconds = 8.0;
            r.MaxTeams = 4;
            r.TeamSize = 4;
            r.MaxPlayers = 16;
            r.StormPhases = 0;
            r.LootPool = "pve_boss";
            if (has("horderush")) {
                r.Notes.push_back("Horde Rush: survive escalating husk waves and collect score multipliers.");
            } else if (has("stormking")) {
                r.Notes.push_back("The Storm King: crystal phases then horn phase with Mythic loot.");
            } else if (has("fortnitemares") || has("shadows")) {
                r.Notes.push_back("Fortnitemares Shadows: Cube monsters and boss wave survival.");
            } else if (has("daybreak")) {
                r.Notes.push_back("Daybreak: hold out against demon waves until sunrise.");
            }
            break;
        case PlaylistFamily::Specialty:
            r.MaxPlayers = 100;
            r.MaxTeams = 100;
            r.TeamSize = 1;
            r.BotFillCap = 99;
            r.LobbyCountdownSeconds = 35.0;
            r.LootPool = "specialty";
            if (has("airroyale")) {
                r.SkyRings = true;
                r.SkyRingCount = 12;
                r.BattleBus = false;
                r.Wingsuit = true;
                r.StartingWeapons = {"WID_Athena_X4_Stormwing", "WID_SkyTube_Athena"};
                r.Notes.push_back("Air Royale: Stormwing planes, sky rings and dogfight respawns.");
            } else if (has("floorislava")) {
                r.RisingLava = true;
                r.LavaRiseSpeed = 1.5;
                r.MaterialRegen = true;
                r.MaxWeaponTier = 3;
                r.LootPool = "floor_lava";
                r.Notes.push_back("Floor is Lava: rising lava, regenerating materials.");
            } else if (has("arsenal")) {
                r.AutoSwapOnElim = true;
                r.DowngradeChain = DefaultDowngradeChain();
                r.LootPool = "arsenal";
                r.Notes.push_back("Arsenal: each elimination downgrades the weapon until the pickaxe.");
            } else if (has("oneshot") || has("one_shot") || has("low_solo")) {
                r.StartingHealth = 50.0;
                r.StartingShield = 0.0;
                r.GravityScale = 0.5;
                r.StartingWeapons = {"WID_Sniper_BoltAction_Scope_Athena_Rare",
                                     "WID_Athena_ShockGrenade"};
                r.LootPool = "one_shot";
                r.AllowedWeaponCategories = {"sniper", "impulse"};
                r.SelfRevive = false;
                r.ShieldDrops = 0;
                r.Notes.push_back("One Shot: low gravity, 50 HP, snipers and impulse items only.");
            } else if (has("solidgold") || has("solid_gold")) {
                r.LootPool = "solid_gold";
                r.MinWeaponTier = 5;
                r.MaxWeaponTier = 5;
                r.StartingGoldBars = 150;
                r.Notes.push_back("Solid Gold: Legendary-only loot pool.");
            } else if (has("unvaulted")) {
                r.ClassicLoot = true;
                r.LootPool = "unvaulted";
                r.Notes.push_back("Unvaulted: vaulted weapons and items return.");
            } else if (has("closeencounters")) {
                r.LootPool = "close_encounters";
                r.StartingWeapons = {"WID_Shotgun_Pump_Athena_Rare"};
                r.Notes.push_back("Close Encounters: shotguns, SMGs and grapplers.");
            } else if (has("snipershootout") || has("sniper_shootout") || has("sniper")) {
                r.LootPool = "sniper_shootout";
                r.AllowedWeaponCategories = {"sniper"};
                r.StartingWeapons = {"WID_Sniper_BoltAction_Scope_Athena_Rare"};
                r.ShieldDrops = 0;
                r.Notes.push_back("Sniper Shootout: snipers-only loot pool.");
            } else if (has("getaway")) {
                r.JewelSafes = true;
                r.JewelCount = 4;
                r.EscapeVans = 4;
                r.MaxTeams = 25;
                r.TeamSize = 4;
                r.MaxPlayers = 100;
                r.LootPool = "getaway";
                r.Notes.push_back("The Getaway: crack safes for jewels and escape in vans.");
            } else {
                r.Notes.push_back("Specialty LTM configured from playlist name.");
            }
            break;
        case PlaylistFamily::PartyRoyale:
            r.LobbyCountdownSeconds = 0.0;
            r.SocialHub = true;
            r.MaxPlayers = 16;
            r.TeamSize = 1;
            r.MaxTeams = 16;
            r.AllowBuilding = false;
            r.AllowEditing = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RespawnEnabled = true;
            r.RespawnTimerSeconds = 0.0;
            r.RebootVans = false;
            r.WeaponDamageMultiplier = 0.0;
            r.SelfRevive = false;
            r.DbnoSprint = false;
            r.RollTumble = false;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "party_royale";
            r.Notes.push_back("Non-combat social hub with vehicles, grapplers, paint launchers and stage events.");
            break;
        case PlaylistFamily::Impostors:
            r.LobbyCountdownSeconds = 0.0;
            r.ImpostorRoles = true;
            r.ImpostorTaskCount = 8;
            r.MaxTeams = 2;
            r.TeamSize = 5;
            r.MaxPlayers = 10;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.AllowBuilding = false;
            r.RoundBased = true;
            r.RoundCount = 1;
            r.LootPool = "impostors";
            r.BotFillCap = 9;
            r.Notes.push_back("Impostors: roles, tasks, sabotages and emergency meetings.");
            break;
        case PlaylistFamily::Creative:
            r.LobbyCountdownSeconds = 0.0;
            r.Creative = true;
            r.CreativePhone = true;
            r.AllowBuilding = true;
            r.AllowEditing = true;
            r.TurboBuild = true;
            r.SimpleBuilding = true;
            r.MaxPlayers = 16;
            r.TeamSize = 16;
            r.MaxTeams = 1;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RespawnEnabled = true;
            r.RespawnTimerSeconds = 0.0;
            r.RebootVans = false;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "creative";
            r.CreativePhone = true;
            if (has("battlelab") || has("battle_lab")) {
                r.BotGrenades = true;
                r.CustomMatchSettings = true;
                r.Notes.push_back("Battle Lab: custom match settings and bot grenades.");
            }
            r.Notes.push_back("Creative: Creative Phone (WID_CreativeTool), playsets, auto-save placed actors.");
            break;
        case PlaylistFamily::SaveTheWorld:
            r.LobbyCountdownSeconds = 0.0;
            r.Stw = true;
            r.MaxPlayers = 4;
            r.TeamSize = 4;
            r.MaxTeams = 1;
            r.AllowBuilding = true;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RebootVans = false;
            r.RespawnEnabled = true;
            r.RespawnTimerSeconds = 0.0;
            r.DownedBleedOut = 60.0;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "stw";
            r.StwZone = "Stonewood";
            r.StwMission = "Atlas";
            if (has("plankerton")) {
                r.StwZone = "Plankerton";
            } else if (has("canny")) {
                r.StwZone = "CannyValley";
            } else if (has("twine")) {
                r.StwZone = "TwinePeaks";
            }
            if (has("stormking")) {
                r.StwZone = "TwinePeaks";
                r.StwMission = "MythicStormKing";
                r.Notes.push_back("Mythic Storm King: 6 crystals, horn phase, Mythic drops.");
            } else if (has("dungeon")) {
                r.StwMission = "Dungeons";
                r.Notes.push_back("STW Dungeons: keys, urns, monolith, mini-boss.");
            } else if (has("frostnite")) {
                r.StwMission = "Frostnite";
                r.Notes.push_back("Frostnite: survive the cold and escalating husk waves.");
            } else if (has("venture")) {
                r.StwMission = "Ventures";
                r.Notes.push_back("Ventures: seasonal progression and Superchargers.");
            } else if (has("ssd") || has("stormshield")) {
                r.StwMission = "StormShieldDefense";
            }
            break;
        case PlaylistFamily::LEGO_Odyssey:
            r.LobbyCountdownSeconds = 0.0;
            r.MetaverseKind = "lego_odyssey";
            r.MaxPlayers = 8;
            r.TeamSize = 8;
            r.MaxTeams = 1;
            r.AllowBuilding = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RespawnEnabled = true;
            r.RebootVans = false;
            r.SelfRevive = false;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "lego";
            r.Notes.push_back("LEGO Fortnite Odyssey: survival crafting, villagers, hunger and temperature.");
            break;
        case PlaylistFamily::LEGO_BrickLife:
            r.LobbyCountdownSeconds = 0.0;
            r.MetaverseKind = "lego_brick_life";
            r.MaxPlayers = 16;
            r.TeamSize = 1;
            r.MaxTeams = 16;
            r.AllowBuilding = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RespawnEnabled = true;
            r.RebootVans = false;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "lego";
            r.Notes.push_back("LEGO Fortnite Brick Life: social city, jobs, housing, vehicles.");
            break;
        case PlaylistFamily::Festival:
            r.LobbyCountdownSeconds = 0.0;
            r.MetaverseKind = "festival";
            r.MaxPlayers = 16;
            r.TeamSize = 16;
            r.MaxTeams = 1;
            r.RoundBased = has("pilgrim");
            r.AllowBuilding = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RespawnEnabled = true;
            r.RebootVans = false;
            r.BotFillCap = 0;
            r.AllowBots = false;
            r.LootPool = "festival";
            r.Notes.push_back("Fortnite Festival: Main Stage, Jam Stage and Battle Stage scoring.");
            break;
        case PlaylistFamily::Ballistic:
            r.LobbyCountdownSeconds = 0.0;
            r.MetaverseKind = "ballistic";
            r.MaxPlayers = 10;
            r.TeamSize = 5;
            r.MaxTeams = 2;
            r.FirstPersonOnly = true;
            r.BuyPhaseEnabled = true;
            r.StartingCredits = 800;
            r.RoundBased = true;
            r.RoundCount = 13;
            r.AllowBuilding = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RebootVans = false;
            r.BotFillCap = 9;
            r.LootPool = "ballistic";
            r.Notes.push_back("Ballistic 5v5: buy phases, first-person viewmodels, Rift Point plant/defuse.");
            break;
        case PlaylistFamily::RocketRacing:
            r.LobbyCountdownSeconds = 0.0;
            r.MetaverseKind = "rocket_racing";
            r.MaxPlayers = 12;
            r.TeamSize = 1;
            r.MaxTeams = 12;
            r.RoundBased = true;
            r.AllowBuilding = false;
            r.BattleBus = false;
            r.StormPhases = 0;
            r.RebootVans = false;
            r.BotFillCap = 11;
            r.LootPool = "rocket_racing";
            r.Notes.push_back("Rocket Racing: boost, drift and lap validation.");
            break;
        case PlaylistFamily::Unknown:
        default:
            r.Notes.push_back("Unknown playlist family: default Battle Royale rules applied.");
            break;
    }

    // Per-playlist tuning that applies on top of the family rules.
    if (has("figment")) {
        r.ClassicLoot = true;
        r.LootPool = "og_classic";
        r.StormSpeedMultiplier = 0.85;
    }
    if (has("blastberry") && has("nobuild")) {
        r.AllowBuilding = false;
        r.AllowEditing = false;
        r.OvershieldEnabled = true;
        r.OvershieldMax = 50.0;
        r.OvershieldRegenDelay = 5.0;
    }
    if (has("figment") && has("nobuild")) {
        r.AllowBuilding = false;
        r.AllowEditing = false;
        r.OvershieldEnabled = true;
        r.OvershieldMax = 50.0;
        r.OvershieldRegenDelay = 5.0;
    }

    const bool br_ltm = r.Family == PlaylistFamily::BattleRoyale ||
                        r.Family == PlaylistFamily::Ranked || r.Family == PlaylistFamily::OG ||
                        r.Family == PlaylistFamily::ZeroBuild ||
                        r.Family == PlaylistFamily::Reload || r.Family == PlaylistFamily::Blitz ||
                        r.Family == PlaylistFamily::LargeTeam ||
                        r.Family == PlaylistFamily::RespawnRumble ||
                        r.Family == PlaylistFamily::Specialty ||
                        r.Family == PlaylistFamily::Unknown;
    if (br_ltm) {
        r.MaxPlayers = 100;
        r.LobbyCountdownSeconds = 35.0;
        r.BotFillCap = 99;
        r.AllowBots = true;
        r.AutoBotBackfill = true;
        const bool big_team = r.Family == PlaylistFamily::LargeTeam ||
                              r.Family == PlaylistFamily::RespawnRumble || has("50v50") ||
                              has("50s") || has("teamrumble") || has("respawn_24") ||
                              has("teamsof20") || has("foodfight") || has("discodomination");
        if (has("teamsof20")) {
            r.MaxTeams = 5;
            r.TeamSize = 20;
            r.MaxPlayers = 100;
            r.RespawnEnabled = true;
            r.GliderRedeploy = true;
        } else if (big_team) {
            r.MaxTeams = 2;
            r.TeamSize = 50;
            r.MaxPlayers = 100;
            r.RespawnEnabled = true;
            r.GliderRedeploy = true;
        } else if (r.Family == PlaylistFamily::Specialty && has("getaway")) {
            r.TeamSize = 4;
            r.MaxTeams = 25;
            r.MaxPlayers = 100;
        } else if (has("duo")) {
            r.TeamSize = 2;
            r.MaxTeams = 50;
            r.MaxPlayers = 100;
        } else if (has("trio")) {
            r.TeamSize = 3;
            r.MaxTeams = 33;
            r.MaxPlayers = 100;
        } else if (has("squad")) {
            r.TeamSize = 4;
            r.MaxTeams = 25;
            r.MaxPlayers = 100;
        } else if (has("solo")) {
            r.TeamSize = 1;
            r.MaxTeams = 100;
            r.MaxPlayers = 100;
        }
        // Loot pool overrides apply last so family defaults cannot restore them.
        if (has("solidgold") || has("solid_gold")) {
            r.LootPool = "solid_gold";
            r.MinWeaponTier = 5;
            r.MaxWeaponTier = 5;
        } else if (has("snipershootout") || has("sniper_shootout") || has("sniper")) {
            r.LootPool = "sniper_shootout";
            r.AllowedWeaponCategories = {"sniper"};
            r.StartingWeapons = {"WID_Sniper_BoltAction_Scope_Athena_Rare"};
            r.ShieldDrops = 0;
        } else if (has("oneshot") || has("one_shot") || has("low_solo")) {
            r.LootPool = "one_shot";
            r.AllowedWeaponCategories = {"sniper", "impulse"};
            r.StartingWeapons = {"WID_Sniper_BoltAction_Scope_Athena_Rare",
                                 "WID_Athena_ShockGrenade"};
            r.StartingHealth = 50.0;
            r.StartingShield = 0.0;
            r.GravityScale = 0.5;
            r.ShieldDrops = 0;
        }
    }
    // Late Game (including 100-player / 99-bot drops) starts in-progress at a
    // mid-match storm phase with no lobby countdown.
    if (IsLateGamePlaylist(playlist_id)) {
        r.MaxPlayers = 100;
        r.AllowBots = true;
        r.BotFillCap = 99;
        r.LobbyCountdownSeconds = 0.0;
        if (r.TeamSize <= 0) r.TeamSize = 1;
        r.TeamSize = std::min(r.TeamSize, 100);
        r.MaxTeams = std::max(1, r.MaxPlayers / r.TeamSize);
        r.Notes.push_back("Late Game: 100-player / 99-bot immediate Phase 4/5 drop.");
    }
    // FNCS / Arena / Ranked competitive rules. These are applied identically
    // to every chapter and future build; runtime reflection mirrors them onto
    // AFortGameModeAthena / AFortPlayerStateAthena / UFortPlaylistAthena.
    const bool competitive_mode = r.Family == PlaylistFamily::Ranked || has("fncs") ||
                                  has("arena") || has("ranked") || has("tournament") ||
                                  has("champion");
    if (competitive_mode) {
        r.RankedPoints = true;
        if (r.RankedHypePerElim <= 0) r.RankedHypePerElim = 20;
        r.ElimSiphonPercent = r.ElimSiphonPercent > 0.0 ? r.ElimSiphonPercent : 25.0;
        r.WoodMaterialCap = 500;
        r.StoneMaterialCap = 500;
        r.MetalMaterialCap = 500;
        r.StormSurgeEnabled = true;
        if (r.StormSurgeThreshold <= 0.0) r.StormSurgeThreshold = 150.0;
        r.Notes.push_back("FNCS/Arena rules: 25% siphon, 500/500/500 mat caps, Storm Surge enabled.");
    }
    return r;
}

bool LootPoolAllowsWeapon(const PlaylistRules& rules, const std::string& weapon_id) {
    const std::string weapon = Lower(weapon_id);
    if (weapon.rfind("wid_", 0) != 0) return true;
    if (!rules.AllowedWeaponCategories.empty()) {
        bool matched = false;
        for (const auto& category : rules.AllowedWeaponCategories) {
            const std::string cat = Lower(category);
            if (cat == "sniper" &&
                (weapon.find("sniper") != std::string::npos ||
                 weapon.find("_scope_") != std::string::npos)) {
                matched = true;
            } else if (cat == "impulse" &&
                       (weapon.find("impulse") != std::string::npos ||
                        weapon.find("shockwave") != std::string::npos ||
                        weapon.find("shockgrenade") != std::string::npos ||
                        weapon.find("shock_grenade") != std::string::npos)) {
                matched = true;
            }
        }
        if (!matched) return false;
    }
    if (rules.LootPool == "solid_gold") {
        return weapon.find("_legendary") != std::string::npos;
    }
    if (rules.MinWeaponTier > 1 || rules.MaxWeaponTier < 6) {
        int tier = 0;
        if (weapon.find("_common") != std::string::npos) tier = 1;
        else if (weapon.find("_uncommon") != std::string::npos) tier = 2;
        else if (weapon.find("_rare") != std::string::npos) tier = 3;
        else if (weapon.find("_epic") != std::string::npos) tier = 4;
        else if (weapon.find("_legendary") != std::string::npos) tier = 5;
        else if (weapon.find("_mythic") != std::string::npos) tier = 6;
        if (tier > 0 && (tier < rules.MinWeaponTier || tier > rules.MaxWeaponTier)) return false;
    }
    return true;
}

std::string LootPoolDefaultWeapon(const PlaylistRules& rules) {
    if (rules.LootPool == "solid_gold") return "WID_Assault_Auto_Athena_Legendary";
    for (const auto& category : rules.AllowedWeaponCategories) {
        if (Lower(category) == "sniper") return "WID_Sniper_BoltAction_Scope_Athena_Rare";
    }
    if (rules.LootPool == "sniper_only" || rules.LootPool == "sniper_shootout" ||
        rules.LootPool == "one_shot") {
        return "WID_Sniper_BoltAction_Scope_Athena_Rare";
    }
    return "";
}

std::vector<std::string> FilterLootDrops(const PlaylistRules& rules,
                                         const std::vector<std::string>& drops) {
    std::vector<std::string> out;
    bool has_weapon = false;
    for (const auto& drop : drops) {
        if (drop.rfind("WID_", 0) == 0) {
            if (!LootPoolAllowsWeapon(rules, drop)) continue;
            has_weapon = true;
        }
        out.push_back(drop);
    }
    const std::string fallback = LootPoolDefaultWeapon(rules);
    if (!has_weapon && !fallback.empty()) out.push_back(fallback);
    return out;
}

// ---------------------------------------------------------------------------
// GameModeManager
// ---------------------------------------------------------------------------

GameModeManager& GameModeManager::Instance() {
    static GameModeManager inst;
    return inst;
}

bool GameModeManager::Start(uint16_t udp_port, uint32_t tick_rate_hz) {
    if (g_running.exchange(true)) return true;
    g_tick_rate.store(tick_rate_hz > 0 ? tick_rate_hz : 60);
    g_tick_count.store(0);
    g_replay_started.store(false);
    ReplayRecorder::Instance().ReloadConfiguration();

    // 0. Hardware profile, crash handler and live event state.
    HardwareScaler::Instance().ConfigureFromEnvironment();
    HardwareScaler::Instance().SetActivePlayerCount(0);
    InstallCrashHandler("");
    EventsManager::Instance().Reset();

    // 1. Universal reflection, then dynamic playlist / asset discovery.
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    resolver.InitializeRuntime();
    PlaylistRegistry::Instance().Clear();
    PlaylistRegistry::Instance().Scan(resolver);
    PlaylistRegistry::Instance().ScanConfiguredBuildDirectory();
    if (PlaylistRegistry::Instance().PlaylistCount() == 0) {
        PlaylistRegistry::Instance().AddPlaylistCandidate("Playlist_DefaultSolo", "FortPlaylistAthena", "", false);
    }

    // 1b. Version pack for the active build: register pack playlists and use
    // the pack default playlist unless SetPlaylist chose one explicitly.
    const VersionPackInfo pack = VersionPackStore::Instance().LoadForBuild(CurrentBuildVersion());
    if (pack.Loaded) {
        PlaylistRegistry::Instance().ApplyVersionPack(pack);
    }

    // 2. Rules for the configured playlist.
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        if (pack.Loaded && !g_playlist_explicit.load() && !pack.DefaultPlaylist.empty()) {
            g_playlist_id = pack.DefaultPlaylist;
        }
        g_rules = BuildRulesForPlaylist(g_playlist_id);
        g_runtime = MatchRuntime{};
        g_runtime.StormMaxPhases = g_rules.StormPhases;
    }

    ApplyCompetitiveRulesToRuntime(CurrentBuildVersion(), CurrentRules());

    // 3. Subsystems. Bot backfill is armed by StartMatch after the lobby countdown.
    BotManager::Instance().ScanBotDefinitions();
    BotManager::Instance().ResetForMatch();
    NpcManager::Instance().Initialize();
    StwManager::Instance().Initialize();
    CreativeManager::Instance().Initialize();
    MetaverseManager::Instance().Initialize();
    GameplayModern::Instance().Initialize();
    GameServerNet::Instance().Start(udp_port);

    g_tick_thread = std::thread([this]() { TickLoop(); });
    return true;
}

void GameModeManager::Stop() {
    if (!g_running.exchange(false)) return;
    if (g_tick_thread.joinable()) g_tick_thread.join();
    // Flush and finalize any active replay before tearing down networking so
    // graceful shutdowns never leave a truncated .replay upload behind.
    ReplayRecorder::Instance().OnServerShutdown();
    g_replay_started.store(false);
    EventsManager::Instance().Reset();
    UninstallCrashHandler();
    GameServerNet::Instance().Stop();
}

bool GameModeManager::IsRunning() const {
    return g_running.load();
}

namespace {

CompetitiveRuleSet CompetitiveRulesForPlaylist(const std::string& build_version,
                                               const PlaylistRules& rules) {
    CompetitiveRuleSet set;
    set.BuildVersion = build_version;
    set.PlaylistId = rules.PlaylistId;
    set.ElimSiphonPercent = rules.ElimSiphonPercent > 0.0 ? rules.ElimSiphonPercent : 25.0;
    set.WoodMaterialCap = rules.WoodMaterialCap > 0 ? rules.WoodMaterialCap : 500;
    set.StoneMaterialCap = rules.StoneMaterialCap > 0 ? rules.StoneMaterialCap : 500;
    set.MetalMaterialCap = rules.MetalMaterialCap > 0 ? rules.MetalMaterialCap : 500;
    set.bStormSurgeEnabled = rules.StormSurgeEnabled;
    set.StormSurgeThreshold = rules.StormSurgeThreshold > 0.0 ? rules.StormSurgeThreshold : 150.0;
    return set;
}

void ApplyCompetitiveRulesToRuntime(const std::string& build_version, const PlaylistRules& rules) {
    auto& reflection = CompetitiveReflection::Instance();
    reflection.ResolveForBuild(build_version);
    reflection.ApplyRules(CompetitiveRulesForPlaylist(build_version, rules));
}

} // namespace

void GameModeManager::SetPlaylist(const std::string& playlist_id) {
    if (playlist_id.empty()) return;
    g_playlist_explicit.store(true);
    PlaylistRules rules = BuildRulesForPlaylist(playlist_id);
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        g_playlist_id = playlist_id;
        g_rules = rules;
        g_runtime.StormMaxPhases = g_rules.StormPhases;
    }
    ApplyCompetitiveRulesToRuntime(CurrentBuildVersion(), rules);
    ApplyPlaylistRuntime(playlist_id, rules);
}

void GameModeManager::SetBuildVersion(const std::string& version) {
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        g_build_version = version;
    }
    const VersionPackInfo pack = VersionPackStore::Instance().LoadForBuild(version);
    if (pack.Loaded) {
        PlaylistRegistry::Instance().ApplyVersionPack(pack);
    }
    ApplyCompetitiveRulesToRuntime(version, CurrentRules());
    if (g_playlist_explicit.load()) return;
    // A build without a pack falls back to the default playlist so the
    // previous pack's default and rules never leak into later matches.
    const std::string default_playlist = (pack.Loaded && !pack.DefaultPlaylist.empty())
                                            ? pack.DefaultPlaylist
                                            : std::string("Playlist_DefaultSolo");
    const PlaylistRules rules = BuildRulesForPlaylist(default_playlist);
    std::string applied_playlist;
    PlaylistRules applied_rules;
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        if (g_playlist_explicit.load()) return;
        g_playlist_id = default_playlist;
        g_rules = rules;
        g_runtime.StormMaxPhases = g_rules.StormPhases;
        applied_playlist = g_playlist_id;
        applied_rules = g_rules;
    }
    ApplyPlaylistRuntime(applied_playlist, applied_rules);
    ApplyCompetitiveRulesToRuntime(version, applied_rules);
}

bool GameModeManager::ApplyCompetitiveReflectionNow() {
    const std::string build = CurrentBuildVersion();
    const PlaylistRules rules = CurrentRules();
    return ApplyCompetitiveRulesToGame(build, CompetitiveRulesForPlaylist(build, rules));
}

std::string GameModeManager::CurrentBuildVersion() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_build_version;
}

std::string GameModeManager::CurrentPlaylist() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_playlist_id;
}

bool GameModeManager::PlaylistExplicit() const {
    return g_playlist_explicit.load();
}

GamePlaylistMode GameModeManager::CurrentMode() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_rules.Mode;
}

PlaylistRules GameModeManager::CurrentRules() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_rules;
}

MatchRuntime GameModeManager::Runtime() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_runtime;
}

void GameModeManager::ResetMatchRuntime() {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    const int phases = g_rules.StormPhases;
    g_runtime = MatchRuntime{};
    g_runtime.StormMaxPhases = phases;
}

void GameModeManager::SetTimeScale(double scale) {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    g_runtime.TimeScale = std::clamp(scale, 0.1, 5.0);
}

uint32_t GameModeManager::TickRate() const {
    const double effective = HardwareScaler::Instance().EffectiveTickRate(static_cast<double>(g_tick_rate.load()));
    return static_cast<uint32_t>(std::max(20.0, static_cast<double>(std::lround(effective))));
}

uint64_t GameModeManager::TickCount() const {
    return g_tick_count.load();
}

void GameModeManager::StartMatch() {
    const int human_players = static_cast<int>(GameServerNet::Instance().PlayerCount());
    bool waiting_for_countdown = false;
    std::string replay_playlist;
    std::string replay_build;
    PlaylistRules replay_rules;
    bool late_game_drop = false;
    int starting_phase = 0;
    g_replay_started.store(false);
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        const int phases = g_rules.StormPhases;
        replay_playlist = g_playlist_id;
        replay_build = g_build_version;
        late_game_drop = IsLateGamePlaylist(g_playlist_id);
        if (late_game_drop) {
            g_rules.MaxPlayers = 100;
            g_rules.AllowBots = true;
            g_rules.BotFillCap = std::max(g_rules.BotFillCap, 99);
            g_rules.LobbyCountdownSeconds = 0.0;
            if (g_rules.TeamSize <= 0) g_rules.TeamSize = 1;
            g_rules.MaxTeams = std::max(1, g_rules.MaxPlayers / g_rules.TeamSize);
        }
        replay_rules = g_rules;
        const int effective_phases = late_game_drop ? std::max(phases, 5) : phases;
        g_runtime = MatchRuntime{};
        g_runtime.Running = true;
        g_runtime.StormMaxPhases = effective_phases;
        g_runtime.StormPhase = 0;
        g_runtime.StormRadius = 250000.0;
        g_runtime.StormTargetRadius = 250000.0;
        g_runtime.StormNextMoveIn = 60.0;
        g_runtime.GravityScale = std::max(0.05, g_rules.GravityScale);
        g_runtime.AliveTeams = g_rules.MaxTeams;
        g_runtime.AlivePlayers = g_rules.MaxPlayers;
        g_runtime.MascotsAlive = g_rules.MascotCount;
        g_runtime.InventoryGoldBars = g_rules.StartingGoldBars;
        g_runtime.HumanPlayersAtStart = human_players;
        if (late_game_drop) {
            // Immediate Phase 4/5 drop: skip the lobby and start mid-storm.
            const int drop_phase = std::min(4, std::max(0, effective_phases));
            g_runtime.StormPhase = drop_phase;
            g_runtime.StormNextMoveIn = 45.0;
            g_runtime.StormTargetRadius =
                std::max(15000.0, 250000.0 * std::pow(0.72, static_cast<double>(drop_phase)));
            g_runtime.StormRadius = g_runtime.StormTargetRadius;
            g_runtime.LateCircle = drop_phase >= std::max(1, g_runtime.StormMaxPhases - 2);
            starting_phase = drop_phase;
        }
        g_runtime.LobbyCountdownRemaining = std::max(0.0, g_rules.LobbyCountdownSeconds);
        g_runtime.LobbyCountdownActive = g_rules.LobbyCountdownSeconds > 0.0 &&
                                         g_rules.AllowBots && g_rules.BotFillCap > 0;
        g_runtime.BotBackfillPending = false;
        g_runtime.BotBackfillDone = !g_runtime.LobbyCountdownActive;
        waiting_for_countdown = g_runtime.LobbyCountdownActive;
        for (const auto& weapon : g_rules.StartingWeapons) {
            if (LootPoolAllowsWeapon(g_rules, weapon)) g_runtime.GrantedWeapons.push_back(weapon);
        }
    }
    ApplyCompetitiveRulesToRuntime(replay_build, replay_rules);
    Sandbox::Instance().ResetForMatch();
    BotManager::Instance().ResetForMatch();
    if (!waiting_for_countdown) {
        BotManager::Instance().SpawnBotsForMatch();
    }
    NpcManager::Instance().ResetForMatch();
    if (ProjectR::UE::ReflectionResolver::Instance().IsInitialized()) {
        NpcManager::Instance().SpawnAllServiceNpcs(FVector(0.0, 0.0, 0.0));
    }
    const PlaylistRules rules = CurrentRules();
    if (rules.Stw) {
        StwManager::Instance().StartMission(rules.PlaylistId, "", 0);
    }
    if (!rules.MetaverseKind.empty()) {
        MetaverseManager::Instance().StartFromPlaylist(rules.PlaylistId);
    }
    if (rules.Creative) {
        CreativeManager::Instance().Initialize();
    }
    if (!waiting_for_countdown) {
        StartReplayForMatch(replay_playlist, replay_build, replay_rules, human_players,
                            starting_phase, late_game_drop);
    }
}

void GameModeManager::ApplyPendingBotBackfill() {
    const int live_humans = static_cast<int>(GameServerNet::Instance().PlayerCount());
    PlaylistRules rules;
    int humans = live_humans;
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        if (!g_runtime.Running || !g_runtime.BotBackfillPending) return;
        g_runtime.BotBackfillPending = false;
        g_runtime.BotBackfillDone = true;
        rules = g_rules;
        humans = std::max(g_runtime.HumanPlayersAtStart, live_humans);
        g_runtime.HumanPlayersAtStart = humans;
    }
    const bool late_game_drop = IsLateGamePlaylist(rules.PlaylistId);
    const int starting_phase = Runtime().StormPhase;
    const std::string build_version = CurrentBuildVersion();
    if (!rules.AllowBots || rules.BotFillCap <= 0) {
        StartReplayForMatch(rules.PlaylistId, build_version, rules, humans, starting_phase,
                            late_game_drop);
        return;
    }
    const int cap = std::clamp(rules.BotFillCap, 0, 99);
    const int open_slots = std::max(0, rules.MaxPlayers - humans);
    const int desired = std::min(cap, open_slots);
    BotManager::Instance().ConfigureBotFill(static_cast<uint32_t>(desired));
    BotManager::Instance().SpawnBotsForMatch();
    StartReplayForMatch(rules.PlaylistId, build_version, rules, humans, starting_phase,
                        late_game_drop);
}

namespace {

std::string PrimaryPlayerAccount() {
    const auto players = GameServerNet::Instance().Players();
    std::string fallback;
    for (const auto& player : players) {
        if (player.AccountId.empty() || player.Bot) continue;
        if (player.Host) return player.AccountId;
        if (fallback.empty()) fallback = player.AccountId;
    }
    return fallback.empty() ? std::string("ProjectR_OfflineUser") : fallback;
}

bool HasConnectedHumanPlayer() {
    const auto players = GameServerNet::Instance().Players();
    for (const auto& player : players) {
        if (!player.Bot && !player.AccountId.empty() &&
            (player.Connected || player.Authorized || player.Host)) {
            return true;
        }
    }
    return false;
}

std::string CompetitiveTargetForPlaylist(const std::string& playlist_id) {
    std::string lower;
    lower.reserve(playlist_id.size());
    for (char c : playlist_id) {
        lower.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
    }
    if (lower.find("fncs") != std::string::npos) return "fncs";
    if (lower.find("cup") != std::string::npos || lower.find("tournament") != std::string::npos) {
        return "cup";
    }
    if (lower.find("ranked") != std::string::npos || lower.find("habanero") != std::string::npos) {
        return "ranked";
    }
    if (lower.find("showdown") != std::string::npos || lower.find("arena") != std::string::npos) {
        return "arena";
    }
    return "";
}

} // namespace

void GameModeManager::EndMatch() {
    MatchRewardPayload payload;
    bool was_running = false;
    std::string winner;
    {
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        if (g_runtime.Running) {
            was_running = true;
            g_runtime.Running = false;
            payload.mode = g_rules.Creative ? "creative"
                           : g_rules.Mode == GamePlaylistMode::PartyRoyale ? "party_royale"
                           : g_rules.Stw ? "save_the_world"
                                         : "battle_royale";
            payload.eliminations = static_cast<uint32_t>(std::max(0, g_runtime.EliminationsTotal));
            payload.victory_royale = !g_runtime.Winner.empty();
            payload.stw_mission_completed = g_rules.Stw && StwManager::Instance().Snapshot().MissionComplete;
            if (g_rules.Creative) payload.creative_minutes = static_cast<uint32_t>(g_runtime.Elapsed / 60.0);
            payload.reward_source = "match_end";
            payload.playlist_id = g_rules.PlaylistId;
            if (payload.mode == "save_the_world") {
                payload.account_id = ProjectR::STW::StwCampaignManager::Get().PlayerAccount();
                payload.reward_source = "stw_match_end";
            }
            if (payload.account_id.empty() || payload.account_id == "ProjectR_OfflineUser") {
                const std::string stw_account = ProjectR::STW::StwCampaignManager::Get().PlayerAccount();
                payload.account_id = (!stw_account.empty() && stw_account != "ProjectR_OfflineUser")
                                         ? stw_account
                                         : PrimaryPlayerAccount();
            }
            // Strict human-only gate: a lobby with bots but no connected human
            // player is marked as bot and blocked from rewards/leaderboards.
            const bool bot_lobby = payload.mode != "save_the_world" &&
                                   BotManager::Instance().ActiveBotCount() > 0 &&
                                   (payload.account_id.empty() ||
                                    payload.account_id == "ProjectR_OfflineUser") &&
                                   !HasConnectedHumanPlayer();
            payload.is_bot = bot_lobby || payload.account_id.rfind("Bot_", 0) == 0 ||
                             payload.account_id.rfind("bot_", 0) == 0;
            payload.target = CompetitiveTargetForPlaylist(g_rules.PlaylistId);
        }
        winner = g_runtime.Winner;
    }
    // Finalize the replay outside g_playlist_mtx so the recorder cannot deadlock
    // with match ticking and so a repeated EndMatch call stays idempotent.
    ReplayRecorder::Instance().OnMatchEnded(winner.empty() ? "match_end" : "victory_royale");
    g_replay_started.store(false);
    if (!was_running) return;
    // C++ strict bot exclusion: no HTTP reward or leaderboard commit for bots.
    if (IsBotRewardBlocked(payload)) return;
    RewardReporter::Instance().PostMatchReward(payload);
    if (!payload.target.empty()) {
        RewardReporter::Instance().CommitMatch(payload);
    }
}

bool GameModeManager::ApplyHostCommand(const std::string& command, const std::string& argument) {
    std::string cmd = Lower(command);
    if (!cmd.empty() && cmd[0] == '!') cmd.erase(0, 1);
    // Replay CVars and StartRecordingReplay/StopRecordingReplay are always
    // accepted in Offline and Online progression; never gated by MCP flags.
    if (ReplayRecorder::Instance().ApplyConsoleCommand(cmd, argument)) return true;
    // Sandbox commands (giveweapon/listassets/modweapon/spawnbot/spawnboss/
    // hirenpc/spawnsidekick/givewingsuit/toggleglide/spawnrebootvan/spawnvehicle/
    // giveselfrevive/god/infammo/instantreload/setgravity/timescale/skiptostorm/
    // botsfreeze/ping/cheatscript) are handled by the reflection sandbox first.
    if (Sandbox::Instance().Execute(command, argument)) return true;
    if (cmd == "start") {
        StartMatch();
        return true;
    }
    if (cmd == "end") {
        EndMatch();
        return true;
    }
    if (cmd == "storm") {
        const int phase = std::clamp(std::atoi(argument.c_str()), 1, 12);
        if (argument.empty()) return false;
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        g_runtime.StormPhase = phase;
        g_runtime.LateCircle = phase >= std::max(1, g_runtime.StormMaxPhases - 1);
        const double shrink = std::pow(0.72, static_cast<double>(phase));
        g_runtime.StormTargetRadius = std::max(15000.0, 250000.0 * shrink);
        g_runtime.StormRadius = std::min(g_runtime.StormRadius, g_runtime.StormTargetRadius);
        return true;
    }
    if (cmd == "gravity") {
        char* end = nullptr;
        const double scale = std::strtod(argument.c_str(), &end);
        if (end == argument.c_str()) return false;
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        g_runtime.GravityScale = std::clamp(scale, 0.1, 5.0);
        return true;
    }
    if (cmd == "give") {
        if (argument.empty()) return false;
        std::lock_guard<std::mutex> lock(g_playlist_mtx);
        g_runtime.GrantedWeapons.push_back(argument);
        if (Lower(argument).find("goldbars") != std::string::npos) g_runtime.InventoryGoldBars += 100;
        return true;
    }
    if (cmd == "bots") {
        const int count = std::clamp(std::atoi(argument.c_str()), 0, 99);
        BotManager::Instance().ConfigureBotFill(static_cast<uint32_t>(count));
        {
            std::lock_guard<std::mutex> lock(g_playlist_mtx);
            if (g_rules.AllowBots) g_rules.BotFillCap = count;
        }
        BotManager::Instance().SpawnBotsForMatch();
        return true;
    }
    if (cmd == "event") {
        return EventsManager::Instance().Trigger(argument);
    }
    if (cmd == "kick") {
        return GameServerNet::Instance().KickPlayerByName(argument, "Kicked by host");
    }
    if (cmd == "reboot") {
        GameServerNet::Instance().RebootMatch();
        return true;
    }
    return false;
}

void GameModeManager::ApplyEventModifier(const std::string& modifier, const std::string& event_id) {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    const std::string mod = Lower(modifier);
    if (mod.rfind("pulse:", 0) == 0) {
        // Periodic pulse from an active event: keep the mutator visible without
        // re-applying the one-shot modifiers.
        g_runtime.ActiveMutators.push_back(modifier.substr(6));
        return;
    }
    if (!event_id.empty()) g_runtime.ActiveMutators.push_back("event:" + event_id);
    if (!mod.empty()) g_runtime.ActiveMutators.push_back(mod);
    if (mod == "low_gravity") {
        g_runtime.GravityScale = 0.35;
    } else if (mod == "storm_surge") {
        g_runtime.StormPhase = std::min(g_runtime.StormMaxPhases, g_runtime.StormPhase + 1);
        g_runtime.StormRadius *= 0.85;
        g_runtime.StormTargetRadius = std::min(g_runtime.StormTargetRadius, g_runtime.StormRadius);
        g_runtime.LateCircle = true;
    } else if (mod == "the_end") {
        g_runtime.StormEnded = true;
        g_runtime.LateCircle = true;
    } else if (mod == "supply_drop") {
        g_runtime.GrantedWeapons.push_back("Event_SupplyDrop_Crate");
    } else if (mod == "meteor_shower" || mod == "sky_fire") {
        g_runtime.GrantedWeapons.push_back("Event_" + modifier);
    } else if (mod == "ice_storm") {
        g_runtime.GrantedWeapons.push_back("Event_IceStorm_Chiller");
    } else if (mod == "gold_rush") {
        g_runtime.InventoryGoldBars += 500;
    }
}

void GameModeManager::TickRules(double dt) {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    if (!g_runtime.Running) return;
    if (g_runtime.LobbyCountdownActive) {
        g_runtime.LobbyCountdownRemaining -= dt;
        if (g_runtime.LobbyCountdownRemaining <= 0.0) {
            g_runtime.LobbyCountdownRemaining = 0.0;
            g_runtime.LobbyCountdownActive = false;
            g_runtime.BotBackfillPending = true;
        }
        return;
    }
    g_runtime.Elapsed += dt;

    // Storm phases.
    if (g_rules.StormPhases > 0 && !g_runtime.StormEnded) {
        g_runtime.StormNextMoveIn -= dt * std::max(0.05, g_rules.StormSpeedMultiplier);
        if (g_runtime.StormNextMoveIn <= 0.0) {
            g_runtime.StormNextMoveIn = 60.0;
            if (g_runtime.StormPhase < g_runtime.StormMaxPhases) {
                g_runtime.StormPhase++;
                const double factor = 1.0 - 0.14 * g_runtime.StormPhase / std::max(1, g_runtime.StormMaxPhases);
                g_runtime.StormTargetRadius = std::max(15000.0, g_runtime.StormTargetRadius * std::clamp(factor, 0.4, 0.95));
                g_runtime.LateCircle = g_runtime.StormPhase >= std::max(1, g_runtime.StormMaxPhases - 2);
                // Safe zone center drifts toward a new point each phase.
                g_runtime.StormCenter.X += std::sin(g_runtime.StormPhase * 1.7) * 3500.0;
                g_runtime.StormCenter.Y += std::cos(g_runtime.StormPhase * 2.3) * 3500.0;
            } else {
                g_runtime.StormEnded = true;
            }
        }
        const double diff = g_runtime.StormRadius - g_runtime.StormTargetRadius;
        if (diff > 1.0) {
            g_runtime.StormRadius -= diff * std::min(1.0, dt * 0.05);
        }
        g_runtime.LateCircle = g_runtime.LateCircle ||
                               g_runtime.StormPhase >= std::max(1, g_runtime.StormMaxPhases - 2);
    }

    // Floor is Lava.
    if (g_rules.RisingLava) {
        g_runtime.LavaHeight += g_rules.LavaRiseSpeed * dt;
    }

    // Score limits.
    if (g_rules.ScoreLimit > 0) {
        for (int i = 0; i < 2; ++i) {
            if (g_runtime.Score[i] >= g_rules.ScoreLimit) {
                g_runtime.Winner = i == 0 ? "Team 0" : "Team 1";
            }
        }
    }
    if (g_rules.EliminationGoal > 0) {
        for (int i = 0; i < 2; ++i) {
            if (g_runtime.Score[i] >= g_rules.EliminationGoal) {
                g_runtime.Winner = i == 0 ? "Team 0" : "Team 1";
            }
        }
    }
}

void GameModeManager::TickOnce(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    g_tick_count.fetch_add(1);

    SetServerCrashContext("GameModeManager", "TickOnce");

    const MatchRuntime runtime_snapshot = Runtime();
    const double time_scale = std::clamp(runtime_snapshot.TimeScale, 0.1, 5.0);
    const double sim_dt = delta_seconds * time_scale;
    const bool bots_frozen = Sandbox::Instance().BotsFrozen();

    // Order matters: gameplay hooks before bots so bots see fresh positions.
    GameServerNet::Instance().Tick(sim_dt);
    EventsManager::Instance().Tick(sim_dt);
    GameplayModern::Instance().Tick(sim_dt);
    Sandbox::Instance().Tick(sim_dt);
    TickRules(sim_dt);
    ApplyPendingBotBackfill();
    {
        const MatchRuntime after_rules = Runtime();
        if (after_rules.Running && !after_rules.Winner.empty()) {
            ReplayRecorder::Instance().OnVictoryRoyale(after_rules.Winner);
        }
        if (after_rules.Running) {
            ReplayRecorder::Instance().OnTick(sim_dt);
        }
    }

    // Bot, NPC and reward cadence follow the hardware scaler profile so
    // Steam Deck / PS4 / Xbox One sessions stay above 60 FPS budgets.
    static std::mutex cadence_mtx;
    static double bot_accum = 0.0;
    static double npc_accum = 0.0;
    static double reward_accum = 0.0;
    {
        const auto perf_snapshot = HardwareScaler::Instance().Snapshot();
        const PerformanceSettings& perf = *perf_snapshot;
        std::lock_guard<std::mutex> lock(cadence_mtx);
        if (bots_frozen) {
            // botsfreeze 1: pause bot AI ticks and movement completely.
            bot_accum = 0.0;
        } else {
            bot_accum += sim_dt;
        }
        npc_accum += sim_dt;
        const double bot_step = 1.0 / std::max(1.0, perf.AiUpdateHz);
        const double npc_step = 1.0 / std::max(1.0, perf.NpcUpdateHz);
        if (!bots_frozen && bot_accum >= bot_step) {
            const double step = std::min(bot_accum, 0.5);
            bot_accum = 0.0;
            BotManager::Instance().TickBots(step);
        }
        if (npc_accum >= npc_step) {
            const double step = std::min(npc_accum, 0.5);
            npc_accum = 0.0;
            NpcManager::Instance().Tick(step);
        }
        const auto mode = CurrentMode();
        if (mode == GamePlaylistMode::Creative || mode == GamePlaylistMode::PartyRoyale) {
            reward_accum += sim_dt;
            if (reward_accum >= 900.0) {
                reward_accum = 0.0;
                MatchRewardPayload reward;
                reward.mode = (mode == GamePlaylistMode::Creative) ? "creative" : "party_royale";
                reward.creative_minutes = 15;
                reward.reward_source = "creative_interval";
                const std::string stw_account = ProjectR::STW::StwCampaignManager::Get().PlayerAccount();
                reward.account_id = (!stw_account.empty() && stw_account != "ProjectR_OfflineUser")
                                        ? stw_account
                                        : PrimaryPlayerAccount();
                RewardReporter::Instance().PostMatchReward(reward);
            }
        } else {
            reward_accum = 0.0;
        }
    }
    StwManager::Instance().Tick(sim_dt);
    ProjectR::STW::StwCampaignManager::Get().Tick(static_cast<float>(sim_dt));
    ProjectR::Gameplay::ModernMechanicsManager::Get().TickSelfRevives(static_cast<float>(sim_dt));
    CreativeManager::Instance().Tick(sim_dt);
    MetaverseManager::Instance().Tick(sim_dt);
    ClearServerCrashContext();
}

void GameModeManager::TickLoop() {
    while (g_running.load()) {
        const uint32_t base_hz = g_tick_rate.load() > 0 ? g_tick_rate.load() : 60;
        const uint32_t hz = std::max<uint32_t>(
            20, static_cast<uint32_t>(std::lround(HardwareScaler::Instance().EffectiveTickRate(base_hz))));
        const auto interval = std::chrono::microseconds(1'000'000 / hz);
        const double dt = 1.0 / static_cast<double>(hz);
        const auto frame_start = std::chrono::steady_clock::now();
        TickOnce(dt);
        const auto elapsed = std::chrono::steady_clock::now() - frame_start;
        if (elapsed < interval) {
            std::this_thread::sleep_for(interval - elapsed);
        }
    }
}

} // namespace ProjectR::Server
