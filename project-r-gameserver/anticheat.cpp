#include "ue5_reflection.hpp"
#include <atomic>
#include <cmath>
#include <mutex>
#include <unordered_set>

namespace ProjectR::Server {

namespace {
constexpr double kMaxValidSpeedUnitsPerSec = 2400.0; // Accounts for sprinting, shockwaves, and vehicles
std::atomic<uint64_t> g_violations{0};
std::mutex g_admin_mtx;
std::unordered_set<std::string> g_whitelisted_admins;
} // namespace

ServerShield& ServerShield::Instance() {
    static ServerShield inst;
    return inst;
}

bool ConstantTimeEquals(const std::string& a, const std::string& b) {
    const size_t max_len = a.size() > b.size() ? a.size() : b.size();
    unsigned char diff = static_cast<unsigned char>(a.size() ^ b.size());
    for (size_t i = 0; i < max_len; ++i) {
        const unsigned char ca = i < a.size() ? static_cast<unsigned char>(a[i]) : 0;
        const unsigned char cb = i < b.size() ? static_cast<unsigned char>(b[i]) : 0;
        diff |= static_cast<unsigned char>(ca ^ cb);
    }
    return diff == 0 && !a.empty();
}

std::string ReadAdminSecretEnv() {
    char buf[512] = {};
    const DWORD len = GetEnvironmentVariableA("PROJECTR_ADMIN_SECRET", buf, static_cast<DWORD>(sizeof(buf)));
    if (len == 0 || len >= sizeof(buf)) {
        return {};
    }
    return std::string(buf, len);
}

bool ServerShield::AuthorizeAdminSecret(const std::string& secret) {
    const std::string expected = ReadAdminSecretEnv();
    if (expected.empty() || !ConstantTimeEquals(secret, expected)) {
        return false;
    }
    std::lock_guard<std::mutex> lock(g_admin_mtx);
    g_whitelisted_admins.insert("ProjectR_OfflineUser");
    return true;
}

bool ServerShield::ValidatePlayerMovement(const std::string& player_id,
                                          const ProjectR::UE5::FVector& prev_pos,
                                          const ProjectR::UE5::FVector& next_pos,
                                          double delta_seconds) {
    {
        std::lock_guard<std::mutex> lock(g_admin_mtx);
        if (g_whitelisted_admins.contains(player_id)) {
            return true;
        }
    }

    if (delta_seconds <= 0.0001) return true;
    const double dx = next_pos.X - prev_pos.X;
    const double dy = next_pos.Y - prev_pos.Y;
    const double dz = next_pos.Z - prev_pos.Z;
    const double dist = std::sqrt(dx * dx + dy * dy + dz * dz);
    const double speed = dist / delta_seconds;

    if (speed > kMaxValidSpeedUnitsPerSec) {
        g_violations.fetch_add(1);
        return false;
    }
    return true;
}

bool ServerShield::ValidateFireRate(const std::string& player_id,
                                    double seconds_since_last_shot,
                                    double min_weapon_interval) {
    {
        std::lock_guard<std::mutex> lock(g_admin_mtx);
        if (g_whitelisted_admins.contains(player_id)) {
            return true;
        }
    }

    if (seconds_since_last_shot + 0.015 < min_weapon_interval) {
        g_violations.fetch_add(1);
        return false;
    }
    return true;
}

uint64_t ServerShield::BlockedViolations() const {
    return g_violations.load();
}

} // namespace ProjectR::Server
