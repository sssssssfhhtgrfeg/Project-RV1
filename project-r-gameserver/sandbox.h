#pragma once

// Runtime reflection sandbox for ProjectR_GS.
//
// Commands are reachable through ProjectR_GS_ApplyHostCommand, UDP host
// commands and cheatscript lines. Asset names come from the auto-update
// manifest (auto_update_manifest.{h,cpp}) plus a bounded GUObjectArray scan,
// and every engine action uses the runtime reflection helpers in
// ue_reflection.{h,cpp} (no hardcoded engine offsets).

#include "ue_reflection.h"

#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

namespace ProjectR::Server {

struct WeaponModSettings {
    double FireRateMult = 1.0;
    double DamageMult = 1.0;
    bool NoRecoil = false;
    bool NoSpread = false;
};

class Sandbox {
public:
    static Sandbox& Instance();

    // True when the first command token is handled by the sandbox.
    bool IsCommand(const std::string& command) const;
    // Runs a host command. Supports "<cmd> <arg>" in the command string,
    // leading '!', and multi-command "cheatscript a; b; c" lines.
    bool Execute(const std::string& command, const std::string& argument);
    bool ExecuteLine(const std::string& line);

    // Called from GameModeManager::TickOnce (simulation delta).
    void Tick(double delta_seconds);
    void ResetForMatch();

    bool IsGodMode() const;
    bool InfiniteAmmo() const;
    bool InstantReload() const;
    bool BotsFrozen() const;
    double TimeScale() const;
    WeaponModSettings WeaponMods() const;
    bool SelfReviveGranted() const;
    bool GlideActive() const;
    bool WingsuitGranted() const;

    std::string LastMessage() const;
    std::vector<std::string> LastAssets() const;
    std::string StatusJson() const;

    // Parsing helpers exposed for focused tests.
    static bool ParseWeaponModArgs(const std::string& argument, WeaponModSettings& out, std::string& error);
    static bool ParseToggle(const std::string& argument, bool current, bool& out);

private:
    Sandbox() = default;

    bool ApplyCommand(const std::string& cmd, const std::string& argument);
    bool CmdGiveWeapon(const std::string& argument);
    bool CmdListAssets(const std::string& argument);
    bool CmdModWeapon(const std::string& argument);
    bool CmdSpawnBot(const std::string& argument);
    bool CmdSpawnBoss(const std::string& argument);
    bool CmdHireNpc(const std::string& argument);
    bool CmdSpawnSidekick(const std::string& argument);
    bool CmdGiveWingsuit();
    bool CmdToggleGlide();
    bool CmdSpawnRebootVan();
    bool CmdSpawnVehicle(const std::string& argument);
    bool CmdGiveSelfRevive();
    bool CmdSetGravity(const std::string& argument);
    bool CmdSkipToStorm(const std::string& argument);
    bool CmdTimeScale(const std::string& argument);
    bool CmdBotsFreeze(const std::string& argument);
    bool CmdToggleGod(const std::string& argument);
    bool CmdToggleInfiniteAmmo(const std::string& argument);
    bool CmdToggleInstantReload(const std::string& argument);
    bool CmdPing(const std::string& argument);

    bool FindLocalPlayer(ProjectR::UE::UObject*& out_controller, ProjectR::UE::UObject*& out_pawn) const;
    void SetResult(bool ok, const std::string& message, std::vector<std::string> assets = {});
    void PrintOutput(ProjectR::UE::UObject* controller, const std::string& text) const;

    mutable std::mutex Mutex_;
    std::string LastMessage_;
    std::vector<std::string> LastAssets_;
    bool GodMode_ = false;
    bool InfiniteAmmo_ = false;
    bool InstantReload_ = false;
    bool BotsFrozen_ = false;
    double TimeScale_ = 1.0;
    WeaponModSettings WeaponMods_{};
    bool WingsuitGranted_ = false;
    bool GlideActive_ = false;
    bool SelfReviveGranted_ = false;
    std::vector<uint64_t> HiredFollowers_;
    std::vector<ProjectR::UE::UObject*> SpawnedVehicles_;
    // Captured base stat values so repeated modweapon calls compose from the
    // original weapon values rather than compounding.
    std::unordered_map<std::string, double> BaseStats_;
    double TickAccum_ = 0.0;
};

} // namespace ProjectR::Server
