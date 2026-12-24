// Host test for the live reflection probes. Compile with PROJECTR_SYNTAX_CHECK
// and PROJECTR_PROBE_SELF_TEST (see .github/workflows/ci.yml). Synthetic
// GUObjectArray / FName / ProcessEvent buffers stand in for the game image.

#include "ue_reflection.h"

#include <array>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <string>

using ProjectR::UE::ENamePoolLayout;
using ProjectR::UE::EObjectArrayLayout;
using ProjectR::UE::EUeVersionFamily;
using ProjectR::UE::FName;
using ProjectR::UE::FUObjectItem;
using ProjectR::UE::ReflectionResolver;
using ProjectR::UE::UObject;

namespace {

int g_failures = 0;

void Check(bool condition, const char* what) {
    if (!condition) {
        std::cerr << "FAIL: " << what << "\n";
        ++g_failures;
    }
}

uintptr_t Addr(const void* ptr) { return reinterpret_cast<uintptr_t>(ptr); }

struct Fixture {
    static constexpr int32_t kChunkItems = 4;

    alignas(16) std::array<std::uint8_t, 0x600> image{};
    alignas(8) UObject objects[2]{};
    alignas(8) FUObjectItem chunk[kChunkItems]{};
    alignas(8) std::uintptr_t chunk_table[2]{};
    alignas(16) std::array<std::uint8_t, 0x80> gobjects{};
    alignas(16) std::array<std::uint8_t, 0x80> legacy_gobjects{};
    alignas(16) std::array<std::uint8_t, 0x40> fname_root{};
    alignas(16) std::array<std::uint8_t, 0x40> legacy_fname_root{};
    alignas(16) std::array<std::uint8_t, 0x40> legacy_level1{};
    alignas(16) std::array<std::uint8_t, 0x40> legacy_entries{};
    alignas(16) std::array<std::uint8_t, 0x40> legacy_entry0{};
    alignas(16) std::array<std::uint8_t, 0x400> fname_block{};
    alignas(16) std::uintptr_t blocks[2]{};
    alignas(16) std::array<std::uint8_t, 16> process_event{};
    alignas(16) std::array<std::uint8_t, 16> invalid_code{};

    Fixture() {
        objects[0].VTable = reinterpret_cast<void**>(image.data());
        objects[0].InternalIndex = 0;
        objects[0].ClassPrivate = nullptr;
        objects[0].NamePrivate = FName{100, 0};
        objects[0].OuterPrivate = nullptr;
        objects[1].VTable = reinterpret_cast<void**>(image.data() + 8);
        objects[1].InternalIndex = 1;
        objects[1].ClassPrivate = nullptr;
        objects[1].NamePrivate = FName{101, 0};
        objects[1].OuterPrivate = nullptr;

        chunk[0].Object = &objects[0];
        chunk[1].Object = &objects[1];
        chunk_table[0] = Addr(chunk);

        // Standard UE4.25+/UE5 FUObjectArray: chunked array at +0x10.
        Put<std::uintptr_t>(gobjects, 0x10, Addr(chunk_table));
        Put<std::int32_t>(gobjects, 0x18, 1000); // MaxElements
        Put<std::int32_t>(gobjects, 0x1C, 2);    // NumElements
        Put<std::int32_t>(gobjects, 0x20, 4);    // MaxChunks
        Put<std::int32_t>(gobjects, 0x24, 1);    // NumChunks

        // Alternate chunked layout at offset 0 with NumElements at +0x14.
        Put<std::uintptr_t>(legacy_gobjects, 0x00, Addr(chunk_table));
        Put<std::int32_t>(legacy_gobjects, 0x10, 1000);
        Put<std::int32_t>(legacy_gobjects, 0x14, 2);
        Put<std::int32_t>(legacy_gobjects, 0x18, 4);
        Put<std::int32_t>(legacy_gobjects, 0x1C, 1);

        // FNamePool: blocks pointer at +0x10, block 0 at blocks[0].
        fname_block.fill(static_cast<std::uint8_t>(' '));
        WriteNameEntry(100, "Vector3d");
        blocks[0] = Addr(fname_block.data());
        Put<std::uintptr_t>(fname_root, 0x10, Addr(blocks));

        // Legacy TNameEntryArray: root -> level1 -> entries -> entry strings.
        WriteNameEntryLegacy(0, "None");
        std::uintptr_t entries_base = Addr(legacy_entries.data());
        std::uintptr_t entry0_addr = Addr(legacy_entry0.data());
        std::memcpy(legacy_entries.data(), &entry0_addr, sizeof(entry0_addr));
        Put<std::uintptr_t>(legacy_level1, 0, entries_base);
        Put<std::uintptr_t>(legacy_fname_root, 0, Addr(legacy_level1.data()));

        process_event = {0x40, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
                         0x41, 0x56, 0x41, 0x57, 0x48, 0x81, 0xEC, 0x00};
        invalid_code = {0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
                        0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90};
    }

    template <typename T>
    static void Put(std::array<std::uint8_t, 0x40>& buffer, size_t offset, T value) {
        std::memcpy(buffer.data() + offset, &value, sizeof(value));
    }

    template <typename T>
    static void Put(std::array<std::uint8_t, 0x80>& buffer, size_t offset, T value) {
        std::memcpy(buffer.data() + offset, &value, sizeof(value));
    }

    void WriteNameEntry(std::uint32_t index, const char* text) {
        const size_t entry_offset = static_cast<size_t>(index) * 2;
        const std::uint16_t len = static_cast<std::uint16_t>(std::strlen(text) + 1);
        const std::uint16_t header = static_cast<std::uint16_t>(len << 6); // narrow
        std::memcpy(fname_block.data() + entry_offset, &header, sizeof(header));
        std::memcpy(fname_block.data() + entry_offset + 2, text, len);
    }

    void WriteNameEntryLegacy(size_t offset, const char* text) {
        std::memcpy(legacy_entry0.data() + 8 + offset, text, std::strlen(text) + 1);
    }
};

void TestChunkedStandard() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeObjectArray(Addr(fx.gobjects.data())), "chunked standard layout detected");
    Check(r.ObjectLayout() == EObjectArrayLayout::Chunked64k, "chunked layout enum");
    Check(r.NumObjects() == 2, "chunked NumObjects reads +0x0C");
    Check(r.ObjectAt(0) == &fx.objects[0], "chunked ObjectAt(0)");
    Check(r.ObjectAt(1) == &fx.objects[1], "chunked ObjectAt(1)");
    Check(r.ObjectAt(2) == nullptr, "chunked ObjectAt out of range");

    // Bad vtable must reject the whole candidate.
    Fixture bad;
    bad.objects[0].VTable = nullptr;
    r.TestResetProbeState(Addr(bad.image.data()), bad.image.size());
    Check(!r.TestProbeObjectArray(Addr(bad.gobjects.data())), "bad vtable rejected");
}

void TestChunkedAlternateCountOffset() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeObjectArray(Addr(fx.legacy_gobjects.data())), "alternate chunked layout detected");
    Check(r.ObjectLayout() == EObjectArrayLayout::Chunked64k, "alternate chunked layout enum");
    Check(r.NumObjects() == 2, "alternate NumObjects reads +0x14");
    Check(r.ObjectAt(1) == &fx.objects[1], "alternate ObjectAt(1)");
}

void TestLegacyContiguous() {
    Fixture fx;
    // Build a separate contiguous array without touching the alternate fixture.
    alignas(16) std::array<std::uint8_t, 0x40> contiguous{};
    alignas(8) FUObjectItem items[2]{};
    items[0].Object = &fx.objects[0];
    items[1].Object = &fx.objects[1];
    std::uintptr_t items_addr = Addr(items);
    std::int32_t max_elements = 1000;
    std::int32_t num_elements = 2;
    std::memcpy(contiguous.data(), &items_addr, sizeof(items_addr));
    std::memcpy(contiguous.data() + 8, &max_elements, sizeof(max_elements));
    std::memcpy(contiguous.data() + 12, &num_elements, sizeof(num_elements));

    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeObjectArray(Addr(contiguous.data())), "legacy contiguous layout detected");
    Check(r.ObjectLayout() == EObjectArrayLayout::LegacyContiguous, "legacy layout enum");
    Check(r.NumObjects() == 2, "legacy NumObjects");
    Check(r.ObjectAt(0) == &fx.objects[0], "legacy ObjectAt(0)");
    Check(r.ObjectAt(1) == &fx.objects[1], "legacy ObjectAt(1)");
    Check(r.ObjectAt(-1) == nullptr, "legacy ObjectAt negative");
}

void TestNamePool() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeNamePool(Addr(fx.fname_root.data())), "FNamePool detected");
    Check(r.NameLayout() == ENamePoolLayout::FNamePool, "FNamePool enum");
    Check(r.ResolveFName(FName{100, 0}) == "Vector3d", "FNamePool decode entry 100");
    Check(r.ResolveFName(FName{100, 2}) == "Vector3d_1", "FName numeric suffix");
    Check(r.ResolveFName(FName{0, 0}).empty(), "FName index 0 is empty");
}

void TestLegacyNameArray() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeNamePool(Addr(fx.legacy_fname_root.data())), "TNameEntryArray detected");
    Check(r.NameLayout() == ENamePoolLayout::TNameEntryArray, "TNameEntryArray enum");
    Check(r.ResolveFName(FName{0, 0}).empty(), "legacy FName index 0 is empty");
}

void TestProcessEventPrologues() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeProcessEvent(Addr(fx.process_event.data())), "push prologue accepted");
    Check(!r.TestProbeProcessEvent(Addr(fx.invalid_code.data())), "non-prologue rejected");
    Check(!r.TestProbeProcessEvent(0x10), "bad pointer rejected");

    const std::uint8_t mov_prologue[16] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0, 0, 0,
                                           0,    0,    0,    0,    0,    0, 0, 0};
    std::memcpy(fx.process_event.data(), mov_prologue, sizeof(mov_prologue));
    Check(r.TestProbeProcessEvent(Addr(fx.process_event.data())), "mov prologue accepted");

    const std::uint8_t rax_prologue[16] = {0x48, 0x8B, 0xC4, 0x48, 0x89, 0x58, 0x08, 0,
                                           0,    0,    0,    0,    0,    0,    0,    0};
    std::memcpy(fx.process_event.data(), rax_prologue, sizeof(rax_prologue));
    Check(r.TestProbeProcessEvent(Addr(fx.process_event.data())), "mov rax,rsp prologue accepted");

    const std::uint8_t rbx_prologue[16] = {0x4C, 0x8B, 0xDC, 0x49, 0x89, 0x5B, 0x08, 0,
                                           0,    0,    0,    0,    0,    0,    0,    0};
    std::memcpy(fx.process_event.data(), rbx_prologue, sizeof(rbx_prologue));
    Check(r.TestProbeProcessEvent(Addr(fx.process_event.data())), "mov rbx,rsp prologue accepted");
}

void TestProcessEventFallbackAndVerification() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeObjectArray(Addr(fx.gobjects.data())), "fallback fixture object array");
    // Put the valid prologue in an adjacent vtable slot (fallback range 58..78).
    std::uintptr_t process_event_addr = Addr(fx.process_event.data());
    std::memcpy(fx.image.data() + 70 * sizeof(std::uintptr_t), &process_event_addr,
                sizeof(process_event_addr));
    fx.objects[0].VTable = reinterpret_cast<void**>(fx.image.data());
    r.TestSetProcessEventCandidate(0x10); // invalid scanned pointer
    Check(r.ValidateAndResolveProcessEvent(66), "adjacent vtable slot fallback resolves");
    Check(r.ProcessEventAddress() == process_event_addr, "fallback picks slot 70");
    Check(r.IsProcessEventValidated(), "fallback pointer validates");
    Check(r.ProcessEventHookState() == "resolved_waiting", "hook waits for UFunctions");
    r.TestExpireProcessEventVerificationWindow();
    r.TickProcessEventVerification();
    Check(r.ProcessEventHookState() == "warning_no_ufunction", "startup window warning emitted");
    const_cast<ReflectionResolver&>(r).RecordObservedProcessEventFunction("ReceiveBeginPlay");
    const_cast<ReflectionResolver&>(r).RecordObservedProcessEventFunction("ReceiveBeginPlay");
    const_cast<ReflectionResolver&>(r).RecordObservedProcessEventFunction("Tick");
    const_cast<ReflectionResolver&>(r).RecordObservedProcessEventFunction("Tick");
    const_cast<ReflectionResolver&>(r).RecordObservedProcessEventFunction("OnRep_PlayerState");
    Check(r.ProcessEventHookState() == "verified", "three distinct UFunctions verify hook");
    Check(r.ReflectionStatusJson().find("\"processEventHookState\":\"verified\"") != std::string::npos,
          "status reports verified hook state");
}

void TestStatusAndMemoryGuard() {
    Fixture fx;
    auto& r = ReflectionResolver::Instance();
    r.TestResetProbeState(Addr(fx.image.data()), fx.image.size());
    Check(r.TestProbeNamePool(Addr(fx.fname_root.data())), "status fixture name pool");
    Check(r.TestProbeObjectArray(Addr(fx.gobjects.data())), "status fixture object array");
    Check(r.TestProbeProcessEvent(Addr(fx.process_event.data())), "status fixture process event");
    Check(r.TestProbeVersionFamily(), "status fixture version family");
    r.TestSetInitialized(true);
    const std::string status = r.ReflectionStatusJson();
    Check(status.find("\"initialized\":true") != std::string::npos, "status initialized true");
    Check(status.find("\"objectLayout\":\"chunked64k\"") != std::string::npos, "status object layout");
    Check(status.find("\"nameLayout\":\"fNamePool\"") != std::string::npos, "status name layout");
    Check(status.find("\"processEventReady\":true") != std::string::npos, "status process event ready");
    Check(status.find("\"objectCount\":2") != std::string::npos, "status object count");
    Check(status.find("\"versionFamily\":\"ue5Early\"") != std::string::npos, "status Vector3d -> ue5Early");

    int local = 0x5A17;
    int out = 0;
    Check(!r.IsReadable(reinterpret_cast<const void*>(0x10), sizeof(int)), "bad pointer not readable");
    Check(!r.ReadBytes(reinterpret_cast<const void*>(0x10), &out, sizeof(out)), "bad ReadBytes rejected");
    Check(r.ReadBytes(&local, &out, sizeof(out)) && out == 0x5A17, "stack ReadBytes works");
    Check(r.WriteBytes(&out, &local, sizeof(local)) && out == 0x5A17, "stack WriteBytes works");
}

} // namespace

int main() {
    TestChunkedStandard();
    TestChunkedAlternateCountOffset();
    TestLegacyContiguous();
    TestNamePool();
    TestLegacyNameArray();
    TestProcessEventPrologues();
    TestProcessEventFallbackAndVerification();
    TestStatusAndMemoryGuard();
    if (g_failures != 0) {
        std::cerr << "reflection_probe_test: " << g_failures << " failure(s)\n";
        return 1;
    }
    std::cout << "reflection_probe_test: PASS\n";
    return 0;
}
