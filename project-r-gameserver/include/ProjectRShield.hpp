#pragma once

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <deque>
#include <mutex>
#include <string>
#include <unordered_map>

namespace ProjectR::Shield {

enum class MovementState : uint8_t {
    IdleOrWalk = 0, Sprint = 1, Crouch = 2, Swim = 3,
    GlideOrSkydive = 4, Vehicle = 5, ImpulseOrKnockback = 6
};
enum class ViolationType : uint8_t {
    SpeedOrTeleport = 0, FireRateSpike = 1, AmmoDesync = 2, RangeExceeded = 3,
    WallOcclusionFail = 4, InvalidRpcBounds = 5, InvalidSessionTicket = 6
};
enum class EnforcementAction : uint8_t {
    Allow = 0, CorrectPosition = 1, RejectAction = 2, FlagForReview = 3, KickPlayer = 4
};

struct Vec3 {
    double x = 0.0, y = 0.0, z = 0.0;
    [[nodiscard]] double Distance2D(const Vec3& o) const noexcept {
        const double dx = x - o.x, dy = y - o.y;
        return std::sqrt(dx * dx + dy * dy);
    }
    [[nodiscard]] double Distance3D(const Vec3& o) const noexcept {
        const double dx = x - o.x, dy = y - o.y, dz = z - o.z;
        return std::sqrt(dx * dx + dy * dy + dz * dz);
    }
};

struct ReplaySnapshot {
    uint64_t server_tick = 0;
    Vec3 position{};
    MovementState state = MovementState::IdleOrWalk;
    uint32_t active_weapon_id = 0;
    float suspicion_score = 0.0f;
};

struct PlayerShieldState {
    std::string account_id;
    std::string display_name;
    bool is_staff_exempt = false;
    Vec3 last_valid_pos{};
    bool has_initial_pos = false;
    uint64_t last_move_tick = 0;
    double pending_impulse_allowance_uu = 0.0;
    uint32_t equipped_weapon_id = 0;
    int32_t server_magazine_ammo = 0;
    double last_shot_time_sec = -10.0;
    float suspicion_score = 0.0f;
    uint32_t kick_strikes = 0;
    std::deque<ReplaySnapshot> rolling_snapshots;
};

struct ShieldConfig {
    double walk_speed_uu = 410.0, sprint_speed_uu = 575.0, crouch_speed_uu = 270.0;
    double swim_speed_uu = 520.0, glide_speed_uu = 1650.0, vehicle_speed_uu = 2400.0;
    double ping_jitter_multiplier = 1.45, flat_step_buffer_uu = 180.0;
    double max_single_tick_delta_sec = 0.35;
    float decay_per_second = 1.25f, flag_threshold = 65.0f, kick_threshold = 120.0f;
    size_t max_snapshots = 120;
};

class ServerValidator {
public:
    explicit ServerValidator(ShieldConfig config = {}) noexcept : config_(config) {}

    void RegisterPlayer(const std::string& id, const std::string& name, bool exempt,
                        const Vec3& spawn, uint64_t tick) {
        std::scoped_lock lock(mutex_);
        PlayerShieldState st;
        st.account_id = id; st.display_name = name; st.is_staff_exempt = exempt;
        st.last_valid_pos = spawn; st.has_initial_pos = true; st.last_move_tick = tick;
        players_[id] = std::move(st);
    }
    void UnregisterPlayer(const std::string& id) {
        std::scoped_lock lock(mutex_); players_.erase(id);
    }
    void GrantImpulseAllowance(const std::string& id, double extra) {
        std::scoped_lock lock(mutex_);
        if (auto it = players_.find(id); it != players_.end() && extra > 0.0) {
            it->second.pending_impulse_allowance_uu =
                std::min(it->second.pending_impulse_allowance_uu + extra, 12000.0);
        }
    }
    void SyncWeaponEquip(const std::string& id, uint32_t weapon, int32_t ammo) {
        std::scoped_lock lock(mutex_);
        if (auto it = players_.find(id); it != players_.end()) {
            it->second.equipped_weapon_id = weapon;
            it->second.server_magazine_ammo = std::max(0, ammo);
        }
    }
    void SetPlayerPosition(const std::string& id, const Vec3& pos, uint64_t tick) {
        std::scoped_lock lock(mutex_);
        if (auto it = players_.find(id); it != players_.end()) {
            it->second.last_valid_pos = pos;
            it->second.has_initial_pos = true;
            it->second.last_move_tick = tick;
        }
    }
    void TickDecay(double dt) {
        if (dt <= 0.0) return;
        std::scoped_lock lock(mutex_);
        const float decay = static_cast<float>(config_.decay_per_second * dt);
        for (auto& [_, st] : players_) st.suspicion_score = std::max(0.0f, st.suspicion_score - decay);
    }
    [[nodiscard]] EnforcementAction ValidateMovement(const std::string& id, const Vec3& pos,
        MovementState state, double dt, uint64_t tick, Vec3& out) {
        std::scoped_lock lock(mutex_);
        auto it = players_.find(id);
        if (it == players_.end()) { out = pos; return EnforcementAction::RejectAction; }
        auto& st = it->second;
        if (!st.has_initial_pos || st.is_staff_exempt) {
            st.last_valid_pos = pos; st.has_initial_pos = true; st.last_move_tick = tick;
            out = pos; Record(st, tick, pos, state); return EnforcementAction::Allow;
        }
        const double cdt = std::clamp(dt, 0.008, config_.max_single_tick_delta_sec);
        const double allowed = MaxSpeed(state) * cdt * config_.ping_jitter_multiplier +
            config_.flat_step_buffer_uu + st.pending_impulse_allowance_uu;
        const double actual = st.last_valid_pos.Distance2D(pos);
        const double rise = pos.z - st.last_valid_pos.z;
        const double max_rise = (state == MovementState::GlideOrSkydive || state == MovementState::Vehicle ||
            state == MovementState::ImpulseOrKnockback)
            ? allowed : (420.0 * cdt * config_.ping_jitter_multiplier) + 160.0 + st.pending_impulse_allowance_uu;
        if (st.pending_impulse_allowance_uu > 0.0) {
            st.pending_impulse_allowance_uu = std::max(0.0, st.pending_impulse_allowance_uu -
                std::min(st.pending_impulse_allowance_uu, actual));
        }
        if (actual > allowed || rise > max_rise) {
            out = st.last_valid_pos;
            const float penalty = actual > allowed * 2.5 ? 45.0f : 18.0f;
            return Apply(st, penalty, EnforcementAction::CorrectPosition);
        }
        st.last_valid_pos = pos; st.last_move_tick = tick; out = pos;
        Record(st, tick, pos, state); return EnforcementAction::Allow;
    }
    [[nodiscard]] EnforcementAction ValidateWeaponFire(const std::string& id, uint32_t weapon,
        double fire_rate_hz, double max_range, const Vec3& muzzle, const Vec3& target,
        bool los_clear, double time_sec) {
        std::scoped_lock lock(mutex_);
        auto it = players_.find(id);
        if (it == players_.end()) return EnforcementAction::RejectAction;
        auto& st = it->second;
        if (st.is_staff_exempt) return EnforcementAction::Allow;
        const double interval = (1.0 / std::max(0.25, fire_rate_hz)) * 0.85;
        if (time_sec - st.last_shot_time_sec < interval) return Apply(st, 16.0f, EnforcementAction::RejectAction);
        if (st.equipped_weapon_id == weapon && st.server_magazine_ammo <= 0) return Apply(st, 22.0f, EnforcementAction::RejectAction);
        if (max_range > 0.0 && muzzle.Distance3D(target) > max_range * 1.08) return Apply(st, 30.0f, EnforcementAction::RejectAction);
        if (!los_clear) return Apply(st, 35.0f, EnforcementAction::RejectAction);
        st.last_shot_time_sec = time_sec;
        if (st.equipped_weapon_id == weapon && st.server_magazine_ammo > 0) st.server_magazine_ammo -= 1;
        return EnforcementAction::Allow;
    }
    [[nodiscard]] EnforcementAction ReportInvalidRpc(const std::string& id, float severity = 35.0f) {
        std::scoped_lock lock(mutex_);
        auto it = players_.find(id);
        if (it == players_.end()) return EnforcementAction::RejectAction;
        if (it->second.is_staff_exempt) return EnforcementAction::Allow;
        return Apply(it->second, severity, EnforcementAction::RejectAction);
    }
private:
    [[nodiscard]] double MaxSpeed(MovementState s) const noexcept {
        switch (s) {
            case MovementState::IdleOrWalk: return config_.walk_speed_uu;
            case MovementState::Sprint: return config_.sprint_speed_uu;
            case MovementState::Crouch: return config_.crouch_speed_uu;
            case MovementState::Swim: return config_.swim_speed_uu;
            case MovementState::GlideOrSkydive: return config_.glide_speed_uu;
            case MovementState::Vehicle: return config_.vehicle_speed_uu;
            case MovementState::ImpulseOrKnockback: return config_.glide_speed_uu;
        }
        return config_.sprint_speed_uu;
    }
    EnforcementAction Apply(PlayerShieldState& st, float penalty, EnforcementAction fallback) {
        st.suspicion_score += penalty;
        if (st.suspicion_score >= config_.kick_threshold) { st.kick_strikes += 1; return EnforcementAction::KickPlayer; }
        if (st.suspicion_score >= config_.flag_threshold) return EnforcementAction::FlagForReview;
        return fallback;
    }
    void Record(PlayerShieldState& st, uint64_t tick, const Vec3& pos, MovementState state) {
        if (st.rolling_snapshots.size() >= config_.max_snapshots) st.rolling_snapshots.pop_front();
        st.rolling_snapshots.push_back(ReplaySnapshot{tick, pos, state, st.equipped_weapon_id, st.suspicion_score});
    }
    ShieldConfig config_;
    std::mutex mutex_;
    std::unordered_map<std::string, PlayerShieldState> players_;
};

} // namespace ProjectR::Shield
