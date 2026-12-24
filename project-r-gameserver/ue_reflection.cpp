#include "ue_reflection.h"
#include "src/reflection/SafeProcessEvent.hpp"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <unordered_set>

namespace ProjectR::UE {

namespace {

constexpr int32_t kChunkSize = 64 * 1024;
constexpr int32_t kMaxNameIndex = 0x7FFFFFFF;
constexpr uintptr_t kMaxReasonablePointer = 0x00007FFFFFFFFFFFULL;

std::mutex g_cache_mutex;

inline bool EqualsIgnoreCase(const std::string& a, const std::string& b) {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(a[i])) !=
            std::tolower(static_cast<unsigned char>(b[i]))) {
            return false;
        }
    }
    return true;
}

inline bool EndsWithIgnoreCase(const std::string& value, const std::string& suffix) {
    if (value.size() < suffix.size()) return false;
    return EqualsIgnoreCase(value.substr(value.size() - suffix.size()), suffix);
}

inline bool LooksLikeIdentifier(const std::string& s) {
    if (s.empty() || s.size() > 512) return false;
    for (unsigned char c : s) {
        if (c < 0x20 || c == 0x7F) return false;
    }
    return true;
}

inline uint32_t AlignUp(uint32_t value, uint32_t alignment) {
    return (value + alignment - 1) & ~(alignment - 1);
}

void AppendUtf8(std::string& out, uint32_t cp) {
    if (cp < 0x80) {
        out.push_back(static_cast<char>(cp));
    } else if (cp < 0x800) {
        out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else if (cp < 0x10000) {
        out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else {
        out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
}

// SEH-guarded byte copy. The caller still does a VirtualQuery page check;
// __try/__except closes the race where a page is unmapped between the check
// and the copy. Kept free of C++ objects so MSVC does not need /EHa.
bool GuardedMemoryCopy(void* dst, const void* src, size_t size) {
#if defined(_MSC_VER) && !defined(PROJECTR_SYNTAX_CHECK)
    __try {
        std::memcpy(dst, src, size);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
#else
    if (reinterpret_cast<uintptr_t>(dst) < 0x10000 || reinterpret_cast<uintptr_t>(src) < 0x10000) {
        return false;
    }
    std::memcpy(dst, src, size);
    return true;
#endif
}

} // namespace

// ---------------------------------------------------------------------------
// Math and container helpers
// ---------------------------------------------------------------------------

double FVector::Size() const {
    return std::sqrt(SizeSquared());
}

std::wstring FString::ToWString() const {
    if (!Data || NumElements <= 0) return L"";
    size_t len = static_cast<size_t>(NumElements);
    while (len > 0 && Data[len - 1] == 0) --len;
    return std::wstring(Data, len);
}

std::string FString::ToString() const {
    const std::wstring wide = ToWString();
    std::string out;
    out.reserve(wide.size());
    for (wchar_t wc : wide) {
        AppendUtf8(out, static_cast<uint32_t>(wc));
    }
    return out;
}

FunctionArg FunctionArg::Ptr(const std::string& name, UObject* value) {
    FunctionArg a;
    a.Name = name;
    a.ArgKind = Kind::Pointer;
    a.Pointer = value;
    return a;
}

FunctionArg FunctionArg::Int(const std::string& name, int64_t value) {
    FunctionArg a;
    a.Name = name;
    a.ArgKind = Kind::Int;
    a.Integer = value;
    return a;
}

FunctionArg FunctionArg::Float(const std::string& name, double value) {
    FunctionArg a;
    a.Name = name;
    a.ArgKind = Kind::Float;
    a.Floating = value;
    return a;
}

FunctionArg FunctionArg::Bool(const std::string& name, bool value) {
    FunctionArg a;
    a.Name = name;
    a.ArgKind = Kind::Bool;
    a.Boolean = value;
    return a;
}

FunctionArg FunctionArg::Raw(const std::string& name, const void* data, size_t size) {
    FunctionArg a;
    a.Name = name;
    a.ArgKind = Kind::Raw;
    a.RawData = data;
    a.RawSize = size;
    return a;
}

// ---------------------------------------------------------------------------
// Safe memory
// ---------------------------------------------------------------------------

bool ReflectionResolver::IsReadable(const void* ptr, size_t size) const {
    const uintptr_t address = reinterpret_cast<uintptr_t>(ptr);
    if (!ptr || address > kMaxReasonablePointer || size == 0) return false;
    if (address + size < address) return false;
#ifdef PROJECTR_SYNTAX_CHECK
    return address >= 0x10000; // stub harness for offline syntax checks
#else
    MEMORY_BASIC_INFORMATION mbi{};
    uintptr_t cursor = address;
    const uintptr_t end = address + size;
    while (cursor < end) {
        if (VirtualQuery(reinterpret_cast<LPCVOID>(cursor), &mbi, sizeof(mbi)) == 0) return false;
        if (mbi.State != MEM_COMMIT) return false;
        const DWORD protect = mbi.Protect & 0xFF;
        if (protect == PAGE_NOACCESS || protect == PAGE_GUARD || (mbi.Protect & PAGE_GUARD) != 0) {
            return false;
        }
        const uintptr_t region_end = reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
        if (region_end <= cursor) return false;
        cursor = region_end;
    }
    return true;
#endif
}

bool ReflectionResolver::IsExecutable(const void* ptr, size_t size) const {
#ifdef PROJECTR_SYNTAX_CHECK
    (void)ptr;
    (void)size;
    return true;
#else
    const uintptr_t address = reinterpret_cast<uintptr_t>(ptr);
    if (!ptr || address > kMaxReasonablePointer || size == 0) return false;
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(ptr, &mbi, sizeof(mbi)) == 0) return false;
    if (mbi.State != MEM_COMMIT || (mbi.Protect & PAGE_GUARD) != 0) return false;
    const DWORD protect = mbi.Protect & 0xFF;
    return protect == PAGE_EXECUTE || protect == PAGE_EXECUTE_READ ||
           protect == PAGE_EXECUTE_READWRITE || protect == PAGE_EXECUTE_WRITECOPY;
#endif
}

bool ReflectionResolver::ReadBytes(const void* ptr, void* out, size_t size) const {
    if (!ptr || !out || size == 0) return false;
    if (!IsReadable(ptr, size)) return false;
    return GuardedMemoryCopy(out, ptr, size);
}

bool ReflectionResolver::WriteBytes(void* ptr, const void* in, size_t size) const {
    if (!ptr || !in || size == 0) return false;
    if (!IsWritable(ptr, size)) return false;
    return GuardedMemoryCopy(ptr, in, size);
}

bool ReflectionResolver::IsWritable(const void* ptr, size_t size) const {
    const uintptr_t address = reinterpret_cast<uintptr_t>(ptr);
    if (!ptr || address > kMaxReasonablePointer || size == 0) return false;
    if (address + size < address) return false;
#ifdef PROJECTR_SYNTAX_CHECK
    return address >= 0x10000; // stub harness for offline syntax checks
#else
    MEMORY_BASIC_INFORMATION mbi{};
    uintptr_t cursor = address;
    const uintptr_t end = address + size;
    while (cursor < end) {
        if (VirtualQuery(reinterpret_cast<LPCVOID>(cursor), &mbi, sizeof(mbi)) == 0) return false;
        if (mbi.State != MEM_COMMIT) return false;
        const DWORD protect = mbi.Protect & 0xFF;
        // Allowlist only writable page protections. Execute-only and read-only
        // pages must never be written through.
        const bool writable = protect == PAGE_READWRITE || protect == PAGE_WRITECOPY ||
                              protect == PAGE_EXECUTE_READWRITE || protect == PAGE_EXECUTE_WRITECOPY;
        if (!writable || (mbi.Protect & PAGE_GUARD) != 0) {
            return false;
        }
        const uintptr_t region_end = reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
        if (region_end <= cursor) return false;
        cursor = region_end;
    }
    return true;
#endif
}

// ---------------------------------------------------------------------------
// Initialization and pattern scanning
// ---------------------------------------------------------------------------

ReflectionResolver& ReflectionResolver::Instance() {
    static ReflectionResolver inst;
    return inst;
}

#ifdef PROJECTR_PROBE_SELF_TEST
void ReflectionResolver::TestResetProbeState(uintptr_t image_base, size_t image_size) {
    ImageBase_ = image_base;
    ImageSize_ = image_size;
    ObjectLayout_ = EObjectArrayLayout::Unknown;
    NameLayout_ = ENamePoolLayout::Unknown;
    ObjectArrayOffset_ = 0;
    ObjectCountOffset_ = 0x0C;
    GObjectsAddr_ = 0;
    GNamesAddr_ = 0;
    ProcessEventAddr_ = 0;
    LegacyNameOffset_ = 8;
    VersionFamily_ = EUeVersionFamily::Unknown;
    Initialized_ = false;
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    NameCache_.clear();
}

bool ReflectionResolver::TestProbeObjectArray(uintptr_t addr) {
    return ProbeObjectArray(addr);
}

bool ReflectionResolver::TestProbeNamePool(uintptr_t addr) {
    return ProbeNamePool(addr);
}

bool ReflectionResolver::TestProbeProcessEvent(uintptr_t addr) {
    return ProbeProcessEvent(addr);
}

bool ReflectionResolver::TestProbeVersionFamily() {
    return ProbeVersionFamily();
}
#endif

uintptr_t ReflectionResolver::ResolveRipRelative(uintptr_t instr_addr, int disp_offset, int instr_len) const {
    if (!instr_addr) return 0;
    int32_t disp = 0;
    if (!Read(reinterpret_cast<const void*>(instr_addr + disp_offset), disp)) return 0;
    return static_cast<uintptr_t>(static_cast<int64_t>(instr_addr + instr_len) + static_cast<int64_t>(disp));
}

uintptr_t ReflectionResolver::FindPatternRange(const char* pattern, uintptr_t start, size_t size) const {
    if (!pattern || !start || size == 0) return 0;
    std::vector<int> bytes;
    const char* p = pattern;
    while (*p) {
        if (*p == ' ') {
            ++p;
            continue;
        }
        if (*p == '?') {
            bytes.push_back(-1);
            ++p;
            if (*p == '?') ++p;
        } else if (std::isxdigit(static_cast<unsigned char>(*p))) {
            char* next = nullptr;
            const unsigned long value = std::strtoul(p, &next, 16);
            if (next == p) break;
            bytes.push_back(static_cast<int>(value & 0xFF));
            p = next;
        } else {
            ++p;
        }
    }
    const size_t n = bytes.size();
    if (n == 0 || size < n) return 0;
    const auto* data = reinterpret_cast<const uint8_t*>(start);
    for (size_t i = 0; i <= size - n; ++i) {
        bool ok = true;
        for (size_t j = 0; j < n; ++j) {
            if (bytes[j] != -1 && data[i + j] != static_cast<uint8_t>(bytes[j])) {
                ok = false;
                break;
            }
        }
        if (ok) return start + i;
    }
    return 0;
}

uintptr_t ReflectionResolver::FindPattern(const char* pattern) const {
    if (!ImageBase_ || !ImageSize_) return 0;
    return FindPatternRange(pattern, ImageBase_, ImageSize_);
}

bool ReflectionResolver::IsObjectPointerPlausible(const UObject* obj) const {
    if (!obj) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj);
    if (addr < 0x10000 || (addr & 0x7) != 0) return false;
    if (!IsReadable(obj, sizeof(UObject))) return false;
    if (obj->InternalIndex < 0 || obj->InternalIndex > 50'000'000) return false;
    const uintptr_t vtable = reinterpret_cast<uintptr_t>(obj->VTable);
    if (vtable < ImageBase_ || vtable >= ImageBase_ + ImageSize_) return false;
    const uintptr_t cls = reinterpret_cast<uintptr_t>(obj->ClassPrivate);
    if (cls != 0 && !IsReadable(reinterpret_cast<const void*>(cls), 0x30)) return false;
    return true;
}

bool ReflectionResolver::IsValidObject(const UObject* obj) const {
    if (!obj || !IsObjectPointerPlausible(obj)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj);
    if (addr > kMaxReasonablePointer) return false;
    // When GObjects is known, the object must also sit at its own InternalIndex.
    if (GObjectsAddr_ && ObjectLayout_ != EObjectArrayLayout::Unknown) {
        const int32_t idx = obj->InternalIndex;
        if (idx < 0 || idx >= NumObjects()) return false;
        UObject* by_index = ObjectAt(idx);
        if (by_index && by_index != obj) return false;
    }
    return true;
}

bool ReflectionResolver::ProbeNamePool(uintptr_t addr) {
    if (!IsReadable(reinterpret_cast<const void*>(addr), 0x20)) return false;

    // --- FNamePool (UE 4.23+ / UE5): blocks[8192] pointers at +0x10 ---
    {
        uintptr_t blocks = 0;
        if (Read(reinterpret_cast<const void*>(addr + 0x10), blocks) && blocks > 0x10000 &&
            IsReadable(reinterpret_cast<const void*>(blocks), sizeof(void*))) {
            uintptr_t block0 = 0;
            if (Read(reinterpret_cast<const void*>(blocks), block0) && block0 &&
                IsReadable(reinterpret_cast<const void*>(block0), 0x400)) {
                // Validate a few entries in block 0 as printable names.
                int plausible = 0;
                for (uint32_t idx = 1; idx <= 24; ++idx) {
                    const uintptr_t entry = block0 + static_cast<uintptr_t>(idx) * 2;
                    uint16_t header = 0;
                    if (!Read(reinterpret_cast<const void*>(entry), header)) break;
                    const uint32_t len = header >> 6;
                    const bool wide = (header & 1) != 0;
                    if (len == 0 || len > 512) continue;
                    const uintptr_t text = entry + 2;
                    if (!IsReadable(reinterpret_cast<const void*>(text), wide ? len * 2 : len)) continue;
                    if (wide) {
                        ++plausible;
                    } else {
                        std::string candidate(reinterpret_cast<const char*>(text), len);
                        if (LooksLikeIdentifier(candidate)) ++plausible;
                    }
                }
                // Entry 0 is usually "None"; some builds start at 1, accept either.
                if (plausible >= 4) {
                    GNamesAddr_ = addr;
                    NameLayout_ = ENamePoolLayout::FNamePool;
                    return true;
                }
            }
        }
    }

    // --- Legacy TNameEntryArray (UE4 < 4.23) ---
    {
        uintptr_t level1 = 0;
        if (!Read(reinterpret_cast<const void*>(addr), level1) || level1 < 0x10000) return false;
        uintptr_t entries_direct = level1;
        uintptr_t entries_indirect = 0;
        const bool has_indirect =
            Read(reinterpret_cast<const void*>(level1), entries_indirect) && entries_indirect > 0x10000;
        for (int mode = 0; mode < 2; ++mode) {
            if (mode == 1 && !has_indirect) continue;
            uintptr_t entries = (mode == 0) ? entries_direct : entries_indirect;
            if (!entries || !IsReadable(reinterpret_cast<const void*>(entries), sizeof(void*))) continue;
            uintptr_t entry0 = 0;
            if (!Read(reinterpret_cast<const void*>(entries), entry0) || !entry0) continue;
            for (uint8_t off : {static_cast<uint8_t>(8), static_cast<uint8_t>(4), static_cast<uint8_t>(0)}) {
                if (!IsReadable(reinterpret_cast<const void*>(entry0 + off), 2)) continue;
                std::string name;
                for (size_t i = 0; i < 64; ++i) {
                    char c = 0;
                    if (!Read(reinterpret_cast<const void*>(entry0 + off + i), c) || c == 0) break;
                    name.push_back(c);
                }
                if (name == "None" || (name.size() >= 2 && LooksLikeIdentifier(name))) {
                    GNamesAddr_ = addr;
                    NameLayout_ = ENamePoolLayout::TNameEntryArray;
                    LegacyNameOffset_ = off;
                    return true;
                }
            }
        }
    }
    return false;
}

bool ReflectionResolver::ProbeObjectArray(uintptr_t addr) {
    if (!IsReadable(reinterpret_cast<const void*>(addr), 0x48)) return false;
    auto plausible_first = [&](uintptr_t items_or_chunk, bool chunked, int32_t num_elements) {
        if (chunked) {
            const int32_t chunks_needed = (num_elements + kChunkSize - 1) / kChunkSize;
            if (chunks_needed < 1 || chunks_needed > 512) return false;
            if (!IsReadable(reinterpret_cast<const void*>(items_or_chunk), static_cast<size_t>(chunks_needed) * 8)) return false;
        } else if (!IsReadable(reinterpret_cast<const void*>(items_or_chunk), sizeof(FUObjectItem) * 2)) {
            return false;
        }
        uintptr_t chunk = 0;
        if (!Read(reinterpret_cast<const void*>(items_or_chunk), chunk) || !chunk) return false;
        if (chunked && !IsReadable(reinterpret_cast<const void*>(chunk), sizeof(FUObjectItem) * 2)) return false;
        const uintptr_t first_item = chunked ? chunk : items_or_chunk;
        UObject* obj0 = nullptr;
        UObject* obj1 = nullptr;
        if (!Read(reinterpret_cast<const void*>(first_item), obj0) || !IsObjectPointerPlausible(obj0)) return false;
        if (!Read(reinterpret_cast<const void*>(first_item + sizeof(FUObjectItem)), obj1) ||
            !IsObjectPointerPlausible(obj1)) return false;
        // Real object slots at the start of the array have small internal indexes.
        if (obj0->InternalIndex > 4096 || obj1->InternalIndex > 4096) return false;
        return true;
    };
    for (uint32_t offset : {0x10u, 0x0u}) {
        const uintptr_t base = addr + offset;
        // UE4.25+/UE5 FChunkedFixedUObjectArray: Objects, MaxElements(+0x08),
        // NumElements(+0x0C), MaxChunks(+0x10), NumChunks(+0x14).
        for (uint32_t num_off : {0x0Cu, 0x14u}) {
            const uint32_t max_off = (num_off == 0x0Cu) ? 0x08u : 0x10u;
            uintptr_t ptr = 0;
            int32_t max_elements = 0, num_elements = 0;
            if (!Read(reinterpret_cast<const void*>(base), ptr) || ptr <= 0x10000) continue;
            if (!Read(reinterpret_cast<const void*>(base + max_off), max_elements) ||
                !Read(reinterpret_cast<const void*>(base + num_off), num_elements)) continue;
            if (max_elements < 1000 || max_elements > 50'000'000 || num_elements <= 0 ||
                num_elements > max_elements) continue;
            if (!plausible_first(ptr, true, num_elements)) continue;
            GObjectsAddr_ = addr;
            ObjectLayout_ = EObjectArrayLayout::Chunked64k;
            ObjectArrayOffset_ = offset;
            ObjectCountOffset_ = static_cast<uint8_t>(num_off);
            return true;
        }
        // Legacy contiguous layout (UE4 <= 4.24): FUObjectItem* Objects;
        // int32 MaxElements; int32 NumElements.
        {
            uintptr_t items = 0;
            int32_t max_elements = 0, num_elements = 0;
            if (Read(reinterpret_cast<const void*>(base), items) && items > 0x10000 &&
                Read(reinterpret_cast<const void*>(base + 0x08), max_elements) &&
                Read(reinterpret_cast<const void*>(base + 0x0C), num_elements) &&
                max_elements >= 1000 && max_elements <= 50'000'000 && num_elements > 0 &&
                num_elements <= max_elements && plausible_first(items, false, num_elements)) {
                GObjectsAddr_ = addr;
                ObjectLayout_ = EObjectArrayLayout::LegacyContiguous;
                ObjectArrayOffset_ = offset;
                ObjectCountOffset_ = 0x0C;
                return true;
            }
        }
    }
    return false;
}

bool ReflectionResolver::LooksLikeProcessEvent(uintptr_t addr) const {
    if (!addr) return false;
    if ((addr & 0x1) != 0) return false;
    uint8_t code[16]{};
    if (!IsExecutable(reinterpret_cast<const void*>(addr), sizeof(code))) return false;
    if (!ReadBytes(reinterpret_cast<const void*>(addr), code, sizeof(code))) return false;
    // ProcessEvent prologues across UE4.16-UE5.5: register pushes or the
    // mov [rsp+..]/mov rax,rsp frame setup used by newer builds.
    const bool push_prologue = code[0] == 0x40 && code[1] == 0x55 && code[2] == 0x56;
    const bool mov_prologue = code[0] == 0x48 && code[1] == 0x89 && code[2] == 0x5C;
    const bool mov_rax_prologue = code[0] == 0x48 && code[1] == 0x8B && code[2] == 0xC4;
    const bool mov_rbx_prologue = code[0] == 0x4C && code[1] == 0x8B && code[2] == 0xDC;
    return push_prologue || mov_prologue || mov_rax_prologue || mov_rbx_prologue;
}

bool ReflectionResolver::ProbeProcessEvent(uintptr_t addr) {
    if (!LooksLikeProcessEvent(addr)) return false;
    ProcessEventAddr_ = addr;
    return true;
}

void ReflectionResolver::LogProcessEvent(const std::string& message) const {
    const std::string line = "[ProjectR][ProcessEvent] " + message;
#ifndef PROJECTR_SYNTAX_CHECK
    OutputDebugStringA((line + "\n").c_str());
#endif
    std::fprintf(stderr, "%s\n", line.c_str());
}

bool ReflectionResolver::ValidateProcessEventPointer(uintptr_t addr) const {
    if (!addr || (addr & 0x1) != 0) return false;
#ifdef PROJECTR_SYNTAX_CHECK
    return LooksLikeProcessEvent(addr);
#else
    if (!IsExecutable(reinterpret_cast<const void*>(addr), 16)) return false;
    if (IsBadReadPtr(reinterpret_cast<LPCVOID>(addr), 1)) return false;
    return LooksLikeProcessEvent(addr);
#endif
}

bool ReflectionResolver::ValidateAndResolveProcessEvent(int32_t hint_index) {
    int32_t hint = hint_index;
    if (hint < 0) {
        if (const char* env = std::getenv("PROJECTR_PE_VTABLE_INDEX")) {
            char* end = nullptr;
            const long parsed = std::strtol(env, &end, 10);
            if (end && end != env && parsed >= 0 && parsed < 4096) {
                hint = static_cast<int32_t>(parsed);
            }
        }
    }
    if (hint < 0) hint = 66; // UE4.25 / Chapter 2 Season 3 default hint.

    // 1. Primary path: keep the configured/scanned pointer when it is valid.
    if (ProcessEventAddr_ && ValidateProcessEventPointer(ProcessEventAddr_)) {
        {
            std::lock_guard<std::mutex> lock(ProcessEventMutex_);
            ProcessEventValidated_ = true;
            ProcessEventVtableIndex_ = hint;
            ProcessEventResolveTime_ = std::chrono::steady_clock::now();
            ProcessEventVerified_ = false;
            ProcessEventWarningEmitted_ = false;
            ObservedProcessEventFunctions_.clear();
        }
        LogProcessEvent("validated scanned pointer at 0x" + [&] {
            char b[32]{};
            std::snprintf(b, sizeof(b), "%llX", static_cast<unsigned long long>(ProcessEventAddr_));
            return std::string(b);
        }() + " (vtable hint " + std::to_string(hint) + ")");
        return true;
    }

    // 2. Fallback path: guarded probe of adjacent vtable slots then 58..78.
    std::vector<int32_t> indices;
    auto add_index = [&indices](int32_t index) {
        if (index < 0 || index >= 4096) return;
        if (std::find(indices.begin(), indices.end(), index) == indices.end()) {
            indices.push_back(index);
        }
    };
    add_index(hint);
    for (int32_t delta = 1; delta <= 4; ++delta) {
        add_index(hint - delta);
        add_index(hint + delta);
    }
    for (int32_t idx = 58; idx <= 78; ++idx) add_index(idx);

    const int32_t object_count = std::min<int32_t>(NumObjects(), 64);
    for (int32_t obj_index = 0; obj_index < object_count; ++obj_index) {
        const UObject* obj = ObjectAt(obj_index);
        if (!obj) continue;
        void** vtable = nullptr;
        if (!Read(reinterpret_cast<const void*>(reinterpret_cast<uintptr_t>(obj) + offsetof(UObject, VTable)), vtable) || !vtable) {
            continue;
        }
        if (!IsReadable(vtable, sizeof(void*) * 2)) continue;
        for (int32_t slot : indices) {
            const void* slot_addr = reinterpret_cast<const void*>(reinterpret_cast<uintptr_t>(vtable) + static_cast<uintptr_t>(slot) * sizeof(void*));
            if (!IsReadable(slot_addr, sizeof(void*))) break;
            void* candidate = nullptr;
            if (!Read(slot_addr, candidate) || !candidate) continue;
            const uintptr_t addr = reinterpret_cast<uintptr_t>(candidate);
            if (!ValidateProcessEventPointer(addr)) continue;
            ProcessEventAddr_ = addr;
            {
                std::lock_guard<std::mutex> lock(ProcessEventMutex_);
                ProcessEventValidated_ = true;
                ProcessEventVtableIndex_ = slot;
                ProcessEventResolveTime_ = std::chrono::steady_clock::now();
                ProcessEventVerified_ = false;
                ProcessEventWarningEmitted_ = false;
                ObservedProcessEventFunctions_.clear();
            }
            LogProcessEvent("signature scan missed; resolved adjacent vtable slot " + std::to_string(slot) + " at 0x" + [&] {
                char b[32]{};
                std::snprintf(b, sizeof(b), "%llX", static_cast<unsigned long long>(addr));
                return std::string(b);
            }());
            return true;
        }
    }

    ProcessEventAddr_ = 0;
    {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        ProcessEventValidated_ = false;
        ProcessEventVtableIndex_ = -1;
    }
    LogProcessEvent("WARNING: no valid ProcessEvent pointer found (signature scan and vtable slots " + std::to_string(hint) + " +-4 / 58..78 failed)");
    return false;
}

bool ReflectionResolver::IsProcessEventValidated() const {
    std::lock_guard<std::mutex> lock(ProcessEventMutex_);
    return ProcessEventValidated_ && ProcessEventAddr_ != 0 && ValidateProcessEventPointer(ProcessEventAddr_);
}

void ReflectionResolver::RecordObservedProcessEventFunction(const std::string& function_name) const {
    if (function_name.empty()) return;
    int count = 0;
    {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        if (!ProcessEventValidated_) return;
        if (std::find(ObservedProcessEventFunctions_.begin(), ObservedProcessEventFunctions_.end(), function_name) !=
            ObservedProcessEventFunctions_.end()) {
            return;
        }
        if (ObservedProcessEventFunctions_.size() >= 3) return;
        ObservedProcessEventFunctions_.push_back(function_name);
        count = static_cast<int>(ObservedProcessEventFunctions_.size());
        ProcessEventVerified_ = true;
    }
    LogProcessEvent("observed UFunction " + std::to_string(count) + "/3: " + function_name);
    if (count == 1) {
        LogProcessEvent("hook VERIFIED (first valid UFunction: " + function_name + ")");
    } else if (count == 3) {
        LogProcessEvent("hook VERIFIED with 3 distinct UFunction names");
    }
}

void ReflectionResolver::TickProcessEventVerification() {
    bool should_warn = false;
    uintptr_t addr = 0;
    {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        if (ProcessEventValidated_ && !ProcessEventVerified_ && !ProcessEventWarningEmitted_ &&
            ProcessEventResolveTime_.time_since_epoch().count() != 0 &&
            std::chrono::steady_clock::now() - ProcessEventResolveTime_ >= std::chrono::seconds(15)) {
            ProcessEventWarningEmitted_ = true;
            should_warn = true;
            addr = ProcessEventAddr_;
        }
    }
    if (should_warn) {
        char b[32]{};
        std::snprintf(b, sizeof(b), "0x%llX", static_cast<unsigned long long>(addr));
        LogProcessEvent(std::string("WARNING: ProcessEvent resolved at ") + b +
                        " but no valid UFunction was observed within the 15s startup window; verify the vtable index/build");
    }
}

std::string ReflectionResolver::ProcessEventHookState() const {
    std::lock_guard<std::mutex> lock(ProcessEventMutex_);
    if (!ProcessEventValidated_) return "unresolved";
    if (ProcessEventVerified_) return "verified";
    if (ProcessEventWarningEmitted_) return "warning_no_ufunction";
    return "resolved_waiting";
}

bool ReflectionResolver::ProbeVersionFamily() {
    if (NameLayout_ == ENamePoolLayout::TNameEntryArray ||
        ObjectLayout_ == EObjectArrayLayout::LegacyContiguous) {
        VersionFamily_ = EUeVersionFamily::Ue4Legacy;
        return true;
    }
    if (ObjectLayout_ == EObjectArrayLayout::Chunked64k) {
        // UE5 added double-precision LWC script structs such as Vector3d.
        if (FindObjectFast("Vector3d") != nullptr) {
            VersionFamily_ = EUeVersionFamily::Ue5Early;
        } else {
            VersionFamily_ = EUeVersionFamily::Ue4Late;
        }
        return true;
    }
    VersionFamily_ = EUeVersionFamily::Unknown;
    return false;
}

bool ReflectionResolver::InitializeRuntime() {
    if (Initialized_) return true;
    GObjectsAddr_ = 0;
    GNamesAddr_ = 0;
    ProcessEventAddr_ = 0;
    {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        ProcessEventVtableIndex_ = -1;
        ProcessEventValidated_ = false;
        ProcessEventVerified_ = false;
        ProcessEventWarningEmitted_ = false;
        ObservedProcessEventFunctions_.clear();
        ProcessEventResolveTime_ = {};
    }
    ObjectLayout_ = EObjectArrayLayout::Unknown;
    NameLayout_ = ENamePoolLayout::Unknown;
    ObjectArrayOffset_ = 0;
    ObjectCountOffset_ = 0x0C;
    {
        std::lock_guard<std::mutex> lock(g_cache_mutex);
        NameCache_.clear();
    }

    HMODULE mod = GetModuleHandleW(nullptr);
    if (!mod) return false;
    const uintptr_t base = reinterpret_cast<uintptr_t>(mod);
    auto* dos = reinterpret_cast<PIMAGE_DOS_HEADER>(base);
    if (!dos || dos->e_magic != IMAGE_DOS_SIGNATURE) return false;
    auto* nt = reinterpret_cast<PIMAGE_NT_HEADERS64>(base + dos->e_lfanew);
    if (!nt || nt->Signature != IMAGE_NT_SIGNATURE) return false;
    ImageBase_ = base;
    ImageSize_ = nt->OptionalHeader.SizeOfImage;

    // ----- 1. GNames / FNamePool (all known signatures, newest first) -----
    const char* gnames_patterns[] = {
        "48 8D 0D ? ? ? ? E8 ? ? ? ? C6 05 ? ? ? ? 01", // UE4.23+ FNamePool init
        "48 8D 0D ? ? ? ? E8 ? ? ? ? 48 8D 0D ? ? ? ? E9", // UE5 FNamePool init
        "48 8B 05 ? ? ? ? 48 85 C0 75 5F",               // UE4.23-4.27 pool access
        "48 8B 0D ? ? ? ? 48 85 C9 74 ? 48 8B 01",        // generic pool/name access
        "48 8D 35 ? ? ? ? 48 8B 0D ? ? ? ? 48 85 C9",     // legacy TNameEntryArray init
        "48 8B 05 ? ? ? ? 48 8B 0C C8 8B 04 81",          // legacy entry fetch
    };
    for (const char* pat : gnames_patterns) {
        uintptr_t cursor = ImageBase_;
        uintptr_t remaining = ImageSize_;
        for (int attempt = 0; attempt < 6 && remaining > 0x40; ++attempt) {
            const uintptr_t hit = FindPatternRange(pat, cursor, static_cast<size_t>(remaining));
            if (!hit) break;
            uintptr_t candidate = ResolveRipRelative(hit, 3, 7);
            if (candidate && ProbeNamePool(candidate)) break;
            const uintptr_t next = hit + 1;
            remaining -= static_cast<uintptr_t>(next - cursor);
            cursor = next;
        }
        if (NameLayout_ != ENamePoolLayout::Unknown) break;
    }

    // ----- 2. GObjects (chunked for 4.25+/UE5, contiguous for legacy UE4) -----
    const char* gobjects_patterns[] = {
        "48 8B 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1",      // UE4.25 - UE5.3 / 5.4 chunked helper
        "48 8B 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1 EB 03",
        "48 8B 0D ? ? ? ? 48 8B 0C C8 48 8D 04 D1",      // rcx variant
        "48 8D 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1",      // lea rax variant
        "48 8B 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1 49",   // tail variant
        "48 8B 05 ? ? ? ? 8B 48 ? 39 48",                // legacy FUObjectArray access
        "48 8B 0D ? ? ? ? 8B 41 ? 39 41",                // legacy rcx variant
    };
    for (const char* pat : gobjects_patterns) {
        uintptr_t cursor = ImageBase_;
        uintptr_t remaining = ImageSize_;
        for (int attempt = 0; attempt < 12 && remaining > 0x40; ++attempt) {
            const uintptr_t hit = FindPatternRange(pat, cursor, static_cast<size_t>(remaining));
            if (!hit) break;
            uintptr_t candidate = ResolveRipRelative(hit, 3, 7);
            if (candidate && ProbeObjectArray(candidate)) break;
            const uintptr_t next = hit + 1;
            remaining -= static_cast<uintptr_t>(next - cursor);
            cursor = next;
        }
        if (ObjectLayout_ != EObjectArrayLayout::Unknown) break;
    }

    // ----- 3. ProcessEvent -----
    const char* process_event_patterns[] = {
        "40 55 56 57 41 54 41 55 41 56 41 57 48 81 EC", // UE4.25+ / UE5 push prologue
        "40 55 56 57 41 54 41 55 41 56 41 57 48 83 EC",
        "48 89 5C 24 ? 48 89 6C 24 ? 48 89 74 24 ? 57 41 56 41 57 48 83 EC", // UE4.27/UE5 mov prologue
        "48 8B C4 48 89 58 08 48 89 70 10 48 89 78 18 55 41 54 41 55", // UE5.3+ frame prologue
        "4C 8B DC 49 89 5B 08 49 89 6B 10 49 89 73 18", // UE5.4+ rbx frame prologue
        "40 55 56 41 54 41 55 41 56 41 57 48 8D",       // shorter prologue fallback
    };
    for (const char* pat : process_event_patterns) {
        uintptr_t cursor = ImageBase_;
        uintptr_t remaining = ImageSize_;
        for (int attempt = 0; attempt < 8 && remaining > 0x40; ++attempt) {
            const uintptr_t hit = FindPatternRange(pat, cursor, static_cast<size_t>(remaining));
            if (!hit) break;
            if (ProbeProcessEvent(hit)) {
                ProcessEventAddr_ = hit;
                break;
            }
            const uintptr_t next = hit + 1;
            remaining -= static_cast<uintptr_t>(next - cursor);
            cursor = next;
        }
        if (ProcessEventAddr_) break;
    }
    // Validate the scanned pointer, or probe adjacent vtable slots if the
    // signature scan missed on this build (for example v13.40 / UE 4.25).
    ValidateAndResolveProcessEvent();

    const bool ready = ObjectLayout_ != EObjectArrayLayout::Unknown && NameLayout_ != ENamePoolLayout::Unknown;
    Initialized_ = ready;
    if (ready && GNamesAddr_) {
        ProbeVersionFamily();
    }
    return ready;
}

std::string ReflectionResolver::ReflectionStatusJson() const {
    const char* object_layout = "unknown";
    switch (ObjectLayout_) {
        case EObjectArrayLayout::LegacyContiguous: object_layout = "legacyContiguous"; break;
        case EObjectArrayLayout::Chunked64k: object_layout = "chunked64k"; break;
        default: break;
    }
    const char* name_layout = "unknown";
    switch (NameLayout_) {
        case ENamePoolLayout::TNameEntryArray: name_layout = "tNameEntryArray"; break;
        case ENamePoolLayout::FNamePool: name_layout = "fNamePool"; break;
        default: break;
    }
    const char* family = "unknown";
    switch (VersionFamily_) {
        case EUeVersionFamily::Ue4Legacy: family = "ue4Legacy"; break;
        case EUeVersionFamily::Ue4Late: family = "ue4Late"; break;
        case EUeVersionFamily::Ue5Early: family = "ue5Early"; break;
        case EUeVersionFamily::Ue5Modern: family = "ue5Modern"; break;
        default: break;
    }
    int32_t pe_index = -1;
    {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        pe_index = ProcessEventVtableIndex_;
    }
    const std::string pe_state = ProcessEventHookState();
    const bool pe_validated = IsProcessEventValidated();
    char buf[768]{};
    std::snprintf(
        buf, sizeof(buf),
        "{\"initialized\":%s,\"imageBase\":\"0x%llX\",\"imageSize\":%llu,\"gObjects\":\"0x%llX\",\"gNames\":\"0x%llX\",\"processEvent\":\"0x%llX\",\"processEventReady\":%s,\"processEventValidated\":%s,\"processEventVtableIndex\":%d,\"processEventHookState\":\"%s\",\"objectLayout\":\"%s\",\"nameLayout\":\"%s\",\"versionFamily\":\"%s\",\"objectCount\":%d,\"objectCountOffset\":%u}",
        Initialized_ ? "true" : "false",
        static_cast<unsigned long long>(ImageBase_),
        static_cast<unsigned long long>(ImageSize_),
        static_cast<unsigned long long>(GObjectsAddr_),
        static_cast<unsigned long long>(GNamesAddr_),
        static_cast<unsigned long long>(ProcessEventAddr_),
        ProcessEventAddr_ ? "true" : "false", pe_validated ? "true" : "false", pe_index,
        pe_state.c_str(), object_layout, name_layout, family, NumObjects(),
        static_cast<unsigned>(ObjectCountOffset_));
    return std::string(buf);
}

// ---------------------------------------------------------------------------
// Name resolution
// ---------------------------------------------------------------------------

std::string ReflectionResolver::DecodeNamePoolEntry(uint32_t name_index) const {
    if (!GNamesAddr_ || name_index == 0 || name_index > static_cast<uint32_t>(kMaxNameIndex)) return "";
    const uint32_t block = name_index >> 16;
    const uint32_t offset = name_index & 0xFFFF;
    uintptr_t blocks_ptr = 0;
    if (!Read(reinterpret_cast<const void*>(GNamesAddr_ + 0x10), blocks_ptr) || !blocks_ptr) return "";
    uintptr_t block_ptr = 0;
    if (!Read(reinterpret_cast<const void*>(blocks_ptr + static_cast<uintptr_t>(block) * sizeof(void*)), block_ptr) ||
        !block_ptr) {
        return "";
    }
    const uintptr_t entry = block_ptr + static_cast<uintptr_t>(offset) * 2;
    uint16_t header = 0;
    if (!Read(reinterpret_cast<const void*>(entry), header)) return "";
    const uint32_t len = header >> 6;
    const bool wide = (header & 1) != 0;
    if (len == 0 || len > 512) return "";
    const uintptr_t text = entry + 2;
    if (!IsReadable(reinterpret_cast<const void*>(text), wide ? static_cast<size_t>(len) * 2 : len)) return "";
    std::string out;
    out.reserve(len);
    if (wide) {
        for (uint32_t i = 0; i < len; ++i) {
            uint16_t ch = 0;
            if (!Read(reinterpret_cast<const void*>(text + static_cast<uintptr_t>(i) * 2), ch)) break;
            AppendUtf8(out, ch);
        }
    } else {
        out.assign(reinterpret_cast<const char*>(text), len);
    }
    while (!out.empty() && out.back() == '\0') out.pop_back();
    return LooksLikeIdentifier(out) ? out : "";
}

std::string ReflectionResolver::DecodeLegacyNameEntry(uint32_t name_index) const {
    if (!GNamesAddr_ || name_index > 4'000'000) return "";
    uintptr_t entries = 0;
    if (!Read(reinterpret_cast<const void*>(GNamesAddr_), entries) || !entries) return "";
    uintptr_t entry = 0;
    if (!Read(reinterpret_cast<const void*>(entries + static_cast<uintptr_t>(name_index) * sizeof(void*)), entry) ||
        !entry) {
        return "";
    }
    std::string out;
    for (size_t i = 0; i < 512; ++i) {
        char c = 0;
        if (!Read(reinterpret_cast<const void*>(entry + LegacyNameOffset_ + i), c) || c == 0) break;
        out.push_back(c);
    }
    return LooksLikeIdentifier(out) ? out : "";
}

std::string ReflectionResolver::ResolveFName(const FName& name) const {
    if (name.ComparisonIndex <= 0) return "";
    std::string base;
    if (NameLayout_ == ENamePoolLayout::FNamePool) {
        base = DecodeNamePoolEntry(static_cast<uint32_t>(name.ComparisonIndex));
    } else if (NameLayout_ == ENamePoolLayout::TNameEntryArray) {
        base = DecodeLegacyNameEntry(static_cast<uint32_t>(name.ComparisonIndex));
    }
    if (base.empty()) return "";
    if (name.Number > 0) {
        return base + "_" + std::to_string(name.Number - 1);
    }
    return base;
}

std::string ReflectionResolver::GetObjectName(const UObject* obj) const {
    if (!obj || !IsReadable(obj, sizeof(UObject))) return "";
    return ResolveFName(obj->NamePrivate);
}

std::string ReflectionResolver::GetClassName(const UObject* obj) const {
    if (!obj || !IsReadable(obj, sizeof(UObject)) || !obj->ClassPrivate) return "";
    return GetObjectName(obj->ClassPrivate);
}

UObject* ReflectionResolver::GetOuter(const UObject* obj) const {
    if (!obj) return nullptr;
    UObject* outer = nullptr;
    Read(reinterpret_cast<const void*>(reinterpret_cast<uintptr_t>(obj) + offsetof(UObject, OuterPrivate)), outer);
    return outer;
}

UObject* ReflectionResolver::GetClass(const UObject* obj) const {
    if (!obj) return nullptr;
    return obj->ClassPrivate;
}

std::string ReflectionResolver::GetObjectPath(const UObject* obj) const {
    if (!obj) return "";
    std::vector<std::string> parts;
    const UObject* cur = obj;
    for (int depth = 0; depth < 64 && cur; ++depth) {
        std::string name = GetObjectName(cur);
        if (name.empty()) break;
        parts.push_back(name);
        cur = GetOuter(cur);
    }
    std::string out;
    for (auto it = parts.rbegin(); it != parts.rend(); ++it) {
        if (!out.empty()) out.push_back('.');
        out += *it;
    }
    return out;
}

// ---------------------------------------------------------------------------
// Object array access
// ---------------------------------------------------------------------------

int32_t ReflectionResolver::NumObjects() const {
    if (!GObjectsAddr_ || ObjectLayout_ == EObjectArrayLayout::Unknown) return 0;
    const uintptr_t base = GObjectsAddr_ + ObjectArrayOffset_;
    int32_t count = 0;
    Read(reinterpret_cast<const void*>(base + ObjectCountOffset_), count);
    return count > 0 && count <= 50'000'000 ? count : 0;
}

UObject* ReflectionResolver::ObjectAt(int32_t index) const {
    if (index < 0 || index >= NumObjects()) return nullptr;
    const uintptr_t base = GObjectsAddr_ + ObjectArrayOffset_;
    if (ObjectLayout_ == EObjectArrayLayout::Chunked64k) {
        uintptr_t chunks = 0;
        if (!Read(reinterpret_cast<const void*>(base), chunks) || !chunks) return nullptr;
        const int32_t chunk_index = index / kChunkSize;
        const int32_t within = index % kChunkSize;
        const uintptr_t table_entry = chunks + static_cast<uintptr_t>(chunk_index) * sizeof(void*);
        if (!IsReadable(reinterpret_cast<const void*>(table_entry), sizeof(void*))) return nullptr;
        uintptr_t chunk = 0;
        if (!Read(reinterpret_cast<const void*>(table_entry), chunk) || !chunk) {
            return nullptr;
        }
        const uintptr_t item_addr = chunk + static_cast<uintptr_t>(within) * sizeof(FUObjectItem);
        if (!IsReadable(reinterpret_cast<const void*>(item_addr), sizeof(FUObjectItem))) return nullptr;
        UObject* obj = nullptr;
        Read(reinterpret_cast<const void*>(item_addr), obj);
        return obj;
    }
    uintptr_t items = 0;
    if (!Read(reinterpret_cast<const void*>(base), items) || !items) return nullptr;
    const uintptr_t item_addr = items + static_cast<uintptr_t>(index) * sizeof(FUObjectItem);
    if (!IsReadable(reinterpret_cast<const void*>(item_addr), sizeof(FUObjectItem))) return nullptr;
    UObject* obj = nullptr;
    Read(reinterpret_cast<const void*>(item_addr), obj);
    return obj;
}

UObject* ReflectionResolver::FindObjectFast(const std::string& name) const {
    if (name.empty() || ObjectLayout_ == EObjectArrayLayout::Unknown) return nullptr;
    const int32_t count = NumObjects();
    for (int32_t i = 0; i < count; ++i) {
        UObject* obj = ObjectAt(i);
        if (!obj) continue;
        if (GetObjectName(obj) == name) return obj;
    }
    return nullptr;
}

UObject* ReflectionResolver::FindObject(const std::string& name_or_path) const {
    if (name_or_path.empty()) return nullptr;
    {
        std::lock_guard<std::mutex> lock(g_cache_mutex);
        if (auto it = NameCache_.find(name_or_path); it != NameCache_.end()) {
            if (IsObjectPointerPlausible(it->second)) return it->second;
            NameCache_.erase(it);
        }
    }
    UObject* result = nullptr;
    const int32_t count = NumObjects();
    for (int32_t i = 0; i < count && !result; ++i) {
        UObject* obj = ObjectAt(i);
        if (!obj || !IsReadable(obj, sizeof(UObject))) continue;
        const std::string obj_name = GetObjectName(obj);
        if (obj_name.empty()) continue;
        if (obj_name == name_or_path) {
            result = obj;
            break;
        }
        if (obj_name.size() == name_or_path.size() + 9 &&
            obj_name.compare(0, 9, "Default__") == 0 &&
            obj_name.compare(9, std::string::npos, name_or_path) == 0) {
            result = obj;
            break;
        }
        if (name_or_path.find('.') != std::string::npos) {
            const std::string path = GetObjectPath(obj);
            if (path == name_or_path || EndsWithIgnoreCase(path, name_or_path)) {
                result = obj;
                break;
            }
        }
    }
    if (result) {
        std::lock_guard<std::mutex> lock(g_cache_mutex);
        if (NameCache_.size() > 4096) NameCache_.clear();
        NameCache_[name_or_path] = result;
    }
    return result;
}

std::vector<UObject*> ReflectionResolver::FindObjectsByClass(const std::string& class_name,
                                                             size_t max_results) const {
    std::vector<UObject*> out;
    if (class_name.empty()) return out;
    const int32_t count = NumObjects();
    for (int32_t i = 0; i < count && out.size() < max_results; ++i) {
        UObject* obj = ObjectAt(i);
        if (!obj || !IsReadable(obj, sizeof(UObject)) || !obj->ClassPrivate) continue;
        if (GetObjectName(obj->ClassPrivate) == class_name) out.push_back(obj);
    }
    return out;
}

void ReflectionResolver::ForEachObject(
    const std::function<void(UObject*, const std::string&)>& visitor) const {
    if (!visitor) return;
    const int32_t count = NumObjects();
    for (int32_t i = 0; i < count; ++i) {
        UObject* obj = ObjectAt(i);
        if (!obj || !IsReadable(obj, sizeof(UObject)) || !obj->ClassPrivate) continue;
        const std::string cls = GetObjectName(obj->ClassPrivate);
        if (cls.empty()) continue;
        visitor(obj, cls);
    }
}

UObject* ReflectionResolver::FindClass(const std::string& class_name) const {
    const int32_t count = NumObjects();
    for (int32_t i = 0; i < count; ++i) {
        UObject* obj = ObjectAt(i);
        if (!obj || !IsReadable(obj, sizeof(UObject)) || !obj->ClassPrivate) continue;
        if (GetObjectName(obj->ClassPrivate) != "Class") continue;
        if (GetObjectName(obj) == class_name) return obj;
    }
    return nullptr;
}

bool ReflectionResolver::IsA(const UObject* obj, const std::string& class_name) const {
    if (!obj) return false;
    const UObject* cls = obj->ClassPrivate;
    for (int depth = 0; depth < 64 && cls; ++depth) {
        if (EqualsIgnoreCase(GetObjectName(cls), class_name)) return true;
        cls = GetSuperStruct(cls);
    }
    return false;
}

UObject* ReflectionResolver::GetWorld() const {
    const auto worlds = FindObjectsByClass("World", 64);
    for (UObject* world : worlds) {
        const std::string name = GetObjectName(world);
        if (name.empty() || name == "World" || name.rfind("Default__", 0) == 0) continue;
        return world;
    }
    return nullptr;
}

// ---------------------------------------------------------------------------
// UStruct / UFunction / property reflection
// ---------------------------------------------------------------------------

uintptr_t ReflectionResolver::SuperStructField(const UObject* struct_obj) const {
    const uintptr_t base = reinterpret_cast<uintptr_t>(struct_obj);
    uintptr_t ptr = 0;
    if (Read(reinterpret_cast<const void*>(base + 0x30), ptr)) return ptr;
    return 0;
}

uintptr_t ReflectionResolver::ChildrenField(const UObject* struct_obj) const {
    const uintptr_t base = reinterpret_cast<uintptr_t>(struct_obj);
    uintptr_t ptr = 0;
    if (Read(reinterpret_cast<const void*>(base + 0x38), ptr)) return ptr;
    return 0;
}

uintptr_t ReflectionResolver::ChildPropertiesField(const UObject* struct_obj) const {
    // UE4.25+ / UE5: FField* ChildProperties lives after Children. Legacy UStruct
    // has PropertiesSize (a small int) there, which fails the pointer sanity check.
    const uintptr_t base = reinterpret_cast<uintptr_t>(struct_obj);
    uintptr_t ptr = 0;
    if (!Read(reinterpret_cast<const void*>(base + 0x40), ptr)) return 0;
    if (ptr < 0x10000 || ptr > kMaxReasonablePointer || (ptr & 0x7) != 0) return 0;
    if (!IsReadable(reinterpret_cast<const void*>(ptr), 0x28)) return 0;
    return ptr;
}

UObject* ReflectionResolver::GetSuperStruct(const UObject* struct_obj) const {
    if (!struct_obj) return nullptr;
    const uintptr_t ptr = SuperStructField(struct_obj);
    if (!ptr || !IsReadable(reinterpret_cast<const void*>(ptr), sizeof(FName))) return nullptr;
    return reinterpret_cast<UObject*>(ptr);
}

bool ReflectionResolver::ReadPropertyMeta(uintptr_t field, bool legacy_uproperty, PropertyInfo& out) const {
    if (!field || !IsReadable(reinterpret_cast<const void*>(field), 0x28)) return false;
    if (legacy_uproperty) {
        auto* obj = reinterpret_cast<const UObject*>(field);
        const std::string cls = GetClassName(obj);
        if (!EndsWithIgnoreCase(cls, "Property")) return false;
        const std::string name = GetObjectName(obj);
        if (name.empty()) return false;
        int32_t size = 0;
        int32_t offset = 0;
        if (!Read(reinterpret_cast<const void*>(field + 0x34), size)) return false;
        if (!Read(reinterpret_cast<const void*>(field + 0x4C), offset)) return false;
        if (offset < 0 || offset > 0x100000 || size < 0 || size > 0x100000) return false;
        out.Name = name;
        out.Offset = offset;
        out.Size = size;
        out.IsLegacyUProperty = true;
        return true;
    }
    // FField layout (UE4.25+ / UE5):
    //   +0x08 FFieldClass* ClassPrivate, +0x18 FField* Next, +0x20 FName NamePrivate
    // FProperty adds: +0x2C ElementSize, +0x3C Offset_Internal
    uintptr_t class_ptr = 0;
    if (!Read(reinterpret_cast<const void*>(field + 0x08), class_ptr)) return false;
    if (class_ptr < 0x10000 || !IsReadable(reinterpret_cast<const void*>(class_ptr), sizeof(FName))) return false;
    FName class_name{};
    Read(reinterpret_cast<const void*>(class_ptr), class_name);
    const std::string cls = ResolveFName(class_name);
    if (!EndsWithIgnoreCase(cls, "Property")) return false;
    FName name{};
    if (!Read(reinterpret_cast<const void*>(field + 0x20), name)) return false;
    const std::string prop_name = ResolveFName(name);
    if (prop_name.empty()) return false;
    int32_t size = 0;
    int32_t offset = 0;
    if (!Read(reinterpret_cast<const void*>(field + 0x2C), size)) return false;
    if (!Read(reinterpret_cast<const void*>(field + 0x3C), offset)) return false;
    if (offset < 0 || offset > 0x200000 || size < 0 || size > 0x200000) return false;
    out.Name = prop_name;
    out.Offset = offset;
    out.Size = size;
    out.IsLegacyUProperty = false;
    return true;
}

std::vector<PropertyInfo> ReflectionResolver::ListProperties(const UObject* struct_or_function) const {
    std::vector<PropertyInfo> out;
    if (!struct_or_function || !IsReadable(struct_or_function, 0x50)) return out;

    // 1. FField chain (UE4.25+ / UE5).
    uintptr_t child = ChildPropertiesField(struct_or_function);
    if (child) {
        std::unordered_set<uintptr_t> visited;
        for (int guard = 0; guard < 8192 && child; ++guard) {
            if (!visited.insert(child).second) break;
            PropertyInfo info;
            if (ReadPropertyMeta(child, false, info)) {
                out.push_back(info);
            } else if (out.empty()) {
                // Not an FField chain after all; fall through to legacy walk.
                break;
            }
            uintptr_t next = 0;
            if (!Read(reinterpret_cast<const void*>(child + 0x18), next)) break;
            child = next;
        }
        if (!out.empty()) return out;
    }

    // 2. Legacy UField chain (UE4.16 - 4.24). Properties are UObjects linked by UField::Next at +0x28.
    uintptr_t field = ChildrenField(struct_or_function);
    std::unordered_set<uintptr_t> visited;
    for (int guard = 0; guard < 8192 && field; ++guard) {
        if (!visited.insert(field).second) break;
        PropertyInfo info;
        if (ReadPropertyMeta(field, true, info)) {
            out.push_back(info);
        }
        uintptr_t next = 0;
        if (!Read(reinterpret_cast<const void*>(field + 0x28), next)) break;
        field = next;
    }
    return out;
}

bool ReflectionResolver::FindProperty(const UObject* struct_or_function, const std::string& prop_name,
                                      PropertyInfo& out) const {
    if (!struct_or_function || prop_name.empty()) return false;
    const UObject* cur = struct_or_function;
    for (int depth = 0; depth < 64 && cur; ++depth) {
        for (const PropertyInfo& info : ListProperties(cur)) {
            if (EqualsIgnoreCase(info.Name, prop_name)) {
                out = info;
                return true;
            }
        }
        // Functions carry their own parameter properties only; no super walk needed.
        if (EqualsIgnoreCase(GetClassName(cur), "Function")) break;
        cur = GetSuperStruct(cur);
    }
    return false;
}

UObject* ReflectionResolver::FindFunctionInternal(const UObject* class_or_struct,
                                                  const std::string& function_name) const {
    if (!class_or_struct || function_name.empty()) return nullptr;
    const UObject* cur = class_or_struct;
    for (int depth = 0; depth < 64 && cur; ++depth) {
        uintptr_t field = ChildrenField(cur);
        std::unordered_set<uintptr_t> visited;
        for (int guard = 0; guard < 32768 && field; ++guard) {
            if (!visited.insert(field).second) break;
            auto* child = reinterpret_cast<UObject*>(field);
            if (IsReadable(child, sizeof(UObject))) {
                const std::string child_name = GetObjectName(child);
                if (!child_name.empty() && EqualsIgnoreCase(child_name, function_name) &&
                    EqualsIgnoreCase(GetClassName(child), "Function")) {
                    return child;
                }
            }
            uintptr_t next = 0;
            if (!Read(reinterpret_cast<const void*>(field + 0x28), next)) break;
            field = next;
        }
        cur = GetSuperStruct(cur);
    }
    return nullptr;
}

UObject* ReflectionResolver::FindFunction(const UObject* class_or_struct, const std::string& function_name) const {
    return FindFunctionInternal(class_or_struct, function_name);
}

bool ReflectionResolver::FindFunctionChecked(const UObject* class_or_struct, const std::string& function_name,
                                             UObject** out_fn) const {
    UObject* fn = FindFunctionInternal(class_or_struct, function_name);
    if (out_fn) *out_fn = fn;
    return fn != nullptr;
}

bool ReflectionResolver::HasFunction(const UObject* obj, const std::string& function_name) const {
    if (!obj || !obj->ClassPrivate) return false;
    return FindFunctionInternal(obj->ClassPrivate, function_name) != nullptr;
}

int32_t ReflectionResolver::GetPropertyOffset(const UObject* struct_obj, const std::string& prop_name) const {
    PropertyInfo info;
    if (!FindProperty(struct_obj, prop_name, info)) return -1;
    return info.Offset;
}

int32_t ReflectionResolver::GetPropertySize(const UObject* struct_obj, const std::string& prop_name) const {
    PropertyInfo info;
    if (!FindProperty(struct_obj, prop_name, info)) return -1;
    return info.Size;
}

int32_t ReflectionResolver::GetStructSize(const UObject* struct_obj) const {
    if (!struct_obj) return 0;
    int32_t size = 0;
    if (ChildPropertiesField(struct_obj)) {
        Read(reinterpret_cast<const void*>(reinterpret_cast<uintptr_t>(struct_obj) + 0x48), size);
    } else {
        Read(reinterpret_cast<const void*>(reinterpret_cast<uintptr_t>(struct_obj) + 0x40), size);
    }
    return (size >= 0 && size <= 1'000'000) ? size : 0;
}

// ---------------------------------------------------------------------------
// Property access
// ---------------------------------------------------------------------------

namespace {

template <typename T>
bool ReadTyped(const ReflectionResolver& r, uintptr_t addr, T& out) {
    return r.Read(reinterpret_cast<const void*>(addr), out);
}

int64_t ReadSignedWidth(uintptr_t addr, int32_t size, bool& ok) {
    ok = true;
    if (size == 1) { int8_t v = 0; ok = ReadTyped(ReflectionResolver::Instance(), addr, v); return v; }
    if (size == 2) { int16_t v = 0; ok = ReadTyped(ReflectionResolver::Instance(), addr, v); return v; }
    if (size == 4) { int32_t v = 0; ok = ReadTyped(ReflectionResolver::Instance(), addr, v); return v; }
    if (size >= 8) { int64_t v = 0; ok = ReadTyped(ReflectionResolver::Instance(), addr, v); return v; }
    ok = false;
    return 0;
}

bool WriteSignedWidth(uintptr_t addr, int32_t size, int64_t value) {
    auto& r = ReflectionResolver::Instance();
    if (size == 1) { int8_t v = static_cast<int8_t>(value); return r.Write(reinterpret_cast<void*>(addr), v); }
    if (size == 2) { int16_t v = static_cast<int16_t>(value); return r.Write(reinterpret_cast<void*>(addr), v); }
    if (size == 4) { int32_t v = static_cast<int32_t>(value); return r.Write(reinterpret_cast<void*>(addr), v); }
    if (size >= 8) { return r.Write(reinterpret_cast<void*>(addr), value); }
    return false;
}

} // namespace

bool ReflectionResolver::GetBoolProperty(const UObject* obj, const std::string& name, bool& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    uint8_t byte = 0;
    if (!Read(reinterpret_cast<const void*>(addr), byte)) return false;
    out = byte != 0;
    return true;
}

bool ReflectionResolver::SetBoolProperty(UObject* obj, const std::string& name, bool value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (info.Size >= 4) {
        int32_t v = value ? 1 : 0;
        return Write(reinterpret_cast<void*>(addr), v);
    }
    uint8_t v = value ? 1 : 0;
    return Write(reinterpret_cast<void*>(addr), v);
}

bool ReflectionResolver::GetIntProperty(const UObject* obj, const std::string& name, int64_t& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    bool ok = false;
    out = ReadSignedWidth(addr, info.Size, ok);
    return ok;
}

bool ReflectionResolver::SetIntProperty(UObject* obj, const std::string& name, int64_t value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    return WriteSignedWidth(addr, info.Size, value);
}

bool ReflectionResolver::GetFloatProperty(const UObject* obj, const std::string& name, double& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (info.Size >= 8) {
        double v = 0.0;
        if (!Read(reinterpret_cast<const void*>(addr), v)) return false;
        out = v;
        return true;
    }
    float v = 0.0f;
    if (!Read(reinterpret_cast<const void*>(addr), v)) return false;
    out = static_cast<double>(v);
    return true;
}

bool ReflectionResolver::SetFloatProperty(UObject* obj, const std::string& name, double value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (info.Size >= 8) {
        return Write(reinterpret_cast<void*>(addr), value);
    }
    float v = static_cast<float>(value);
    return Write(reinterpret_cast<void*>(addr), v);
}

bool ReflectionResolver::GetObjectProperty(const UObject* obj, const std::string& name, UObject*& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    UObject* v = nullptr;
    if (!Read(reinterpret_cast<const void*>(addr), v)) return false;
    out = v;
    return true;
}

bool ReflectionResolver::SetObjectProperty(UObject* obj, const std::string& name, UObject* value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    return Write(reinterpret_cast<void*>(addr), value);
}

std::string ReflectionResolver::ReadFStringRaw(uintptr_t addr) const {
    FString str{};
    if (!Read(reinterpret_cast<const void*>(addr), str)) return "";
    if (!str.Data || str.NumElements <= 0 || str.NumElements > 4096) return "";
    if (!IsReadable(str.Data, static_cast<size_t>(str.NumElements) * sizeof(wchar_t))) return "";
    return str.ToString();
}

bool ReflectionResolver::GetStringProperty(const UObject* obj, const std::string& name, std::string& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    const std::string value = ReadFStringRaw(addr);
    if (value.empty()) return false;
    out = value;
    return true;
}

bool ReflectionResolver::SetStringProperty(UObject* obj, const std::string& name, const std::string& value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || value.empty() || value.size() > 512) return false;
    if (!FindProperty(obj->ClassPrivate, name, info) || info.Offset < 0) return false;
    if (info.Size < static_cast<int32_t>(sizeof(FString))) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (!IsWritable(reinterpret_cast<const void*>(addr), sizeof(FString))) return false;
    FString current{};
    if (!Read(reinterpret_cast<const void*>(addr), current)) return false;
    const int64_t needed = static_cast<int64_t>(value.size()) + 1;
    if (!current.Data || current.MaxElements < needed || current.MaxElements > (1 << 20)) return false;
    // Update the engine-owned buffer in place. Never point FString.Data at a
    // local or thread-local buffer: the engine frees Data with FMemory.
    if (!IsWritable(current.Data, static_cast<size_t>(needed) * sizeof(wchar_t))) return false;
    std::wstring wide;
    wide.reserve(static_cast<size_t>(needed));
    for (unsigned char c : value) wide.push_back(static_cast<wchar_t>(c));
    wide.push_back(L'\0');
    if (!WriteBytes(current.Data, wide.data(), wide.size() * sizeof(wchar_t))) return false;
    current.NumElements = static_cast<int32_t>(wide.size());
    return Write(reinterpret_cast<void*>(addr), current);
}

bool ReflectionResolver::GetVectorProperty(const UObject* obj, const std::string& name, FVector& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (info.Size >= 24) {
        FVector v{};
        if (!Read(reinterpret_cast<const void*>(addr), v)) return false;
        out = v;
        return true;
    }
    float f[3]{};
    if (!Read(reinterpret_cast<const void*>(addr), f)) return false;
    out = FVector(f[0], f[1], f[2]);
    return true;
}

bool ReflectionResolver::SetVectorProperty(UObject* obj, const std::string& name, const FVector& value) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    if (info.Size >= 24) {
        return Write(reinterpret_cast<void*>(addr), value);
    }
    float f[3] = {static_cast<float>(value.X), static_cast<float>(value.Y), static_cast<float>(value.Z)};
    return IsWritable(reinterpret_cast<const void*>(addr), sizeof(f)) &&
           std::memcpy(reinterpret_cast<void*>(addr), f, sizeof(f)) != nullptr;
}

bool ReflectionResolver::GetNameProperty(const UObject* obj, const std::string& name, std::string& out) const {
    PropertyInfo info;
    if (!obj || !obj->ClassPrivate || !FindProperty(obj->ClassPrivate, name, info)) return false;
    const uintptr_t addr = reinterpret_cast<uintptr_t>(obj) + static_cast<uintptr_t>(info.Offset);
    FName fname{};
    if (!Read(reinterpret_cast<const void*>(addr), fname)) return false;
    const std::string value = ResolveFName(fname);
    if (value.empty()) return false;
    out = value;
    return true;
}

// ---------------------------------------------------------------------------
// ProcessEvent and dynamic calls
// ---------------------------------------------------------------------------

void ReflectionResolver::ProcessEvent(UObject* obj, UObject* function, void* params) const {
    if (!obj || !function || !ProcessEventAddr_ || !Initialized_) return;
    if (!IsValidObject(obj) || !IsValidObject(function)) return;
    if (!EqualsIgnoreCase(GetClassName(function), "Function")) return;
    // Track the active object/function for the crash handler before entering
    // game code (GetObjectPath only performs safe reads).
    if (!ValidateProcessEventPointer(ProcessEventAddr_)) return;
    const std::string object_path = GetObjectPath(obj);
    const std::string function_path = GetObjectPath(function);
    RecordReflectionOperation(object_path, function_path);
    RecordObservedProcessEventFunction(GetObjectName(function));
    using ProcessEventFn = ProjectR::Reflection::ProcessEventFn;
    auto fn = reinterpret_cast<ProcessEventFn>(ProcessEventAddr_);
    ProjectR::Reflection::SafeInvoker::NativeProcessEvent.store(fn, std::memory_order_release);
    ProjectR::Reflection::SafeInvoker::TryProcessEvent(obj, function, params);
}

bool ReflectionResolver::ResolveFunctionParams(const UObject* function, std::vector<PropertyInfo>& out_params,
                                               int32_t& out_buffer_size, bool* out_has_return) const {
    out_params.clear();
    out_buffer_size = 0;
    if (out_has_return) *out_has_return = false;
    if (!function) return false;
    int32_t max_end = 0;
    for (const PropertyInfo& p : ListProperties(function)) {
        if (p.Size <= 0 || p.Size > 0x10000 || p.Offset < 0 || p.Offset > 0x10000) continue;
        if (p.Offset + p.Size > 0x10000) continue;
        out_params.push_back(p);
        max_end = std::max(max_end, p.Offset + p.Size);
        if (out_has_return && p.Name == "ReturnValue") *out_has_return = true;
    }
    const int32_t declared = GetStructSize(function);
    if (declared > 0 && declared <= 0x10000) {
        max_end = std::max(max_end, declared);
    }
    out_buffer_size = static_cast<int32_t>(AlignUp(std::max<int32_t>(max_end, 16), 16));
    if (out_buffer_size > 0x10000) out_buffer_size = 0x10000;
    return !out_params.empty();
}

bool ReflectionResolver::CallFunctionOn(UObject* obj, UObject* function, const std::vector<FunctionArg>& args,
                                        std::vector<uint8_t>* out_params) const {
    if (!Initialized_ || !obj || !function || !ProcessEventAddr_) return false;
    if (!ValidateProcessEventPointer(ProcessEventAddr_)) return false;
    if (!IsValidObject(obj) || !IsValidObject(function)) return false;
    if (!EqualsIgnoreCase(GetClassName(function), "Function")) return false;
    RecordReflectionOperation(GetObjectPath(obj), GetObjectPath(function));
    std::vector<PropertyInfo> params;
    int32_t buffer_size = 0;
    ResolveFunctionParams(function, params, buffer_size, nullptr);
    buffer_size = std::clamp(buffer_size, 16, 0x10000);
    // A function with arguments needs a parsed parameter layout. If the layout
    // cannot be resolved (new engine build or obfuscated names), skip the call
    // instead of passing a zero-filled buffer that can crash ProcessEvent.
    if (!args.empty() && params.empty()) return false;
    if (buffer_size <= 0) return false;
    std::vector<uint8_t> buffer(static_cast<size_t>(buffer_size), 0);
    size_t matched_args = 0;

    for (size_t i = 0; i < args.size(); ++i) {
        const FunctionArg& arg = args[i];
        const PropertyInfo* target = nullptr;
        if (!arg.Name.empty()) {
            for (const PropertyInfo& p : params) {
                if (EqualsIgnoreCase(p.Name, arg.Name)) {
                    target = &p;
                    break;
                }
            }
        } else if (i < params.size()) {
            target = &params[i];
        }
        if (!target || target->Offset < 0 || static_cast<size_t>(target->Offset) >= buffer.size()) continue;
        const size_t available = buffer.size() - static_cast<size_t>(target->Offset);
        const size_t prop_size = static_cast<size_t>(std::max(target->Size, 0));
        auto* dst = buffer.data() + target->Offset;
        bool wrote = false;
        switch (arg.ArgKind) {
            case FunctionArg::Kind::Pointer:
                if ((prop_size == 8 || prop_size == 0) && available >= sizeof(void*)) {
                    std::memcpy(dst, &arg.Pointer, sizeof(void*));
                    wrote = true;
                }
                break;
            case FunctionArg::Kind::Int: {
                const size_t width = std::min<size_t>({prop_size == 0 ? 8 : prop_size, 8, available});
                if (width > 0) {
                    std::memcpy(dst, &arg.Integer, width);
                    wrote = true;
                }
                break;
            }
            case FunctionArg::Kind::Float:
                if (prop_size == 8) {
                    if (available >= sizeof(double)) {
                        const double v = arg.Floating;
                        std::memcpy(dst, &v, sizeof(double));
                        wrote = true;
                    }
                } else if (available >= sizeof(float)) {
                    const float v = static_cast<float>(arg.Floating);
                    std::memcpy(dst, &v, sizeof(float));
                    wrote = true;
                }
                break;
            case FunctionArg::Kind::Bool: {
                if (prop_size >= 1 && available >= 1) {
                    const uint8_t v = arg.Boolean ? 1 : 0;
                    dst[0] = v;
                    wrote = true;
                }
                break;
            }
            case FunctionArg::Kind::Raw: {
                if (arg.RawData && arg.RawSize > 0) {
                    const size_t copy = std::min({arg.RawSize, prop_size == 0 ? arg.RawSize : prop_size, available});
                    if (copy > 0) {
                        std::memcpy(dst, arg.RawData, copy);
                        wrote = true;
                    }
                }
                break;
            }
        }
        if (wrote) ++matched_args;
    }
    // Refuse calls where none of the supplied arguments matched a real property.
    if (!args.empty() && matched_args == 0) return false;

    ProcessEvent(obj, function, buffer.data());
    if (out_params) *out_params = buffer;
    return true;
}

bool ReflectionResolver::CallFunction(UObject* obj, const std::string& function_name,
                                      const std::vector<FunctionArg>& args,
                                      std::vector<uint8_t>* out_params) const {
    if (!obj || !obj->ClassPrivate) return false;
    UObject* fn = FindFunctionInternal(obj->ClassPrivate, function_name);
    if (!fn) return false;
    return CallFunctionOn(obj, fn, args, out_params);
}

namespace {
thread_local ReflectionOperation g_last_reflection_op;
}

void RecordReflectionOperation(const std::string& object_path, const std::string& function_name) {
    g_last_reflection_op.ObjectPath = object_path;
    g_last_reflection_op.FunctionName = function_name;
    ++g_last_reflection_op.Sequence;
}

ReflectionOperation GetLastReflectionOperation() {
    return g_last_reflection_op;
}

} // namespace ProjectR::UE
