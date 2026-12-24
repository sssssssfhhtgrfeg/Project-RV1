#pragma once

#include "ue_reflection.h"
#include <cstdint>
#include <string>
#include <vector>

namespace ProjectR::Server {

enum class ClientPlatform {
    WindowsPc,
    WindowsHandheld,
    LinuxSteamDeck,
    MacAppleSilicon,
    VirtualMachine,
    XboxOne,
    XboxSeries,
    Ps4,
    Ps5,
    Ios,
    Android,
    Other,
};

struct ModuleEntry {
    std::string Name;
    std::string Path;
    bool Signed = false;
};

/// Server-side heartbeat input for one account (Heartbeat Mode uses the same
/// structure for Xbox / PlayStation consoles and iOS / Android mobile clients).
struct HeartbeatInput {
    std::string AccountId;
    std::string Platform;      // platform id or raw User-Agent
    std::string SessionToken;  // signed token from the Rust backend
    std::string BuildVersion;
    std::string Mode;
    std::string Source = "server";
    std::vector<double> FrameSamplesMs;
    std::vector<ModuleEntry> Modules;

    bool HasMovement = false;
    bool HasPrevPosition = false;
    ProjectR::UE::FVector PrevPosition{};
    ProjectR::UE::FVector Position{};
    ProjectR::UE::FVector Velocity{};
    double MoveDtSeconds = 0.0;
    std::vector<std::string> MovementFlags;

    uint32_t ShotsFired = 0;
    double MinShotIntervalMs = 0.0;
    double MaxDamageHit = 0.0;
    uint32_t EliminationsLastMinute = 0;
    uint32_t Headshots = 0;
    uint32_t Hits = 0;

    uint32_t PacketsSentPerSecond = 0;
    uint64_t BytesSentPerSecond = 0;

    uint32_t InventoryMutationsLastMinute = 0;
    uint32_t BuildsLastSecond = 0;
    uint32_t EditsLastSecond = 0;
    bool InventoryHashMismatch = false;
    uint32_t DesyncCount = 0;
};

struct HeartbeatVerdict {
    bool Allowed = true;
    std::string Action = "allow"; // allow, kick, ban, reject
    int Suspicion = 0;
    int Delta = 0;
    std::vector<std::string> Flags;
    std::vector<std::string> Exemptions;
    std::vector<std::string> FlaggedModules;
    std::string Mode = "pc"; // pc or console
    std::string PlatformId;
    double NormalizedDtMs = 0.0;
    int SpikeCount = 0;
    bool TokenOk = false;
    std::string Message;
};

struct NormalizedDt {
    double MedianMs = 0.0;
    double RawTotalMs = 0.0;
    double NormalizedTotalMs = 0.0;
    int SpikeCount = 0;
    int Samples = 0;
};

// Server-side movement, fire-rate and heartbeat validation with explicit
// Wine/Proton/DXVK/VKD3D/gamescope and CrossOver/GPTK/Rosetta exemptions.
class ServerShield {
public:
    static ServerShield& Instance();

    /// Check the configured admin token without granting any player bypass.
    bool VerifyAdminSecret(const std::string& secret) const;
    /// Grant a 15-minute movement/fire-rate bypass for one specific player ID.
    /// The grant expires automatically and can be revoked explicitly.
    bool AuthorizeAdminSecret(const std::string& player_id, const std::string& secret);
    void RevokeAdmin(const std::string& player_id);
    bool ValidatePlayerMovement(const std::string& player_id,
                                const ProjectR::UE::FVector& prev_pos,
                                const ProjectR::UE::FVector& next_pos,
                                double delta_seconds);
    bool ValidateFireRate(const std::string& player_id,
                          double seconds_since_last_shot,
                          double min_weapon_interval);
    /// Authorize one teleport to a server-chosen respawn location. Client
    /// movement packets must match this location within the tolerance and the
    /// approval expires after a few seconds.
    void ApproveRespawn(const std::string& player_id, const ProjectR::UE::FVector& location);
    uint64_t BlockedViolations() const;

    // ----- Platform + translation layers -----
    static ClientPlatform DetectPlatform(const std::string& hint_or_ua);
    static std::string PlatformId(ClientPlatform p);
    static bool IsConsolePlatform(ClientPlatform p);
    static bool IsMobilePlatform(ClientPlatform p);
    static bool UsesHeartbeatMode(ClientPlatform p);
    static bool IsTranslationPlatform(ClientPlatform p);
    static bool IsTranslationLayerWhitelisted(ClientPlatform p, const std::string& module_name_or_path);
    static NormalizedDt NormalizeFrameTimes(const std::vector<double>& samples, bool translation_layer);

    void SetClientPlatform(const std::string& player_id, const std::string& platform);
    ClientPlatform ClientPlatformOf(const std::string& player_id) const;

    // ----- Signed session tokens (HMAC-SHA256, interoperable with project-r-shield) -----
    static std::string Sha256Hex(const std::string& data);
    static std::string HmacSha256Hex(const std::string& key, const std::string& data);
    static std::string Base64UrlEncode(const std::string& data);
    static std::string Base64UrlDecode(const std::string& data, bool* ok = nullptr);
    void SetTokenSecret(const std::string& secret);
    std::string TokenSecret() const;
    std::string IssueSessionToken(const std::string& account, const std::string& platform,
                                  long long now_unix, long long ttl_seconds = 300) const;
    bool VerifySessionToken(const std::string& token, const std::string& account,
                            ClientPlatform platform, long long now_unix,
                            std::string* out_reason = nullptr) const;

    // ----- Heartbeat evaluation (PC + Console Heartbeat Mode) -----
    HeartbeatVerdict EvaluateHeartbeat(const HeartbeatInput& input, long long now_unix_ms);
    std::string ScoresJson() const;
    std::string LastVerdictJson(const std::string& account) const;
    void ResetForTests();
};

} // namespace ProjectR::Server
