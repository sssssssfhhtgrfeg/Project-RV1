#pragma once
#include <atomic>
#include <cstdint>
#include <cstring>
#include "../security/RpcGuard.hpp"

namespace ProjectR::Reflection {

using ProcessEventFn = void(PROJECTR_FASTCALL*)(void* Object, void* Function, void* Params);

class SafeInvoker {
public:
    static inline std::atomic<ProcessEventFn> NativeProcessEvent{nullptr};

    static bool TryProcessEvent(void* object, void* function, void* params) noexcept {
        const ProcessEventFn native = NativeProcessEvent.load(std::memory_order_acquire);
        if (!native) return false;
        if (!ProjectR::Security::RpcGuard::IsValidUObjectPtr(object)) return false;
        if (!ProjectR::Security::RpcGuard::IsValidUObjectPtr(function)) return false;
        if (params && !ProjectR::Security::RpcGuard::IsValidBufferPtr(params, 1)) return false;
        PROJECTR_GUARD_TRY {
            native(object, function, params);
            return true;
        } PROJECTR_GUARD_EXCEPT { return false; }
    }

    template <typename T>
    static bool TryReadProperty(const void* object, uintptr_t offset, T& outValue) noexcept {
        if (!ProjectR::Security::RpcGuard::IsValidUObjectPtr(object)) return false;
        const uintptr_t fieldAddr = reinterpret_cast<uintptr_t>(object) + offset;
        if (fieldAddr < 0x10000) return false;
        PROJECTR_GUARD_TRY {
            std::memcpy(&outValue, reinterpret_cast<const void*>(fieldAddr), sizeof(T));
            return true;
        } PROJECTR_GUARD_EXCEPT { return false; }
    }

    template <typename T>
    static bool TryWriteProperty(void* object, uintptr_t offset, const T& value) noexcept {
        if (!ProjectR::Security::RpcGuard::IsValidUObjectPtr(object)) return false;
        const uintptr_t fieldAddr = reinterpret_cast<uintptr_t>(object) + offset;
        if (fieldAddr < 0x10000) return false;
        PROJECTR_GUARD_TRY {
            std::memcpy(reinterpret_cast<void*>(fieldAddr), &value, sizeof(T));
            return true;
        } PROJECTR_GUARD_EXCEPT { return false; }
    }
};

} // namespace ProjectR::Reflection
