#include "anticheat.h"
#include "ue_helpers.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <sstream>
#include <unordered_map>
#include <unordered_set>

namespace ProjectR::Server {

namespace {

constexpr double kMaxValidSpeedUnitsPerSec = 2600.0;
constexpr double kMaxVerticalSpeed = 4200.0;
constexpr double kTeleportDistance = 12000.0;
constexpr double kSlackUnits = 350.0;
constexpr int kKickThreshold = 100;
constexpr int kBanThreshold = 170;
constexpr int kMaxScore = 300;
constexpr int kDecayPerMinute = 6;
constexpr size_t kMaxReplayProtection = 4096;
constexpr long long kAdminAuthTtlMs = 15LL * 60 * 1000;

std::atomic<uint64_t> g_violations{0};
std::mutex g_admin_mtx;
// Player account ID -> steady-clock expiry (ms) for an explicit admin session.
std::unordered_map<std::string, long long> g_whitelisted_admins;

struct PendingRespawn {
    ProjectR::UE::FVector Location{};
    long long ExpiresAtMs = 0;
};
// One-shot, short-lived server approvals for respawn teleports.
std::unordered_map<std::string, PendingRespawn> g_approved_respawns;

std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string GetEnvString(const char* name) {
    const DWORD needed = GetEnvironmentVariableA(name, nullptr, 0);
    if (needed == 0 || needed > 64 * 1024) return "";
    std::string out(needed, '\0');
    const DWORD len = GetEnvironmentVariableA(name, out.data(), needed);
    if (len == 0 || len >= needed) return "";
    out.resize(len);
    return out;
}

long long SteadyNowMs() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

bool IsValidAccountId(const std::string& raw) {
    if (raw.empty() || raw.size() > 64) return false;
    for (const unsigned char c : raw) {
        if (!(std::isalnum(c) || c == '_' || c == '-' || c == '.')) return false;
    }
    return true;
}

bool IsAdminWhitelistedLocked(const std::string& player_id) {
    auto it = g_whitelisted_admins.find(player_id);
    if (it == g_whitelisted_admins.end()) return false;
    if (it->second <= SteadyNowMs()) {
        g_whitelisted_admins.erase(it);
        return false;
    }
    return true;
}

bool ConsumeApprovedRespawnLocked(const std::string& player_id, const ProjectR::UE::FVector& next_pos) {
    auto it = g_approved_respawns.find(player_id);
    if (it == g_approved_respawns.end()) return false;
    if (it->second.ExpiresAtMs <= SteadyNowMs()) {
        g_approved_respawns.erase(it);
        return false;
    }
    const double dx = next_pos.X - it->second.Location.X;
    const double dy = next_pos.Y - it->second.Location.Y;
    const double dz = next_pos.Z - it->second.Location.Z;
    const bool matches = std::sqrt(dx * dx + dy * dy + dz * dz) <= 100.0;
    if (matches) g_approved_respawns.erase(it);
    return matches;
}

// Keep in sync with projectr_anticheat.toml.
const char* kLinuxWhitelist[] = {
    "winegstreamer", "wine64-preloader", "wine-preloader", "libwine", "ntdll.so",
    "dxvk", "d3d11.so", "d3d12.so", "d3d10core.so", "dxgi.so", "vkd3d-proton",
    "libvkd3d", "gamescope", "steamoverlay", "gameoverlayrenderer", "pressure-vessel",
    "libvulkan", "libgl.so", "libegl.so", "libgles", "mesa", "radv", "amdvlk",
    "mangohud", "vkbasalt", "gamemode", "esync", "fsync", "fshack", "steam-runtime",
    "sniper", "steam", "libx11", "libwayland", "libpipewire", "libpulse", "proton",
};
const char* kMacWhitelist[] = {
    "libmoltenvk", "moltenvk", "d3dmetal", "d3d12", "metal", "wine64-preloader",
    "wine-preloader", "libwine", "wine32on64", "ntdll.so", "crossover", "cxoffice",
    "gptk", "game-porting-toolkit", "rosetta", "libinotify", "libgnustep", "libobjc",
    "appkit", "foundation", "libswift", "libsystem", "dyld", "libdispatch",
    "quartzcore", "coregraphics", "coreaudio", "audiotoolbox", "opengl", "metalshader",
};
const char* kVirtualMachineWhitelist[] = {
    "vmware", "vmtools", "vmmem", "vmci", "vmhgfs", "vbox", "virtualbox", "vboxsf",
    "vboxguest", "vboxtray", "hyper-v", "hyperv", "hvservice", "vms3d", "svga3d",
    "vm3dgl", "vmdisp", "vmguest", "qemu", "qxl", "virtio", "vioscsi", "viostor",
    "netkvm", "balloon", "spice", "parallels", "prl_", "prlfs", "prl_tg", "kvm",
    "cloud_vm", "virtual machine",
};
const char* kWindowsOverlays[] = {
    "armourycrate", "armoury crate", "legionzone", "legion zone", "msi center",
    "msicenter", "dragoncenter", "gameoverlayrenderer", "steamoverlay", "steamwebhelper",
    "nahimic", "dolby", "realtek", "nvidia", "nvcontainer", "amdfendr", "amdow",
    "xboxgamebar", "gamebar", "steam overlay",
};
const char* kWindowsTrusted[] = {
    "\\windows\\system32\\", "\\windows\\syswow64\\", "\\windows\\winsxs\\",
    "\\program files\\windowsapps\\", "fortnitegame", "projectr_hook", "projectr_gs",
    "easyanticheat", "epicgames", "msvcp", "ucrtbase", "kernel32", "ntdll",
};
const char* kBlockedNames[] = {
    "cheatengine", "cheat engine", "x64dbg", "x32dbg", "processhacker", "process hacker",
    "systeminformer", "reclass", "extremeinjector", "scylla", "ida64", "ida.exe",
    "ghidra", "dnspy", "frida", "speedhack", "stormengine", "obsidian",
};

bool ContainsAny(const std::string& hay, const char* const* list, size_t count) {
    for (size_t i = 0; i < count; ++i) {
        const std::string needle = LowerCopy(list[i]);
        if (!needle.empty() && hay.find(needle) != std::string::npos) return true;
    }
    return false;
}

// ---------------------------------------------------------------------------
// SHA-256 / HMAC-SHA256 / Base64URL (self-contained, no external crypto)
// ---------------------------------------------------------------------------

const uint32_t kSha256K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
};

inline uint32_t Rotr(uint32_t x, uint32_t n) { return (x >> n) | (x << (32 - n)); }

void Sha256Block(uint32_t state[8], const uint8_t block[64]) {
    uint32_t w[64];
    for (int i = 0; i < 16; ++i) {
        w[i] = (static_cast<uint32_t>(block[i * 4]) << 24) | (static_cast<uint32_t>(block[i * 4 + 1]) << 16) |
               (static_cast<uint32_t>(block[i * 4 + 2]) << 8) | static_cast<uint32_t>(block[i * 4 + 3]);
    }
    for (int i = 16; i < 64; ++i) {
        const uint32_t s0 = Rotr(w[i - 15], 7) ^ Rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
        const uint32_t s1 = Rotr(w[i - 2], 17) ^ Rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = state[0], b = state[1], c = state[2], d = state[3];
    uint32_t e = state[4], f = state[5], g = state[6], h = state[7];
    for (int i = 0; i < 64; ++i) {
        const uint32_t S1 = Rotr(e, 6) ^ Rotr(e, 11) ^ Rotr(e, 25);
        const uint32_t ch = (e & f) ^ (~e & g);
        const uint32_t t1 = h + S1 + ch + kSha256K[i] + w[i];
        const uint32_t S0 = Rotr(a, 2) ^ Rotr(a, 13) ^ Rotr(a, 22);
        const uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        const uint32_t t2 = S0 + maj;
        h = g; g = f; f = e; e = d + t1;
        d = c; c = b; b = a; a = t1 + t2;
    }
    state[0] += a; state[1] += b; state[2] += c; state[3] += d;
    state[4] += e; state[5] += f; state[6] += g; state[7] += h;
}

std::array<uint8_t, 32> Sha256Raw(const std::string& data) {
    uint32_t state[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                         0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    size_t offset = 0;
    while (offset + 64 <= data.size()) {
        Sha256Block(state, reinterpret_cast<const uint8_t*>(data.data() + offset));
        offset += 64;
    }
    uint8_t tail[128]{};
    const size_t rem = data.size() - offset;
    if (rem > 0) std::memcpy(tail, data.data() + offset, rem);
    tail[rem] = 0x80;
    const size_t padded_len = (rem + 1 + 8 <= 64) ? 64 : 128;
    const uint64_t bit_len = static_cast<uint64_t>(data.size()) * 8ULL;
    for (int i = 0; i < 8; ++i) {
        tail[padded_len - 1 - i] = static_cast<uint8_t>((bit_len >> (i * 8)) & 0xFF);
    }
    Sha256Block(state, tail);
    if (padded_len == 128) Sha256Block(state, tail + 64);
    std::array<uint8_t, 32> out{};
    for (int i = 0; i < 8; ++i) {
        out[i * 4] = static_cast<uint8_t>((state[i] >> 24) & 0xFF);
        out[i * 4 + 1] = static_cast<uint8_t>((state[i] >> 16) & 0xFF);
        out[i * 4 + 2] = static_cast<uint8_t>((state[i] >> 8) & 0xFF);
        out[i * 4 + 3] = static_cast<uint8_t>(state[i] & 0xFF);
    }
    return out;
}

std::string HexEncode(const uint8_t* data, size_t len) {
    static const char* kHex = "0123456789abcdef";
    std::string out;
    out.resize(len * 2);
    for (size_t i = 0; i < len; ++i) {
        out[i * 2] = kHex[(data[i] >> 4) & 0x0F];
        out[i * 2 + 1] = kHex[data[i] & 0x0F];
    }
    return out;
}

bool ConstantTimeEquals(const std::string& a, const std::string& b) {
    if (a.size() != b.size()) return false;
    unsigned char diff = 0;
    for (size_t i = 0; i < a.size(); ++i) diff |= static_cast<unsigned char>(a[i] ^ b[i]);
    return diff == 0;
}

const char* kB64UrlAlphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

std::string B64UrlEncodeBytes(const uint8_t* data, size_t len) {
    std::string out;
    out.reserve((len + 2) / 3 * 4);
    for (size_t i = 0; i < len; i += 3) {
        uint32_t v = static_cast<uint32_t>(data[i]) << 16;
        if (i + 1 < len) v |= static_cast<uint32_t>(data[i + 1]) << 8;
        if (i + 2 < len) v |= static_cast<uint32_t>(data[i + 2]);
        out.push_back(kB64UrlAlphabet[(v >> 18) & 63]);
        out.push_back(kB64UrlAlphabet[(v >> 12) & 63]);
        if (i + 1 < len) out.push_back(kB64UrlAlphabet[(v >> 6) & 63]);
        if (i + 2 < len) out.push_back(kB64UrlAlphabet[v & 63]);
    }
    return out;
}

int B64UrlValue(char c) {
    if (c >= 'A' && c <= 'Z') return c - 'A';
    if (c >= 'a' && c <= 'z') return c - 'a' + 26;
    if (c >= '0' && c <= '9') return c - '0' + 52;
    if (c == '-' || c == '+') return 62;
    if (c == '_' || c == '/') return 63;
    return -1;
}

std::string B64UrlDecodeBytes(const std::string& in, bool* ok) {
    if (ok) *ok = true;
    std::string out;
    uint32_t buffer = 0;
    int bits = 0;
    for (char c : in) {
        if (c == '=') break;
        const int v = B64UrlValue(c);
        if (v < 0) {
            if (ok) *ok = false;
            return "";
        }
        buffer = (buffer << 6) | static_cast<uint32_t>(v);
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out.push_back(static_cast<char>((buffer >> bits) & 0xFF));
        }
    }
    return out;
}

// Extract a JSON string value for a simple key: "key":"value"
std::string JsonFieldString(const std::string& json, const std::string& key) {
    const std::string pattern = "\"" + key + "\":\"";
    const size_t start = json.find(pattern);
    if (start == std::string::npos) return "";
    size_t pos = start + pattern.size();
    std::string out;
    while (pos < json.size() && json[pos] != '"') {
        if (json[pos] == '\\' && pos + 1 < json.size()) {
            ++pos;
            out.push_back(json[pos]);
        } else {
            out.push_back(json[pos]);
        }
        ++pos;
    }
    return out;
}

long long JsonFieldInt(const std::string& json, const std::string& key, long long fallback = 0) {
    const std::string pattern = "\"" + key + "\":";
    const size_t start = json.find(pattern);
    if (start == std::string::npos) return fallback;
    return std::atoll(json.c_str() + start + pattern.size());
}

struct ScoreState {
    int Score = 0;
    long long UpdatedMs = 0;
    std::string Platform = "other";
    std::string Action = "allow";
    std::vector<std::string> Flags;
    std::string LastVerdictJson = "{}";
};

std::mutex g_state_mtx;
std::unordered_map<std::string, ScoreState> g_scores;
std::unordered_map<std::string, ClientPlatform> g_client_platforms;
// No hardcoded token secret. Set PROJECTR_SHIELD_SECRET in the environment or
// via SetTokenSecret (the orchestrator passes it to managed game servers).
std::string g_token_secret;

int ScoreOf(const std::vector<std::string>& flags) {
    static const std::unordered_map<std::string, int> kWeights = {
        {"blocked_module", 200}, {"untrusted_module", 30}, {"unknown_overlay_module", 18},
        {"movement_speed_light", 40}, {"movement_speed", 60}, {"teleport", 85},
        {"vertical_launch", 40}, {"world_bounds", 70}, {"time_desync", 45},
        {"fire_rate", 45}, {"damage_cap", 60}, {"elimination_rate", 50}, {"headshot_ratio", 35},
        {"packet_flood", 55}, {"bandwidth_flood", 40}, {"inventory_mutation", 40},
        {"build_rate", 45}, {"edit_rate", 35}, {"inventory_desync", 60},
        {"inventory_desync_repeat", 40}, {"invalid_session_token", 0},
    };
    int total = 0;
    for (const auto& f : flags) {
        auto it = kWeights.find(f);
        total += it == kWeights.end() ? 20 : it->second;
    }
    return total;
}

std::string JsonEscape(const std::string& raw) {
    std::ostringstream os;
    for (const unsigned char c : raw) {
        switch (c) {
            case '"': os << "\\\""; break;
            case '\\': os << "\\\\"; break;
            case '\b': os << "\\b"; break;
            case '\f': os << "\\f"; break;
            case '\n': os << "\\n"; break;
            case '\r': os << "\\r"; break;
            case '\t': os << "\\t"; break;
            default:
                if (c < 0x20) {
                    static const char* kHex = "0123456789abcdef";
                    os << "\\u00" << kHex[(c >> 4) & 0xF] << kHex[c & 0xF];
                } else {
                    os << static_cast<char>(c);
                }
        }
    }
    return os.str();
}

std::string IdsJson(const std::vector<std::string>& items) {
    std::ostringstream os;
    os << "[";
    for (size_t i = 0; i < items.size(); ++i) {
        if (i) os << ",";
        os << "\"" << JsonEscape(items[i]) << "\"";
    }
    os << "]";
    return os.str();
}

} // namespace

// ---------------------------------------------------------------------------
// Platform detection + translation layer whitelist
// ---------------------------------------------------------------------------

ClientPlatform ServerShield::DetectPlatform(const std::string& hint_or_ua) {
    const std::string raw = LowerCopy(hint_or_ua);
    auto exact = [&](const char* id) { return raw == id; };
    if (exact("windows") || exact("windows_pc") || exact("win64") || exact("pc") || exact("windows_desktop")) return ClientPlatform::WindowsPc;
    if (exact("windows_handheld") || exact("handheld_windows") || exact("handheld") || exact("rog_ally") || exact("legion_go") || exact("msi_claw")) return ClientPlatform::WindowsHandheld;
    if (exact("linux") || exact("linux_steam_deck") || exact("steam_deck") || exact("steamdeck") || exact("proton") || exact("wine")) return ClientPlatform::LinuxSteamDeck;
    if (exact("macos") || exact("mac_apple_silicon") || exact("mac_apple") || exact("mac") || exact("apple_silicon") || exact("crossover") || exact("gptk")) return ClientPlatform::MacAppleSilicon;
    if (exact("virtual_machine") || exact("vm") || exact("vmware") || exact("virtualbox") || exact("vbox") || exact("hyper-v") || exact("hyperv") || exact("qemu") || exact("kvm") || exact("proxmox") || exact("parallels") || exact("cloud_vm")) return ClientPlatform::VirtualMachine;
    if (exact("xbox_one") || exact("xboxone") || exact("xbox") || exact("durango")) return ClientPlatform::XboxOne;
    if (exact("xbox_series") || exact("xboxseries") || exact("scarlett") || exact("xbox_dev_mode")) return ClientPlatform::XboxSeries;
    if (exact("ps4") || exact("orbis") || exact("ps4_jailbroken")) return ClientPlatform::Ps4;
    if (exact("ps5") || exact("prospero") || exact("ps5_jailbroken")) return ClientPlatform::Ps5;
    if (exact("ios") || exact("ios_ipa") || exact("ios_s3") || exact("ios_ch1_s3") || exact("ios_chapter1_s3") || exact("iphone") || exact("ipad")) return ClientPlatform::Ios;
    if (exact("android") || exact("android_apk") || exact("apk")) return ClientPlatform::Android;

    auto has = [&](const char* needle) { return raw.find(needle) != std::string::npos; };
    if (has("prospero") || has("playstation 5") || has("playstation5") || has("ps5")) return ClientPlatform::Ps5;
    if (has("orbis") || has("playstation 4") || has("playstation4") || has("ps4")) return ClientPlatform::Ps4;
    if (has("xbox series") || has("xboxseries") || has("scarlett")) return ClientPlatform::XboxSeries;
    if (has("xbox one") || has("xboxone") || has("durango") || has("xbox") || has("uwp") || has("gdk")) return ClientPlatform::XboxOne;
    if (has("playstation") || has("libhttp")) return ClientPlatform::Ps4;
    if (has("iphone") || has("ipad") || has("ipod") || has("ios/") || has("cpu os")) return ClientPlatform::Ios;
    if (has("android")) return ClientPlatform::Android;
    if (has("crossover") || has("cxoffice") || has("gptk") || has("rosetta") || has("macintosh") || has("mac os") || has("macos")) return ClientPlatform::MacAppleSilicon;
    if (has("steam deck") || has("steamdeck") || has("steamos") || has("linux") || has("x11") || has("wine") || has("proton")) return ClientPlatform::LinuxSteamDeck;
    if (has("rog ally") || has("legion go") || has("msi claw") || has("handheld")) return ClientPlatform::WindowsHandheld;
    if (has("windows") || has("win64") || has("win32")) return ClientPlatform::WindowsPc;
    return ClientPlatform::Other;
}

std::string ServerShield::PlatformId(ClientPlatform p) {
    switch (p) {
        case ClientPlatform::WindowsPc: return "windows_pc";
        case ClientPlatform::WindowsHandheld: return "windows_handheld";
        case ClientPlatform::LinuxSteamDeck: return "linux_steam_deck";
        case ClientPlatform::MacAppleSilicon: return "mac_apple_silicon";
        case ClientPlatform::VirtualMachine: return "virtual_machine";
        case ClientPlatform::XboxOne: return "xbox_one";
        case ClientPlatform::XboxSeries: return "xbox_series";
        case ClientPlatform::Ps4: return "ps4";
        case ClientPlatform::Ps5: return "ps5";
        case ClientPlatform::Ios: return "ios";
        case ClientPlatform::Android: return "android";
        case ClientPlatform::Other:
        default: return "other";
    }
}

bool ServerShield::IsConsolePlatform(ClientPlatform p) {
    return p == ClientPlatform::XboxOne || p == ClientPlatform::XboxSeries ||
           p == ClientPlatform::Ps4 || p == ClientPlatform::Ps5;
}

bool ServerShield::IsMobilePlatform(ClientPlatform p) {
    return p == ClientPlatform::Ios || p == ClientPlatform::Android;
}

bool ServerShield::UsesHeartbeatMode(ClientPlatform p) {
    return IsConsolePlatform(p) || IsMobilePlatform(p);
}

bool ServerShield::IsTranslationPlatform(ClientPlatform p) {
    return p == ClientPlatform::LinuxSteamDeck || p == ClientPlatform::MacAppleSilicon ||
           p == ClientPlatform::VirtualMachine;
}

bool ServerShield::IsTranslationLayerWhitelisted(ClientPlatform p, const std::string& module_name_or_path) {
    const std::string hay = LowerCopy(module_name_or_path);
    switch (p) {
        case ClientPlatform::LinuxSteamDeck:
            return ContainsAny(hay, kLinuxWhitelist, sizeof(kLinuxWhitelist) / sizeof(kLinuxWhitelist[0]));
        case ClientPlatform::MacAppleSilicon:
            return ContainsAny(hay, kMacWhitelist, sizeof(kMacWhitelist) / sizeof(kMacWhitelist[0]));
        case ClientPlatform::VirtualMachine:
            return ContainsAny(hay, kVirtualMachineWhitelist, sizeof(kVirtualMachineWhitelist) / sizeof(kVirtualMachineWhitelist[0]));
        case ClientPlatform::WindowsPc:
        case ClientPlatform::WindowsHandheld:
            return ContainsAny(hay, kWindowsOverlays, sizeof(kWindowsOverlays) / sizeof(kWindowsOverlays[0]));
        default:
            return false;
    }
}

NormalizedDt ServerShield::NormalizeFrameTimes(const std::vector<double>& samples, bool translation_layer) {
    NormalizedDt out;
    std::vector<double> clean;
    clean.reserve(samples.size());
    for (double s : samples) {
        if (std::isfinite(s) && s > 0.0) clean.push_back(s);
    }
    if (clean.empty()) return out;
    std::vector<double> sorted = clean;
    std::sort(sorted.begin(), sorted.end());
    const double median = sorted[sorted.size() / 2];
    const double cap = std::max(16.0, translation_layer ? (median * 5.0 + 60.0) : (median * 3.0 + 25.0));
    double raw_total = 0.0;
    double clamped = 0.0;
    int spikes = 0;
    for (double s : clean) {
        raw_total += s;
        if (s > cap) ++spikes;
        clamped += std::min(s, cap);
    }
    out.MedianMs = median;
    out.RawTotalMs = raw_total;
    out.NormalizedTotalMs = clamped;
    out.SpikeCount = spikes;
    out.Samples = static_cast<int>(clean.size());
    return out;
}

void ServerShield::SetClientPlatform(const std::string& player_id, const std::string& platform) {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    g_client_platforms[player_id] = DetectPlatform(platform);
}

ClientPlatform ServerShield::ClientPlatformOf(const std::string& player_id) const {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    auto it = g_client_platforms.find(player_id);
    return it == g_client_platforms.end() ? ClientPlatform::WindowsPc : it->second;
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

std::string ServerShield::Sha256Hex(const std::string& data) {
    const auto digest = Sha256Raw(data);
    return HexEncode(digest.data(), digest.size());
}

std::string ServerShield::HmacSha256Hex(const std::string& key, const std::string& data) {
    std::string k = key.size() > 64 ? std::string(reinterpret_cast<const char*>(Sha256Raw(key).data()), 32) : key;
    k.resize(64, '\0');
    std::string inner(64, '\0');
    std::string outer(64, '\0');
    for (int i = 0; i < 64; ++i) {
        inner[i] = static_cast<char>(static_cast<unsigned char>(k[i]) ^ 0x36);
        outer[i] = static_cast<char>(static_cast<unsigned char>(k[i]) ^ 0x5c);
    }
    const auto inner_digest = Sha256Raw(inner + data);
    const std::string outer_input = outer + std::string(reinterpret_cast<const char*>(inner_digest.data()), 32);
    const auto digest = Sha256Raw(outer_input);
    return HexEncode(digest.data(), digest.size());
}

std::string ServerShield::Base64UrlEncode(const std::string& data) {
    return B64UrlEncodeBytes(reinterpret_cast<const uint8_t*>(data.data()), data.size());
}

std::string ServerShield::Base64UrlDecode(const std::string& data, bool* ok) {
    return B64UrlDecodeBytes(data, ok);
}

void ServerShield::SetTokenSecret(const std::string& secret) {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    if (!secret.empty()) g_token_secret = secret;
}

std::string ServerShield::TokenSecret() const {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    if (!g_token_secret.empty()) return g_token_secret;
    const std::string env_secret = GetEnvString("PROJECTR_SHIELD_SECRET");
    if (!env_secret.empty()) {
        g_token_secret = env_secret;
        return g_token_secret;
    }
    return "";
}

std::string ServerShield::IssueSessionToken(const std::string& account, const std::string& platform,
                                            long long now_unix, long long ttl_seconds) const {
    const std::string secret = TokenSecret();
    if (secret.empty()) return ""; // Fail closed: never sign with an empty key.
    if (!IsValidAccountId(account)) return "";
    const ClientPlatform p = DetectPlatform(platform);
    const long long exp = now_unix + (ttl_seconds > 0 ? ttl_seconds : 300);
    std::ostringstream claims;
    claims << "{\"v\":1,\"a\":\"" << JsonEscape(account) << "\",\"p\":\"" << PlatformId(p) << "\",\"i\":" << now_unix
           << ",\"e\":" << exp << ",\"n\":\"" << Sha256Hex(account + ":" + std::to_string(now_unix)).substr(0, 16)
           << "\",\"m\":\"" << (UsesHeartbeatMode(p) ? "console" : "pc") << "\"}";
    const std::string payload = Base64UrlEncode(claims.str());
    return payload + "." + HmacSha256Hex(secret, payload);
}

bool ServerShield::VerifySessionToken(const std::string& token, const std::string& account,
                                      ClientPlatform platform, long long now_unix,
                                      std::string* out_reason) const {
    auto fail = [&](const std::string& why) {
        if (out_reason) *out_reason = why;
        return false;
    };
    const std::string secret = TokenSecret();
    if (secret.empty()) return fail("Session token secret is not configured.");
    if (!IsValidAccountId(account)) return fail("Invalid account id.");
    const size_t dot = token.find('.');
    if (dot == std::string::npos) return fail("Malformed session token.");
    const std::string payload_b64 = token.substr(0, dot);
    const std::string sig_hex = token.substr(dot + 1);
    const std::string expected = HmacSha256Hex(secret, payload_b64);
    if (!ConstantTimeEquals(sig_hex, expected)) return fail("Session token signature mismatch.");
    bool ok = false;
    const std::string payload = Base64UrlDecode(payload_b64, &ok);
    if (!ok) return fail("Malformed token payload.");
    const long long version = JsonFieldInt(payload, "v", 0);
    if (version != 1) return fail("Unsupported token version.");
    const long long exp = JsonFieldInt(payload, "e", 0);
    if (exp <= now_unix) return fail("Session token expired.");
    const std::string token_account = JsonFieldString(payload, "a");
    if (LowerCopy(token_account) != LowerCopy(account)) return fail("Session token belongs to another account.");
    const std::string token_platform = JsonFieldString(payload, "p");
    if (token_platform != PlatformId(platform)) return fail("Session token platform mismatch.");
    if (UsesHeartbeatMode(platform) && JsonFieldString(payload, "m") != "console") {
        return fail("Consoles and mobile clients need a heartbeat-mode token.");
    }
    if (out_reason) out_reason->clear();
    return true;
}

// ---------------------------------------------------------------------------
// Existing server-side movement + fire-rate validation (platform aware)
// ---------------------------------------------------------------------------

ServerShield& ServerShield::Instance() {
    static ServerShield inst;
    return inst;
}

bool ServerShield::VerifyAdminSecret(const std::string& secret) const {
    const std::string expected_secret = GetEnvString("PROJECTR_ADMIN_TOKEN");
    return !secret.empty() && !expected_secret.empty() && ConstantTimeEquals(secret, expected_secret);
}

bool ServerShield::AuthorizeAdminSecret(const std::string& player_id, const std::string& secret) {
    if (!IsValidAccountId(player_id) || !VerifyAdminSecret(secret)) return false;
    std::lock_guard<std::mutex> lock(g_admin_mtx);
    g_whitelisted_admins[player_id] = SteadyNowMs() + kAdminAuthTtlMs;
    return true;
}

void ServerShield::RevokeAdmin(const std::string& player_id) {
    std::lock_guard<std::mutex> lock(g_admin_mtx);
    g_whitelisted_admins.erase(player_id);
}

bool ServerShield::ValidatePlayerMovement(const std::string& player_id,
                                          const ProjectR::UE::FVector& prev_pos,
                                          const ProjectR::UE::FVector& next_pos,
                                          double delta_seconds) {
    {
        std::lock_guard<std::mutex> lock(g_admin_mtx);
        if (IsAdminWhitelistedLocked(player_id)) return true;
    }
    if (!std::isfinite(delta_seconds) || delta_seconds <= 0.0001) return true;
    const bool prev_finite = std::isfinite(prev_pos.X) && std::isfinite(prev_pos.Y) && std::isfinite(prev_pos.Z);
    const bool next_finite = std::isfinite(next_pos.X) && std::isfinite(next_pos.Y) && std::isfinite(next_pos.Z);
    if (!prev_finite || !next_finite || std::abs(next_pos.X) > 400000.0 || std::abs(next_pos.Y) > 400000.0 ||
        std::abs(next_pos.Z) > 200000.0) {
        g_violations.fetch_add(1);
        return false;
    }
    const double dx = next_pos.X - prev_pos.X;
    const double dy = next_pos.Y - prev_pos.Y;
    const double dz = next_pos.Z - prev_pos.Z;
    const double dist = std::sqrt(dx * dx + dy * dy + dz * dz);
    if (!std::isfinite(dist)) {
        g_violations.fetch_add(1);
        return false;
    }
    // A single-step teleport beyond 20,000 units is never normal movement.
    // Only an explicit, one-shot server respawn approval can authorize it.
    if (dist > 20000.0) {
        {
            std::lock_guard<std::mutex> lock(g_admin_mtx);
            if (ConsumeApprovedRespawnLocked(player_id, next_pos)) return true;
        }
        g_violations.fetch_add(1);
        return false;
    }
    double limit = kMaxValidSpeedUnitsPerSec;
    const ClientPlatform platform = ClientPlatformOf(player_id);
    if (IsTranslationPlatform(platform)) {
        // Wine/Proton and CrossOver/GPTK/Rosetta frame spikes: relax the
        // single-step check instead of flagging a false speedhack.
        limit *= 1.25;
    }
    const double speed = dist / delta_seconds;
    if (!std::isfinite(speed) || speed > limit) {
        {
            std::lock_guard<std::mutex> lock(g_admin_mtx);
            if (ConsumeApprovedRespawnLocked(player_id, next_pos)) return true;
        }
        g_violations.fetch_add(1);
        return false;
    }
    return true;
}

void ServerShield::ApproveRespawn(const std::string& player_id, const ProjectR::UE::FVector& location) {
    if (player_id.empty()) return;
    if (!std::isfinite(location.X) || !std::isfinite(location.Y) || !std::isfinite(location.Z)) return;
    if (std::abs(location.X) > 400000.0 || std::abs(location.Y) > 400000.0 || std::abs(location.Z) > 200000.0) return;
    std::lock_guard<std::mutex> lock(g_admin_mtx);
    g_approved_respawns[player_id] = PendingRespawn{location, SteadyNowMs() + 5000};
}

bool ServerShield::ValidateFireRate(const std::string& player_id,
                                    double seconds_since_last_shot,
                                    double min_weapon_interval) {
    {
        std::lock_guard<std::mutex> lock(g_admin_mtx);
        if (IsAdminWhitelistedLocked(player_id)) return true;
    }
    if (seconds_since_last_shot < 0.0 || min_weapon_interval <= 0.0) return true;
    if (seconds_since_last_shot + 1e-6 < min_weapon_interval * 0.6) {
        g_violations.fetch_add(1);
        return false;
    }
    return true;
}

uint64_t ServerShield::BlockedViolations() const {
    return g_violations.load();
}

// ---------------------------------------------------------------------------
// Heartbeat evaluation (Console Heartbeat Mode + desktop module checks)
// ---------------------------------------------------------------------------

HeartbeatVerdict ServerShield::EvaluateHeartbeat(const HeartbeatInput& input, long long now_unix_ms) {
    HeartbeatVerdict v;
    const ClientPlatform platform = DetectPlatform(input.Platform);
    const std::string platform_id = PlatformId(platform);
    const bool console = UsesHeartbeatMode(platform);
    const bool translation = IsTranslationPlatform(platform);
    v.PlatformId = platform_id;
    v.Mode = console ? "console" : "pc";

    const NormalizedDt dt = NormalizeFrameTimes(input.FrameSamplesMs, translation);
    v.NormalizedDtMs = dt.NormalizedTotalMs;
    v.SpikeCount = dt.SpikeCount;

    // Automatic anti-cheat can be disabled by config/env. This never depends on
    // platform or hardware, and manual moderation bans stay separate.
    const std::string enabled_env = LowerCopy(GetEnvString("PROJECTR_ANTICHEAT_ENABLED"));
    const bool auto_enabled = enabled_env.empty() || (enabled_env != "0" && enabled_env != "false" && enabled_env != "off" && enabled_env != "no");
    if (!auto_enabled) {
        v.Allowed = true;
        v.Action = "allow";
        v.TokenOk = true;
        v.Message = "Automatic anti-cheat is disabled.";
        return v;
    }

    // 1. Signed session token is required on every platform (fail closed).
    if (input.SessionToken.empty()) {
        v.TokenOk = false;
        v.Flags.push_back("invalid_session_token");
    } else {
        std::string reason;
        v.TokenOk = VerifySessionToken(input.SessionToken, input.AccountId, platform, now_unix_ms / 1000, &reason);
        if (!v.TokenOk) v.Flags.push_back("invalid_session_token");
    }

    // 2. Module inspection runs on every platform. Only names in
    //    kBlockedNames can flag. Unknown OS, hardware, handheld, translation
    //    layer and virtual-machine modules are never flagged or scored.
    for (const ModuleEntry& m : input.Modules) {
        const std::string hay = LowerCopy(m.Name + " " + m.Path);
        if (ContainsAny(hay, kBlockedNames, sizeof(kBlockedNames) / sizeof(kBlockedNames[0]))) {
            v.FlaggedModules.push_back(m.Name);
            v.Flags.push_back("blocked_module");
            continue;
        }
        const bool platform_layer =
            ContainsAny(hay, kLinuxWhitelist, sizeof(kLinuxWhitelist) / sizeof(kLinuxWhitelist[0])) ||
            ContainsAny(hay, kMacWhitelist, sizeof(kMacWhitelist) / sizeof(kMacWhitelist[0])) ||
            ContainsAny(hay, kVirtualMachineWhitelist, sizeof(kVirtualMachineWhitelist) / sizeof(kVirtualMachineWhitelist[0])) ||
            ContainsAny(hay, kWindowsOverlays, sizeof(kWindowsOverlays) / sizeof(kWindowsOverlays[0])) ||
            ContainsAny(hay, kWindowsTrusted, sizeof(kWindowsTrusted) / sizeof(kWindowsTrusted[0]));
        if (platform_layer) v.Exemptions.push_back(m.Name);
    }

    // 3. Movement physics.
    if (input.HasMovement) {
        bool safe_flag = false;
        double mult = 1.0;
        for (const std::string& raw_flag : input.MovementFlags) {
            const std::string f = LowerCopy(raw_flag);
            if (f == "spectating" || f == "teleporting" || f == "rebooting" || f == "rift" || f == "respawn" || f == "loading") safe_flag = true;
            if (f == "vehicle") mult = std::max(mult, 3.5);
            if (f == "skydiving") mult = std::max(mult, 3.0);
            if (f == "grappling") mult = std::max(mult, 1.6);
            if (f == "zipline" || f == "grindrail") mult = std::max(mult, 2.2);
            if (f == "launched") mult = std::max(mult, 2.0);
        }
        const double ax = input.Position.X, ay = input.Position.Y, az = input.Position.Z;
        const bool next_finite = std::isfinite(ax) && std::isfinite(ay) && std::isfinite(az);
        const bool next_out_of_bounds = !next_finite || std::abs(ax) > 600000.0 || std::abs(ay) > 600000.0 || std::abs(az) > 600000.0;
        if (next_out_of_bounds) {
            v.Flags.push_back("world_bounds");
        }
        if (!safe_flag && input.HasPrevPosition) {
            const ProjectR::UE::FVector& prev = input.PrevPosition;
            const bool prev_finite = std::isfinite(prev.X) && std::isfinite(prev.Y) && std::isfinite(prev.Z);
            const double raw_dt = input.MoveDtSeconds;
            const double dt_s = (std::isfinite(raw_dt) && raw_dt > 0.02) ? raw_dt : 0.02;
            if (!prev_finite || !next_finite) {
                // NaN/Inf coordinates must never slip past the speed checks.
                if (!next_out_of_bounds) v.Flags.push_back("world_bounds");
            } else {
                const double dx = input.Position.X - prev.X;
                const double dy = input.Position.Y - prev.Y;
                const double dz = input.Position.Z - prev.Z;
                const double dist = std::sqrt(dx * dx + dy * dy + dz * dz);
                const double vertical = std::abs(dz);
                double speed_limit = kMaxValidSpeedUnitsPerSec * mult;
                double spike_allowance = 0.0;
                if (translation) {
                    speed_limit *= 1.08;
                    const double extra_s = std::max(0.0, (dt.RawTotalMs - dt.NormalizedTotalMs) / 1000.0);
                    spike_allowance = extra_s * speed_limit * 1.5;
                } else if (dt.Samples >= 8 && dt.MedianMs > 0.0 && dt.SpikeCount == 0) {
                    if (dt.RawTotalMs > dt_s * 1000.0 * 1.45 + 250.0) v.Flags.push_back("time_desync");
                }
                const double allowed = speed_limit * dt_s + kSlackUnits + spike_allowance;
                if (std::isfinite(dist) && dist > allowed && dist > 1.0) {
                    const double ratio = dist / std::max(allowed, 1.0);
                    const bool spike_covered = dist <= speed_limit * dt_s + spike_allowance * 2.0 + kSlackUnits * 2.0;
                    if (!(translation && spike_covered)) {
                        if (dist > kTeleportDistance) v.Flags.push_back("teleport");
                        else v.Flags.push_back(ratio > 2.0 ? "movement_speed" : "movement_speed_light");
                    }
                }
                const bool vertical_exempt = [&]() {
                    for (const std::string& raw_flag : input.MovementFlags) {
                        const std::string f = LowerCopy(raw_flag);
                        if (f == "launched" || f == "skydiving" || f == "grappling" || f == "vehicle") return true;
                    }
                    return false;
                }();
                if (!vertical_exempt && vertical > kMaxVerticalSpeed * mult * dt_s + kSlackUnits + spike_allowance && vertical > 1.0) {
                    v.Flags.push_back("vertical_launch");
                }
            }
        }
    }

    // 4. Combat traces.
    if (input.ShotsFired >= 4 && input.MinShotIntervalMs > 0.0 && input.MinShotIntervalMs < 33.0) v.Flags.push_back("fire_rate");
    if (input.MaxDamageHit > 600.0) v.Flags.push_back("damage_cap");
    if (input.EliminationsLastMinute > 30) v.Flags.push_back("elimination_rate");
    if (input.Hits >= 20 && input.Hits > 0 && (static_cast<double>(input.Headshots) / input.Hits) > 0.95) v.Flags.push_back("headshot_ratio");

    // 5. Network rates.
    const double console_mult = console ? 1.15 : 1.0;
    if (input.PacketsSentPerSecond > static_cast<uint32_t>(std::lround(260.0 * console_mult))) v.Flags.push_back("packet_flood");
    if (input.BytesSentPerSecond > static_cast<uint64_t>(std::lround(180000.0 * console_mult))) v.Flags.push_back("bandwidth_flood");

    // 6. Inventory / build limits.
    if (input.InventoryMutationsLastMinute > 30) v.Flags.push_back("inventory_mutation");
    if (input.BuildsLastSecond > 14) v.Flags.push_back("build_rate");
    if (input.EditsLastSecond > 12) v.Flags.push_back("edit_rate");
    if (input.InventoryHashMismatch) v.Flags.push_back("inventory_desync");
    if (input.DesyncCount > 3) v.Flags.push_back("inventory_desync_repeat");

    // 7. Score, decay, action.
    v.Delta = ScoreOf(v.Flags);
    ScoreState state;
    {
        std::lock_guard<std::mutex> lock(g_state_mtx);
        auto it = g_scores.find(input.AccountId);
        if (it != g_scores.end()) state = it->second;
        if (state.UpdatedMs > 0 && now_unix_ms > state.UpdatedMs) {
            const double minutes = static_cast<double>(now_unix_ms - state.UpdatedMs) / 60000.0;
            state.Score = std::max(0, state.Score - static_cast<int>(std::floor(minutes * kDecayPerMinute)));
        }
        state.Score = std::max(0, std::min(kMaxScore, state.Score + v.Delta));
        state.UpdatedMs = now_unix_ms;
        state.Platform = platform_id;
        state.Flags = v.Flags;
        if (!v.TokenOk) {
            v.Allowed = false;
            v.Action = "reject";
            v.Message = "Session token rejected.";
        } else if (state.Score >= kBanThreshold) {
            v.Allowed = false;
            v.Action = "ban";
            v.Message = "Suspicion score reached the ban threshold.";
        } else if (state.Score >= kKickThreshold) {
            v.Allowed = false;
            v.Action = "kick";
            v.Message = "Suspicion score reached the kick threshold.";
        } else {
            v.Allowed = true;
            v.Action = "allow";
            v.Message = console ? "Console heartbeat check passed." : "Heartbeat accepted.";
        }
        state.Action = v.Action;
        v.Suspicion = state.Score;
        std::ostringstream json;
        json << "{\"allowed\":" << (v.Allowed ? "true" : "false") << ",\"action\":\"" << JsonEscape(v.Action)
             << "\",\"suspicion\":" << v.Suspicion << ",\"delta\":" << v.Delta << ",\"flags\":" << IdsJson(v.Flags)
             << ",\"exemptions\":" << IdsJson(v.Exemptions) << ",\"mode\":\"" << JsonEscape(v.Mode) << "\",\"platform\":\""
             << JsonEscape(platform_id) << "\",\"normalizedDtMs\":" << v.NormalizedDtMs << ",\"spikeCount\":" << v.SpikeCount
             << ",\"tokenOk\":" << (v.TokenOk ? "true" : "false") << "}";
        state.LastVerdictJson = json.str();
        g_scores[input.AccountId] = state;
    }
    return v;
}

std::string ServerShield::ScoresJson() const {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    std::ostringstream os;
    os << "[";
    bool first = true;
    for (const auto& kv : g_scores) {
        if (!first) os << ",";
        first = false;
        os << "{\"accountId\":\"" << JsonEscape(kv.first) << "\",\"platform\":\"" << JsonEscape(kv.second.Platform)
           << "\",\"score\":" << kv.second.Score << ",\"action\":\"" << JsonEscape(kv.second.Action)
           << "\",\"lastFlags\":" << IdsJson(kv.second.Flags) << "}";
    }
    os << "]";
    return os.str();
}

std::string ServerShield::LastVerdictJson(const std::string& account) const {
    std::lock_guard<std::mutex> lock(g_state_mtx);
    auto it = g_scores.find(account);
    return it == g_scores.end() ? "{}" : it->second.LastVerdictJson;
}

void ServerShield::ResetForTests() {
    {
        std::lock_guard<std::mutex> lock(g_state_mtx);
        g_scores.clear();
        g_client_platforms.clear();
        g_token_secret.clear();
    }
    {
        std::lock_guard<std::mutex> lock(g_admin_mtx);
        g_whitelisted_admins.clear();
        g_approved_respawns.clear();
    }
    g_violations.store(0);
}

} // namespace ProjectR::Server
