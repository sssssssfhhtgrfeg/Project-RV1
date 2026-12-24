#pragma once

// Server-side replay recording controller. Resolves UGameInstance recording
// entry points and UDemoNetDriver event helpers through runtime reflection so
// the same code works from UE4.10 (OT1 / v12.41) through UE5.6+ (v44.10+).
// When a build strips server-side DemoNetDriver the recorder keeps a safe
// metadata fallback and never crashes the match.

#include "ue_reflection.h"

#include <cstdint>
#include <mutex>
#include <set>
#include <string>
#include <vector>

namespace ProjectR::Server {

struct ReplayEvent {
    std::string Type;
    std::string Actor;
    std::string Target;
    std::string Weapon;
    std::string Detail;
    double TimeSeconds = 0.0;
    int64_t BotId = 0;
};

struct ReplayStatus {
    bool Enabled = true;
    bool Recording = false;
    bool Finalized = false;
    bool EngineAvailable = false;
    bool StartResolved = false;
    bool StopResolved = false;
    bool DemoNetDriverResolved = false;
    bool AddEventResolved = false;
    bool FallbackMode = false;
    bool LateGameDrop = false;
    uint64_t MatchId = 0;
    int PlayerCount = 0;
    int BotCount = 0;
    int Eliminations = 0;
    int EventsRecorded = 0;
    int StartAttempts = 0;
    int StopAttempts = 0;
    double LengthSeconds = 0.0;
    std::string ReplayName;
    std::string FriendlyName;
    std::string Playlist;
    std::string BuildVersion;
    std::string LastError;
    std::vector<ReplayEvent> Events;
};

class ReplayRecorder {
public:
    static ReplayRecorder& Instance();

    bool RecordingEnabled() const;
    void ReloadConfiguration();
    void SetRecordingEnabled(bool enabled);

    // Dynamic reflection resolution: UGameInstance::StartRecordingReplay,
    // UGameInstance::StopRecordingReplay, UDemoNetDriver::AddEvent and
    // checkpoint/flush helpers. Safe to call repeatedly.
    void ResolveReflection();

    bool StartRecording(const std::string& playlist, const std::string& build_version,
                        int player_count, int bot_count, int starting_phase = 0,
                        bool late_game_drop = false);
    bool OnMatchStarted(const std::string& playlist, const std::string& build_version,
                        int player_count, int bot_count, int starting_phase = 0,
                        bool late_game_drop = false);
    bool StopRecording(const std::string& reason);
    bool OnMatchEnded(const std::string& reason);
    void OnServerShutdown();
    void OnTick(double delta_seconds);

    void OnElimination(const std::string& killer, const std::string& victim,
                       const std::string& weapon, bool victim_is_bot, int bot_id = 0,
                       bool killer_is_bot = false);
    void OnVictoryRoyale(const std::string& winner);
    void OnLoadoutChanged(int bot_id, const std::string& bot_name,
                          const std::string& weapon_id);
    bool RecordDemoEvent(const std::string& event_type, const std::string& payload_json);
    // Handles replay console commands/CVars (bEnableReplays,
    // demo.ClientRecordAsyncEndOfFrame, demo.RecordHz, StartRecordingReplay,
    // StopRecordingReplay, demorec). Never blocks offline/online progression.
    bool ApplyConsoleCommand(const std::string& command, const std::string& argument);

    std::string BuildReplayName(const std::string& playlist,
                                const std::string& build_version) const;
    ReplayStatus Snapshot() const;
    std::string StatusJson() const;
    std::string FallbackHeaderJson() const;

    // Entry points for external hooks (client hook / test harness).
    bool StartFromExternalHook(ProjectR::UE::UObject* game_instance, const std::string& name,
                               const std::string& friendly_name);
    bool StopFromExternalHook(ProjectR::UE::UObject* game_instance);

    void ResetForTests();

private:
    ReplayRecorder();

    void ReloadConfigurationLocked();
    void ResolveReflectionLocked();
    bool InvokeStartRecordingLocked(ProjectR::UE::UObject* game_instance, const std::string& name,
                                    const std::string& friendly);
    bool InvokeStopRecordingLocked(ProjectR::UE::UObject* game_instance);
    bool InvokeDemoEventLocked(const std::string& event_type, const std::string& payload_json);
    bool InvokeConsoleCommandLocked(ProjectR::UE::UObject* controller, const std::string& command);
    void ApplyEngineReplayCvarsLocked();
    void InvokeDemoFlushLocked();
    bool AddEventLocked(const ReplayEvent& event, bool count_elimination);
    bool StopRecordingLocked(const std::string& reason, bool force);
    std::string BuildFallbackJsonLocked() const;
    void WriteFallbackArtifactLocked();

    mutable std::mutex Mutex_;
    bool Enabled_ = true;
    bool Recording_ = false;
    bool Finalized_ = false;
    bool EngineAvailable_ = false;
    bool EngineRecording_ = false;
    bool FallbackMode_ = false;
    bool FallbackArtifactWritten_ = false;
    bool VictoryRecorded_ = false;
    bool StartResolved_ = false;
    bool StopResolved_ = false;
    bool DemoNetDriverResolved_ = false;
    bool AddEventResolved_ = false;
    bool CvarsApplied_ = false;
    bool LateGameDrop_ = false;
    uint64_t MatchId_ = 0;
    int PlayerCount_ = 0;
    int BotCount_ = 0;
    int Eliminations_ = 0;
    int EventsRecorded_ = 0;
    int StartAttempts_ = 0;
    int StopAttempts_ = 0;
    double LengthSeconds_ = 0.0;
    double StartRetryRemaining_ = 0.0;
    double StartRetryCooldown_ = 0.0;
    std::string ReplayName_;
    std::string FriendlyName_;
    std::string Playlist_;
    std::string BuildVersion_;
    std::string LastError_;
    std::string StopReason_;
    std::string FallbackArtifactPath_;
    std::vector<ReplayEvent> Events_;
    std::set<int64_t> EliminatedBotIds_;
    std::set<std::string> EliminatedVictimKeys_;
    ProjectR::UE::UObject* GameInstance_ = nullptr;
    ProjectR::UE::UObject* StartFunction_ = nullptr;
    ProjectR::UE::UObject* StopFunction_ = nullptr;
    ProjectR::UE::UObject* DemoNetDriver_ = nullptr;
    ProjectR::UE::UObject* AddEventFunction_ = nullptr;
    ProjectR::UE::UObject* FlushCheckpointFunction_ = nullptr;
    ProjectR::UE::UObject* StopDemoFunction_ = nullptr;
    ProjectR::UE::UObject* FlushNetDormancyFunction_ = nullptr;
};

// Lightweight bridges for gameplay files.
void NotifyReplayElimination(const std::string& killer, const std::string& victim,
                             const std::string& weapon, bool victim_is_bot, int bot_id,
                             bool killer_is_bot);
void NotifyReplayLoadoutChange(int bot_id, const std::string& bot_name,
                               const std::string& weapon_id);
void NotifyReplayVictory(const std::string& winner);

} // namespace ProjectR::Server
