// Host-side regression tests for the wired C++ safety stack:
// RpcGuard pointer/buffer/rate/cosmetic checks, SEH-safe ProcessEvent
// invocation via SafeInvoker, and ProjectRShield server validation.
// Build: g++ -std=c++20 -Iproject-r-gameserver/src -Iproject-r-gameserver/include tests/safety_hooks_test.cpp

#include "security/SafetyHooks.hpp"
#include "security/RpcGuard.hpp"
#include "reflection/SafeProcessEvent.hpp"
#include "ProjectRShield.hpp"

#include <atomic>
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <string>
#include <unordered_map>
#include <unordered_set>

using namespace ProjectR::Security;
using ProjectR::Shield::EnforcementAction;
using ProjectR::Shield::MovementState;
using ProjectR::Shield::ServerValidator;
using ProjectR::Shield::ShieldConfig;
using ProjectR::Shield::Vec3;
using ProjectR::Reflection::SafeInvoker;

namespace {
std::atomic<int> gInvoked{0};
void PROJECTR_FASTCALL FakeNativeProcessEvent(void* object, void* function, void* params) {
    assert(object != nullptr);
    assert(function != nullptr);
    assert(params != nullptr);
    gInvoked.fetch_add(1);
}
}

static void test_pointer_and_buffer_validation() {
    assert(!RpcGuard::IsValidUObjectPtr(nullptr));
    assert(!RpcGuard::IsValidUObjectPtr(reinterpret_cast<void*>(0x40)));
    alignas(8) uint64_t object = 0;
    assert(RpcGuard::IsValidUObjectPtr(&object));
    assert(!RpcGuard::IsValidUObjectPtr(reinterpret_cast<void*>(reinterpret_cast<uintptr_t>(&object) + 1)));

    uint8_t buffer[16]{};
    assert(!RpcGuard::IsValidBufferPtr(nullptr, 4));
    assert(!RpcGuard::IsValidBufferPtr(buffer, 0));
    assert(!RpcGuard::IsValidBufferPtr(buffer, 0x200000));
    assert(RpcGuard::IsValidBufferPtr(buffer, sizeof(buffer)));
}

static void test_rate_limit_and_cosmetic_policy() {
    RpcGuard guard;
    guard.maxRpcsPerSecond = 3;
    PlayerSecurityContext ctx;
    ctx.accountId = "player-1";
    assert(guard.CheckRateLimit(ctx));
    assert(guard.CheckRateLimit(ctx));
    assert(guard.CheckRateLimit(ctx));
    assert(!guard.CheckRateLimit(ctx));

    PlayerSecurityContext admin;
    admin.isServerAdmin = true;
    assert(guard.AllowConsoleOrCheatRpc(admin));
    PlayerSecurityContext sandbox;
    sandbox.isOfflineSandbox = true;
    assert(guard.AllowConsoleOrCheatRpc(sandbox));
    PlayerSecurityContext player;
    assert(!guard.AllowConsoleOrCheatRpc(player));

    std::unordered_map<std::string, std::unordered_set<std::string>> locks;
    locks["EID_Locked"] = {"CID_Owner"};
    player.equippedOutfitId = "CID_Owner";
    assert(guard.AllowCosmeticForOutfit(player, "EID_Locked", locks));
    assert(guard.AllowCosmeticForOutfit(player, "EID_Free", locks));
    player.equippedOutfitId = "CID_Other";
    assert(!guard.AllowCosmeticForOutfit(player, "EID_Locked", locks));
    sandbox.equippedOutfitId = "CID_Other";
    assert(guard.AllowCosmeticForOutfit(sandbox, "EID_Locked", locks));
    guard.enforceCosmeticLocks = false;
    assert(guard.AllowCosmeticForOutfit(player, "EID_Locked", locks));
}

static void test_safe_process_event_invocation() {
    alignas(8) uint64_t object = 0;
    alignas(8) uint64_t function = 0;
    uint8_t params[8]{};
    assert(!SafeInvoker::TryProcessEvent(&object, &function, params));

    SafeInvoker::NativeProcessEvent.store(&FakeNativeProcessEvent);
    gInvoked.store(0);
    assert(SafeInvoker::TryProcessEvent(&object, &function, params));
    assert(gInvoked.load() == 1);
    assert(!SafeInvoker::TryProcessEvent(nullptr, &function, params));
    assert(!SafeInvoker::TryProcessEvent(&object, reinterpret_cast<void*>(0x41), params));
    assert(!SafeInvoker::TryProcessEvent(&object, &function, reinterpret_cast<void*>(0x41)));
    assert(gInvoked.load() == 1);
    SafeInvoker::NativeProcessEvent.store(nullptr);
    assert(!SafeInvoker::TryProcessEvent(&object, &function, params));
}

static void test_property_guards() {
    alignas(8) struct { uint64_t a; uint32_t b; } storage{0, 0};
    uint64_t read = 0;
    assert(SafeInvoker::TryWriteProperty(&storage, 0, uint64_t{123456789}));
    assert(SafeInvoker::TryReadProperty(&storage, 0, read));
    assert(read == 123456789);
    uint32_t small = 0;
    assert(SafeInvoker::TryWriteProperty(&storage, 8, uint32_t{77}));
    assert(SafeInvoker::TryReadProperty(&storage, 8, small));
    assert(small == 77);
}

static void test_server_shield_validator() {
    ShieldConfig config;
    ServerValidator validator(config);
    validator.RegisterPlayer("p1", "Player One", false, Vec3{0, 0, 100}, 1);

    Vec3 out{};
    auto action = validator.ValidateMovement("p1", Vec3{10, 0, 100}, MovementState::Sprint, 0.016, 2, out);
    assert(action == EnforcementAction::Allow);
    action = validator.ValidateMovement("p1", Vec3{5000, 0, 100}, MovementState::Sprint, 0.016, 3, out);
    assert(action != EnforcementAction::Allow);
    assert(out.x == 10);

    action = validator.ValidateMovement("unknown", Vec3{0, 0, 0}, MovementState::IdleOrWalk, 0.016, 4, out);
    assert(action == EnforcementAction::RejectAction);

    validator.RegisterPlayer("p2", "Player Two", false, Vec3{0, 0, 100}, 1);
    validator.SyncWeaponEquip("p2", 99, 3);
    action = validator.ValidateWeaponFire("p2", 99, 2.0, 5000.0, Vec3{0, 0, 100}, Vec3{300, 0, 100}, true, 10.0);
    assert(action == EnforcementAction::Allow);
    action = validator.ValidateWeaponFire("p2", 99, 2.0, 5000.0, Vec3{0, 0, 100}, Vec3{300, 0, 100}, true, 10.01);
    assert(action == EnforcementAction::RejectAction);
    validator.RegisterPlayer("p3", "Player Three", false, Vec3{0, 0, 100}, 1);
    validator.SyncWeaponEquip("p3", 99, 3);
    action = validator.ValidateWeaponFire("p3", 99, 2.0, 5000.0, Vec3{0, 0, 100}, Vec3{9000, 0, 100}, true, 11.0);
    assert(action == EnforcementAction::RejectAction);
    validator.RegisterPlayer("p4", "Player Four", false, Vec3{0, 0, 100}, 1);
    validator.SyncWeaponEquip("p4", 99, 3);
    action = validator.ValidateWeaponFire("p4", 99, 2.0, 5000.0, Vec3{0, 0, 100}, Vec3{300, 0, 100}, false, 12.0);
    assert(action == EnforcementAction::RejectAction);

    EnforcementAction before = validator.ReportInvalidRpc("p1", 10.0f);
    assert(before == EnforcementAction::RejectAction);
    for (int i = 0; i < 20; ++i) {
        EnforcementAction ignored = validator.ReportInvalidRpc("p1", 40.0f);
        (void)ignored;
    }
    action = validator.ReportInvalidRpc("unknown", 40.0f);
    assert(action == EnforcementAction::RejectAction);

    validator.RegisterPlayer("staff", "Admin", true, Vec3{0, 0, 0}, 1);
    action = validator.ValidateMovement("staff", Vec3{99999, 0, 0}, MovementState::Sprint, 0.016, 2, out);
    assert(action == EnforcementAction::Allow);
    assert(validator.ReportInvalidRpc("staff", 100.0f) == EnforcementAction::Allow);
}

static void test_safety_hook_wiring() {
    auto& state = GlobalSafetyHooks();
    const uint64_t rejected_before = state.rejectedRpcs;
    const uint64_t accepted_before = state.acceptedRpcs;
    alignas(8) uint64_t object = 0;
    uint8_t params[4]{};
    assert(!ValidateIncomingRpcPayload("", &object, params, sizeof(params)));
    assert(!ValidateIncomingRpcPayload("ClientHello", reinterpret_cast<void*>(0x41), params, sizeof(params)));
    assert(!ValidateIncomingRpcPayload("ClientHello", &object, nullptr, 4));
    assert(!ValidateIncomingRpcPayload("ClientHello", &object, reinterpret_cast<void*>(0x41), 4));
    assert(ValidateIncomingRpcPayload("ClientHello", &object, params, sizeof(params)));
    assert(ValidateIncomingRpcPayload("ClientHello", nullptr, nullptr, 0));
    assert(state.rejectedRpcs == rejected_before + 4);
    assert(state.acceptedRpcs == accepted_before + 2);

    ConfigureSafetyLimits(12, false);
    assert(state.guard.maxRpcsPerSecond == 12);
    assert(!state.guard.enforceCosmeticLocks);
    ConfigureSafetyLimits(0, true);
    assert(state.guard.maxRpcsPerSecond == 12);
    assert(state.guard.enforceCosmeticLocks);

    assert(InstallNativeProcessEvent(reinterpret_cast<void*>(&FakeNativeProcessEvent)));
    const std::string status = SafetyStatusJson();
    assert(status.find("\"nativeProcessEventInstalled\":true") != std::string::npos);
    assert(status.find("\"maxRpcsPerSecond\":12") != std::string::npos);
    assert(!InstallNativeProcessEvent(nullptr));
    assert(SafetyStatusJson().find("\"nativeProcessEventInstalled\":false") != std::string::npos);
}

int main() {
    test_pointer_and_buffer_validation();
    test_rate_limit_and_cosmetic_policy();
    test_safe_process_event_invocation();
    test_property_guards();
    test_server_shield_validator();
    test_safety_hook_wiring();
    std::puts("safety_hooks_test: all checks passed");
    return 0;
}
