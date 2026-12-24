#pragma once

// Central wiring for the C++ safety stack: pointer/buffer guards,
// SEH-protected ProcessEvent invocation, and server-side movement/weapon/RPC
// validation. Included by the ProcessEvent RPC bridge and dllmain exports.

#include "RpcGuard.hpp"
#include "../reflection/SafeProcessEvent.hpp"
#include "../../include/ProjectRShield.hpp"

#include <chrono>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>

namespace ProjectR::Security {

struct SafetyHookState {
    RpcGuard guard;
    ProjectR::Shield::ServerValidator shield;
    std::mutex mutex;
    std::unordered_map<std::string, PlayerSecurityContext> players;
    uint64_t rejectedRpcs = 0;
    uint64_t acceptedRpcs = 0;
};

inline SafetyHookState& GlobalSafetyHooks() {
    static SafetyHookState state;
    return state;
}

inline void ConfigureSafetyHooksFromEnvironment() {
    auto& state = GlobalSafetyHooks();
    if (const char* max_rpcs = std::getenv("PROJECTR_MAX_RPCS_PER_SEC")) {
        const long parsed = std::strtol(max_rpcs, nullptr, 10);
        if (parsed >= 1 && parsed <= 10000) {
            state.guard.maxRpcsPerSecond = static_cast<uint32_t>(parsed);
        }
    }
    if (const char* enforce = std::getenv("PROJECTR_ENFORCE_COSMETIC_LOCKS")) {
        state.guard.enforceCosmeticLocks = std::string(enforce) != "0";
    }
}

/// Validate an incoming ProcessEvent RPC before any handler sees the data.
inline bool ValidateIncomingRpcPayload(const std::string& function_name,
                                       const void* object,
                                       const void* params,
                                       size_t params_size) {
    auto& state = GlobalSafetyHooks();
    if (function_name.empty()) {
        state.rejectedRpcs++;
        return false;
    }
    if (object && !RpcGuard::IsValidUObjectPtr(object)) {
        state.rejectedRpcs++;
        return false;
    }
    if (params_size > 0 && !RpcGuard::IsValidBufferPtr(params, params_size)) {
        state.rejectedRpcs++;
        return false;
    }
    state.acceptedRpcs++;
    return true;
}

inline bool CheckPlayerRpcRate(const std::string& account_id) {
    if (account_id.empty()) return true;
    auto& state = GlobalSafetyHooks();
    std::lock_guard<std::mutex> lock(state.mutex);
    auto& ctx = state.players[account_id];
    ctx.accountId = account_id;
    return state.guard.CheckRateLimit(ctx);
}

inline bool InstallNativeProcessEvent(void* fn) {
    if (!fn) {
        ProjectR::Reflection::SafeInvoker::NativeProcessEvent.store(nullptr, std::memory_order_release);
        return false;
    }
    using ProcessEventFn = ProjectR::Reflection::ProcessEventFn;
    ProjectR::Reflection::SafeInvoker::NativeProcessEvent.store(
        reinterpret_cast<ProcessEventFn>(fn), std::memory_order_release);
    return true;
}

inline void ConfigureSafetyLimits(uint32_t max_rpcs_per_second, bool enforce_cosmetic_locks) {
    auto& state = GlobalSafetyHooks();
    if (max_rpcs_per_second >= 1 && max_rpcs_per_second <= 10000) {
        state.guard.maxRpcsPerSecond = max_rpcs_per_second;
    }
    state.guard.enforceCosmeticLocks = enforce_cosmetic_locks;
}

inline std::string SafetyStatusJson() {
    auto& state = GlobalSafetyHooks();
    return std::string("{\"ok\":true,\"maxRpcsPerSecond\":") +
           std::to_string(state.guard.maxRpcsPerSecond) +
           ",\"enforceCosmeticLocks\":" +
           (state.guard.enforceCosmeticLocks ? "true" : "false") +
           ",\"acceptedRpcs\":" + std::to_string(state.acceptedRpcs) +
           ",\"rejectedRpcs\":" + std::to_string(state.rejectedRpcs) +
           ",\"nativeProcessEventInstalled\":" +
           (ProjectR::Reflection::SafeInvoker::NativeProcessEvent.load(std::memory_order_acquire) != nullptr
                ? "true" : "false") +
           "}";
}

} // namespace ProjectR::Security
