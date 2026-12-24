// Host tests for the live ServerShield anticheat layer: platform detection,
// translation-layer whitelists, movement/fire validation, server-approved
// respawns (closing the teleport bypass), signed tokens, and heartbeat scoring.
// Linux host build uses tests/windows_stub and -DPROJECTR_SYNTAX_CHECK.

#include "anticheat.h"

#include <cmath>
#include <cstdlib>
#include <iostream>
#include <limits>
#include <string>

using namespace ProjectR::Server;
using ProjectR::UE::FVector;

namespace {
int g_failures = 0;

void Check(bool condition, const char* what) {
    if (!condition) {
        std::cerr << "FAIL: " << what << "\n";
        ++g_failures;
    }
}

bool HasFlag(const HeartbeatVerdict& v, const std::string& flag) {
    for (const auto& f : v.Flags) if (f == flag) return true;
    return false;
}

bool HasEntry(const std::vector<std::string>& list, const std::string& value) {
    for (const auto& item : list) if (item == value) return true;
    return false;
}

void SetEnv(const char* name, const char* value) {
#ifdef _WIN32
    _putenv_s(name, value ? value : "");
#else
    if (value) setenv(name, value, 1);
    else unsetenv(name);
#endif
}
}

static void test_platforms_and_whitelists() {
    Check(ServerShield::DetectPlatform("windows_pc") == ClientPlatform::WindowsPc, "windows pc");
    Check(ServerShield::DetectPlatform("ROG Ally") == ClientPlatform::WindowsHandheld, "rog ally handheld");
    Check(ServerShield::DetectPlatform("Steam Deck") == ClientPlatform::LinuxSteamDeck, "steam deck");
    Check(ServerShield::DetectPlatform("Proton") == ClientPlatform::LinuxSteamDeck, "proton");
    Check(ServerShield::DetectPlatform("macOS") == ClientPlatform::MacAppleSilicon, "macos");
    Check(ServerShield::DetectPlatform("virtual_machine") == ClientPlatform::VirtualMachine, "vm");
    Check(ServerShield::DetectPlatform("PS5") == ClientPlatform::Ps5, "ps5");
    Check(ServerShield::DetectPlatform("Xbox Series X") == ClientPlatform::XboxSeries, "xbox series");
    Check(ServerShield::DetectPlatform("iPhone") == ClientPlatform::Ios, "ios");
    Check(ServerShield::DetectPlatform("Android") == ClientPlatform::Android, "android");

    Check(ServerShield::IsConsolePlatform(ClientPlatform::Ps5), "ps5 console");
    Check(ServerShield::IsConsolePlatform(ClientPlatform::XboxOne), "xbox one console");
    Check(ServerShield::IsMobilePlatform(ClientPlatform::Ios), "ios mobile");
    Check(ServerShield::IsMobilePlatform(ClientPlatform::Android), "android mobile");
    Check(ServerShield::UsesHeartbeatMode(ClientPlatform::Ps4), "ps4 heartbeat");
    Check(!ServerShield::UsesHeartbeatMode(ClientPlatform::WindowsPc), "pc not heartbeat");
    Check(ServerShield::IsTranslationPlatform(ClientPlatform::LinuxSteamDeck), "deck translation");
    Check(ServerShield::IsTranslationPlatform(ClientPlatform::MacAppleSilicon), "mac translation");
    Check(ServerShield::IsTranslationPlatform(ClientPlatform::VirtualMachine), "vm translation");
    Check(!ServerShield::IsTranslationPlatform(ClientPlatform::WindowsPc), "pc not translation");

    Check(ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::LinuxSteamDeck, "wine64-preloader"),
          "wine whitelisted");
    Check(ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::LinuxSteamDeck, "libvulkan.so.1"),
          "vulkan whitelisted");
    Check(ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::MacAppleSilicon, "libMoltenVK.dylib"),
          "moltenvk whitelisted");
    Check(ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::VirtualMachine, "vmtoolsd.exe"),
          "vmware tools whitelisted");
    Check(ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::WindowsPc, "GameOverlayRenderer64.dll"),
          "steam overlay whitelisted");
    Check(!ServerShield::IsTranslationLayerWhitelisted(ClientPlatform::WindowsPc, "cheatengine-x86_64.exe"),
          "cheat engine not whitelisted");

    const NormalizedDt raw = ServerShield::NormalizeFrameTimes({16.0, 16.0, 16.0, 250.0, 16.0}, false);
    Check(raw.Samples == 5, "frame sample count");
    Check(raw.SpikeCount == 1, "frame spike detected");
    Check(raw.NormalizedTotalMs < raw.RawTotalMs, "frame spike clamped");
    const NormalizedDt translated = ServerShield::NormalizeFrameTimes({16.0, 16.0, 250.0}, true);
    Check(translated.NormalizedTotalMs >= raw.NormalizedTotalMs - 0.01, "translation allows larger cap");
}

static void test_movement_and_respawn_bypass() {
    auto& shield = ServerShield::Instance();
    shield.ResetForTests();
    shield.SetClientPlatform("p1", "windows_pc");

    Check(shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(200, 0, 0), 0.1),
          "normal sprint movement allowed");
    // The old rule returned true for any step over 20,000 units. This must now fail.
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(25000, 0, 0), 1.0),
          "unapproved 20k+ teleport rejected");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(25000, 0, 0), 20.0),
          "20k+ teleport rejected even with a long delta");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(10000, 0, 0), 0.1),
          "speed hack rejected");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(std::numeric_limits<double>::quiet_NaN(), 0, 0), 0.1),
          "NaN position rejected");
    Check(shield.BlockedViolations() >= 3, "violations counted");

    shield.ApproveRespawn("p1", FVector(30000.0, 0.0, 2500.0));
    Check(shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(30000.0, 0.0, 2500.0), 1.0),
          "approved respawn teleport allowed");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(30000.0, 0.0, 2500.0), 1.0),
          "respawn approval is one-shot");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(30000.0, 0.0, 2500.0), 0.01),
          "consumed respawn approval cannot be reused");

    shield.SetClientPlatform("deck", "linux_steam_deck");
    Check(shield.ValidatePlayerMovement("deck", FVector(0, 0, 0), FVector(3000, 0, 0), 1.0),
          "translation platform speed allowance");
}

static void test_fire_rate_and_admin_bypass() {
    auto& shield = ServerShield::Instance();
    shield.ResetForTests();
    Check(shield.ValidateFireRate("p1", 0.5, 0.1), "normal fire interval allowed");
    Check(!shield.ValidateFireRate("p1", 0.02, 0.1), "rapid fire rejected");
    Check(shield.ValidateFireRate("p1", 0.07, 0.1), "interval above 60 percent allowed");
    Check(shield.ValidateFireRate("p1", -1.0, 0.1), "invalid time fail-open keeps gameplay safe");
    const uint64_t before = shield.BlockedViolations();
    Check(!shield.ValidateFireRate("p1", 0.01, 0.1), "rejected rapid fire counted");
    Check(shield.BlockedViolations() == before + 1, "fire violation counter");

    SetEnv("PROJECTR_ADMIN_TOKEN", "unit-admin-secret");
    Check(shield.AuthorizeAdminSecret("p1", "unit-admin-secret"), "admin authorize");
    Check(shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(99999, 0, 0), 0.01),
          "admin whitelist bypass");
    Check(shield.ValidateFireRate("p1", 0.001, 0.1), "admin whitelist fire bypass");
    shield.RevokeAdmin("p1");
    Check(!shield.ValidatePlayerMovement("p1", FVector(0, 0, 0), FVector(99999, 0, 0), 0.01),
          "revoked admin bypass removed");
    SetEnv("PROJECTR_ADMIN_TOKEN", nullptr);
}

static void test_tokens_and_heartbeat() {
    auto& shield = ServerShield::Instance();
    shield.ResetForTests();
    shield.SetTokenSecret("unit-token-secret");

    const long long now = 1000000;
    const std::string pc_token = shield.IssueSessionToken("acct_1", "windows_pc", now, 300);
    Check(!pc_token.empty(), "issue pc token");
    Check(shield.VerifySessionToken(pc_token, "acct_1", ClientPlatform::WindowsPc, now + 5),
          "verify pc token");
    Check(!shield.VerifySessionToken(pc_token, "other_acct", ClientPlatform::WindowsPc, now + 5),
          "token bound to account");
    Check(!shield.VerifySessionToken(pc_token, "acct_1", ClientPlatform::LinuxSteamDeck, now + 5),
          "token bound to platform");
    Check(!shield.VerifySessionToken(pc_token, "acct_1", ClientPlatform::WindowsPc, now + 300),
          "token expiry enforced");
    Check(!shield.VerifySessionToken(pc_token + "x", "acct_1", ClientPlatform::WindowsPc, now + 5),
          "tampered token rejected");

    const std::string console_token = shield.IssueSessionToken("acct_2", "ps5", now, 300);
    Check(!console_token.empty(), "issue console token");
    Check(shield.VerifySessionToken(console_token, "acct_2", ClientPlatform::Ps5, now + 5),
          "verify console token");
    Check(!shield.VerifySessionToken(console_token, "acct_2", ClientPlatform::WindowsPc, now + 5),
          "console token wrong platform rejected");

    HeartbeatInput input;
    input.AccountId = "acct_1";
    input.Platform = "windows_pc";
    input.BuildVersion = "12.41";
    input.SessionToken = pc_token;
    input.FrameSamplesMs = {16.6, 16.6, 16.7, 16.5};
    HeartbeatVerdict pass = shield.EvaluateHeartbeat(input, now * 1000);
    Check(pass.TokenOk && pass.Allowed && pass.Action == "allow", "clean heartbeat allowed");

    HeartbeatInput no_token = input;
    no_token.SessionToken.clear();
    HeartbeatVerdict fail = shield.EvaluateHeartbeat(no_token, now * 1000);
    Check(!fail.TokenOk && !fail.Allowed && fail.Action == "reject", "missing token rejected");

    shield.ResetForTests();
    shield.SetTokenSecret("unit-token-secret");
    HeartbeatInput cheat = input;
    cheat.AccountId = "acct_cheat";
    cheat.SessionToken = shield.IssueSessionToken("acct_cheat", "windows_pc", now, 300);
    cheat.Modules.push_back(ModuleEntry{"CheatEngine.exe", "C:\\Tools\\CheatEngine.exe", false});
    cheat.HasMovement = true;
    cheat.HasPrevPosition = true;
    cheat.PrevPosition = FVector(0, 0, 100);
    cheat.Position = FVector(40000, 0, 100);
    cheat.MoveDtSeconds = 0.016;
    HeartbeatVerdict flagged = shield.EvaluateHeartbeat(cheat, now * 1000);
    Check(HasFlag(flagged, "blocked_module"), "blocked module flagged");
    Check(HasFlag(flagged, "teleport"), "heartbeat teleport flagged");
    Check(!flagged.FlaggedModules.empty() && flagged.FlaggedModules[0] == "CheatEngine.exe", "flagged module name");
    Check(flagged.Suspicion > 0, "suspicion increased");

    shield.ResetForTests();
    shield.SetTokenSecret("unit-token-secret");
    HeartbeatInput deck;
    deck.AccountId = "acct_deck";
    deck.Platform = "linux_steam_deck";
    deck.SessionToken = shield.IssueSessionToken("acct_deck", "linux_steam_deck", now, 300);
    deck.FrameSamplesMs = {16.0, 16.0, 200.0};
    deck.Modules.push_back(ModuleEntry{"libwine", "/usr/lib/libwine.so", false});
    deck.Modules.push_back(ModuleEntry{"vulkan", "/usr/lib/libvulkan.so.1", false});
    HeartbeatVerdict deck_pass = shield.EvaluateHeartbeat(deck, now * 1000);
    Check(deck_pass.TokenOk && deck_pass.Allowed, "translation layers not punished");
    Check(HasEntry(deck_pass.Exemptions, "vulkan"), "whitelisted layer exempted");
    Check(!HasFlag(deck_pass, "blocked_module"), "translation layers not blocked");

    SetEnv("PROJECTR_ANTICHEAT_ENABLED", "0");
    HeartbeatInput disabled;
    disabled.AccountId = "acct_disabled";
    disabled.Platform = "windows_pc";
    HeartbeatVerdict off = shield.EvaluateHeartbeat(disabled, now * 1000);
    Check(off.Allowed && off.Action == "allow" && off.TokenOk, "automatic anticheat can be disabled");
    SetEnv("PROJECTR_ANTICHEAT_ENABLED", nullptr);

    shield.ResetForTests();
}

int main() {
    test_platforms_and_whitelists();
    test_movement_and_respawn_bypass();
    test_fire_rate_and_admin_bypass();
    test_tokens_and_heartbeat();
    if (g_failures != 0) {
        std::cerr << "anticheat_test: " << g_failures << " failure(s)\n";
        return 1;
    }
    std::cout << "anticheat_test: all checks passed\n";
    return 0;
}
