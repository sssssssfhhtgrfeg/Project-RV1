#pragma once
#include <chrono>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <unordered_set>

#if defined(_WIN32)
#include <windows.h>
#define PROJECTR_GUARD_TRY __try
#define PROJECTR_GUARD_EXCEPT __except (EXCEPTION_EXECUTE_HANDLER)
#define PROJECTR_FASTCALL __fastcall
#else
#define PROJECTR_GUARD_TRY if (true)
#define PROJECTR_GUARD_EXCEPT if (false)
#define PROJECTR_FASTCALL
#endif

namespace ProjectR::Security {

struct PlayerSecurityContext {
    std::string accountId;
    bool isServerAdmin = false;
    bool isOfflineSandbox = false;
    std::string equippedOutfitId;
    uint32_t rpcCountInWindow = 0;
    std::chrono::steady_clock::time_point windowStart = std::chrono::steady_clock::now();
};

class RpcGuard {
public:
    bool enforceCosmeticLocks = true;
    uint32_t maxRpcsPerSecond = 45;

    static bool IsValidUObjectPtr(const void* ptr) noexcept {
        if (!ptr) return false;
        const uintptr_t addr = reinterpret_cast<uintptr_t>(ptr);
        if (addr < 0x10000 || (addr & 0x7) != 0) return false;
        PROJECTR_GUARD_TRY {
            volatile uint8_t probe = *reinterpret_cast<const volatile uint8_t*>(ptr);
            (void)probe;
            return true;
        } PROJECTR_GUARD_EXCEPT { return false; }
    }

    static bool IsValidBufferPtr(const void* ptr, size_t size) noexcept {
        if (!ptr || size == 0 || size > 0x100000) return false;
        const uintptr_t addr = reinterpret_cast<uintptr_t>(ptr);
        if (addr < 0x10000) return false;
        PROJECTR_GUARD_TRY {
            volatile uint8_t first = *reinterpret_cast<const volatile uint8_t*>(ptr);
            volatile uint8_t last = *reinterpret_cast<const volatile uint8_t*>(
                reinterpret_cast<const uint8_t*>(ptr) + size - 1);
            (void)first;
            (void)last;
            return true;
        } PROJECTR_GUARD_EXCEPT { return false; }
    }

    bool CheckRateLimit(PlayerSecurityContext& ctx) noexcept {
        const auto now = std::chrono::steady_clock::now();
        const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(now - ctx.windowStart).count();
        if (ms >= 1000) {
            ctx.windowStart = now;
            ctx.rpcCountInWindow = 1;
            return true;
        }
        ctx.rpcCountInWindow++;
        return ctx.rpcCountInWindow <= maxRpcsPerSecond;
    }

    bool AllowConsoleOrCheatRpc(const PlayerSecurityContext& ctx) const noexcept {
        if (ctx.isOfflineSandbox) return true;
        return ctx.isServerAdmin;
    }

    bool AllowCosmeticForOutfit(const PlayerSecurityContext& ctx, const std::string& cosmeticId,
        const std::unordered_map<std::string, std::unordered_set<std::string>>& exclusiveLocks) const {
        if (!enforceCosmeticLocks || ctx.isOfflineSandbox) return true;
        const auto it = exclusiveLocks.find(cosmeticId);
        if (it == exclusiveLocks.end()) return true;
        return it->second.find(ctx.equippedOutfitId) != it->second.end();
    }
};

} // namespace ProjectR::Security
