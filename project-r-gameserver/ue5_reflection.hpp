#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>
#include <cctype>
#include <cstdint>
#include <cstddef>
#include <cstdlib>
#include <fstream>
#include <iomanip>
#include <sstream>
#include <string>
#include <vector>
#include <unordered_map>

namespace ProjectR::UE5 {

struct FVector {
    double X = 0.0;
    double Y = 0.0;
    double Z = 0.0;
};

struct FName {
    int32_t ComparisonIndex = 0;
    int32_t Number = 0;
};

template <typename T>
struct TArray {
    T* Data = nullptr;
    int32_t NumElements = 0;
    int32_t MaxElements = 0;

    int32_t Num() const noexcept { return NumElements; }
    bool IsValidIndex(int32_t idx) const noexcept {
        return idx >= 0 && idx < NumElements && Data != nullptr;
    }
    const T& operator[](int32_t idx) const noexcept { return Data[idx]; }
    T& operator[](int32_t idx) noexcept { return Data[idx]; }
};

struct FString : public TArray<wchar_t> {
    std::wstring ToWString() const {
        if (!Data || NumElements <= 0) return L"";
        return std::wstring(Data, static_cast<size_t>(NumElements - 1));
    }
};

struct UClass;
struct UObject {
    void** VTable = nullptr;
    int32_t ObjectFlags = 0;
    int32_t InternalIndex = 0;
    UClass* ClassPrivate = nullptr;
    FName NamePrivate{};
    UObject* OuterPrivate = nullptr;
};

struct FFieldClass {
    FName Name{};
};

struct FField {
    void** VTable = nullptr;
    FFieldClass* ClassPrivate = nullptr;
    void* Owner = nullptr;
    FField* Next = nullptr;
    FName NamePrivate{};
    int32_t FlagsPrivate = 0;
};

struct FProperty : public FField {
    int32_t ArrayDim = 0;
    int32_t ElementSize = 0;
    uint64_t PropertyFlags = 0;
    uint16_t RepIndex = 0;
    uint8_t BlueprintReplicationCondition = 0;
    int32_t Offset_Internal = 0;
};

struct UField : public UObject {
    UField* Next = nullptr;
};

struct UStruct : public UField {
    void* SuperStructPad[2] = {};
    UStruct* SuperStruct = nullptr;
    UField* Children = nullptr;
    FField* ChildProperties = nullptr;
    int32_t PropertiesSize = 0;
};

struct UClass : public UStruct {};
struct UFunction : public UStruct {
    uint32_t FunctionFlags = 0;
    uint16_t RepOffset = 0;
    uint8_t NumParms = 0;
    uint16_t ParmsSize = 0;
    void* ExecFunc = nullptr;
};

struct FUObjectItem {
    UObject* Object = nullptr;
    int32_t Flags = 0;
    int32_t ClusterRootIndex = 0;
    int32_t SerialNumber = 0;
};

struct FChunkedFixedUObjectArray {
    FUObjectItem** Objects = nullptr;
    FUObjectItem* PreAllocatedObjects = nullptr;
    int32_t MaxElements = 0;
    int32_t NumElements = 0;
    int32_t MaxChunks = 0;
    int32_t NumChunks = 0;

    static constexpr int32_t NumElementsPerChunk = 64 * 1024;

    UObject* GetObjectByIndex(int32_t index) const noexcept {
        if (index < 0 || index >= NumElements || !Objects) return nullptr;
        const int32_t chunk_index = index / NumElementsPerChunk;
        const int32_t within_chunk = index % NumElementsPerChunk;
        if (chunk_index >= NumChunks || !Objects[chunk_index]) return nullptr;
        return Objects[chunk_index][within_chunk].Object;
    }
};

using ProcessEventFn = void(__fastcall*)(UObject*, UFunction*, void*);

class ReflectionResolver {
public:
    static ReflectionResolver& Instance() {
        static ReflectionResolver inst;
        return inst;
    }

    bool InitializeRuntime() {
        HMODULE mod = GetModuleHandleW(nullptr);
        if (!mod) return false;
        ImageBase_ = reinterpret_cast<uintptr_t>(mod);

        auto* dos = reinterpret_cast<PIMAGE_DOS_HEADER>(ImageBase_);
        if (!dos || dos->e_magic != IMAGE_DOS_SIGNATURE) return false;
        auto* nt = reinterpret_cast<PIMAGE_NT_HEADERS64>(ImageBase_ + dos->e_lfanew);
        if (!nt || nt->Signature != IMAGE_NT_SIGNATURE) return false;
        ImageSize_ = nt->OptionalHeader.SizeOfImage;

        // Pattern-scan UE 5.0-5.4 and UE 4.x GObjects, GNames (FNamePool / TNameEntryArray), and ProcessEvent.
        GObjectsAddr_ = ResolveRipRelative(FindPattern("48 8B 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1"), 3, 7);
        if (!GObjectsAddr_) {
            GObjectsAddr_ = ResolveRipRelative(FindPattern("48 8B 05 ? ? ? ? 48 8B 0C C8 48 8D 04 D1 EB 03"), 3, 7);
        }
        GNamesAddr_ = ResolveRipRelative(FindPattern("48 8D 0D ? ? ? ? E8 ? ? ? ? C6 05 ? ? ? ? 01"), 3, 7);
        if (!GNamesAddr_) {
            GNamesAddr_ = ResolveRipRelative(FindPattern("48 8B 05 ? ? ? ? 48 85 C0 75 5F"), 3, 7);
        }
        ProcessEventAddr_ = FindPattern("40 55 56 57 41 54 41 55 41 56 41 57 48 81 EC");
        if (!ProcessEventAddr_) {
            ProcessEventAddr_ = FindPattern("40 55 56 57 41 54 41 55 41 56 41 57 48 83 EC");
        }

        Initialized_ = true;
        return true;
    }

    bool IsInitialized() const noexcept { return Initialized_; }
    uintptr_t GObjectsAddress() const noexcept { return GObjectsAddr_; }
    uintptr_t GNamesAddress() const noexcept { return GNamesAddr_; }
    uintptr_t ProcessEventAddress() const noexcept { return ProcessEventAddr_; }

    FChunkedFixedUObjectArray* GObjects() const noexcept {
        if (!GObjectsAddr_) return nullptr;
        return reinterpret_cast<FChunkedFixedUObjectArray*>(GObjectsAddr_);
    }

    UObject* FindObjectByFullName(const std::string& full_name) const {
        if (auto it = CachedObjects_.find(full_name); it != CachedObjects_.end()) {
            return it->second;
        }
        auto* arr = GObjects();
        if (!arr) return nullptr;
        for (int32_t i = 0; i < arr->NumElements; ++i) {
            UObject* obj = arr->GetObjectByIndex(i);
            if (!obj) continue;
            if (GetObjectFullName(obj) == full_name || GetObjectName(obj) == full_name) {
                CachedObjects_[full_name] = obj;
                return obj;
            }
        }
        return nullptr;
    }

    int32_t FindPropertyOffset(UStruct* struct_ptr, const std::string& prop_name) const {
        for (UStruct* cur = struct_ptr; cur != nullptr; cur = cur->SuperStruct) {
            for (FField* field = cur->ChildProperties; field != nullptr; field = field->Next) {
                if (ResolveFName(field->NamePrivate) == prop_name) {
                    return static_cast<FProperty*>(field)->Offset_Internal;
                }
            }
        }
        return -1;
    }

    void InvokeProcessEvent(UObject* obj, UFunction* fn, void* params) const {
        if (!obj || !fn || !ProcessEventAddr_) return;
        auto pe = reinterpret_cast<ProcessEventFn>(ProcessEventAddr_);
        pe(obj, fn, params);
    }

    std::string ResolveFName(const FName& name) const {
        if (!GNamesAddr_ || name.ComparisonIndex <= 0) return "";
#ifdef _MSC_VER
        __try {
#endif
            const auto* base = reinterpret_cast<const uint8_t*>(GNamesAddr_);
            // UE5 FNamePool layout
            const uint32_t block = static_cast<uint32_t>(name.ComparisonIndex) >> 16;
            const uint32_t offset = static_cast<uint32_t>(name.ComparisonIndex) & 0xFFFF;
            const auto* blocks = reinterpret_cast<const uint8_t* const*>(base + 0x10);
            if (blocks && blocks[block]) {
                const uint8_t* entry = blocks[block] + static_cast<size_t>(offset) * 2;
                const uint16_t header = *reinterpret_cast<const uint16_t*>(entry);
                const uint16_t len = header >> 6;
                const bool is_wide = (header & 1) != 0;
                if (!is_wide && len > 0 && len <= 512) {
                    return std::string(reinterpret_cast<const char*>(entry + 2), len);
                }
            }
            // UE4 TNameEntryArray fallback (chunked 0x4000 entries per chunk)
            const uint32_t chunk_idx = static_cast<uint32_t>(name.ComparisonIndex) / 0x4000;
            const uint32_t within = static_cast<uint32_t>(name.ComparisonIndex) % 0x4000;
            const auto* chunks = reinterpret_cast<const uint8_t* const* const*>(base);
            if (chunks && chunks[chunk_idx] && chunks[chunk_idx][within]) {
                const char* ansi = reinterpret_cast<const char*>(chunks[chunk_idx][within] + 0x10);
                size_t len = 0;
                while (len < 256 && ansi[len] != '\0') ++len;
                if (len > 0) return std::string(ansi, len);
            }
#ifdef _MSC_VER
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            return "";
        }
#endif
        return "";
    }

    std::string GetObjectName(const UObject* obj) const {
        if (!obj) return "";
        return ResolveFName(obj->NamePrivate);
    }

    std::string GetObjectFullName(const UObject* obj) const {
        if (!obj) return "";
        std::string result = GetObjectName(obj);
        int depth = 0;
        for (const UObject* outer = obj->OuterPrivate; outer && depth < 16; outer = outer->OuterPrivate, ++depth) {
            const std::string outer_name = GetObjectName(outer);
            if (outer_name.empty()) break;
            result = outer_name + "." + result;
        }
        return result;
    }

    bool WriteRuntimeDiagnosticsJson(const char* preferred_path = "runtime_diagnostics.json") const {
        std::ostringstream out;
        out << std::hex;
        out << "{\n"
            << "  \"initialized\": " << (Initialized_ ? "true" : "false") << ",\n"
            << "  \"image_base\": \"0x" << ImageBase_ << "\",\n"
            << "  \"image_size\": \"0x" << ImageSize_ << "\",\n"
            << "  \"gobjects\": \"0x" << GObjectsAddr_ << "\",\n"
            << "  \"gnames\": \"0x" << GNamesAddr_ << "\",\n"
            << "  \"process_event\": \"0x" << ProcessEventAddr_ << "\"\n"
            << "}\n";
        const std::string json = out.str();

        std::ofstream f(preferred_path, std::ios::out | std::ios::trunc);
        if (f.is_open()) {
            f << json;
            return f.good();
        }
        char local_app[MAX_PATH] = {};
        if (GetEnvironmentVariableA("LOCALAPPDATA", local_app, MAX_PATH) > 0) {
            const std::string dir = std::string(local_app) + "\\ProjectR";
            CreateDirectoryA(dir.c_str(), nullptr);
            const std::string fallback = dir + "\\runtime_diagnostics.json";
            std::ofstream ff(fallback, std::ios::out | std::ios::trunc);
            if (ff.is_open()) {
                ff << json;
                return ff.good();
            }
        }
        return false;
    }

private:
    ReflectionResolver() = default;

    uintptr_t FindPattern(const char* pattern) const {
        if (!ImageBase_ || !ImageSize_) return 0;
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
                const unsigned long val = std::strtoul(p, &next, 16);
                if (next == p) break;
                bytes.push_back(static_cast<int>(val & 0xFF));
                p = next;
            } else {
                ++p;
            }
        }
        const auto* data = reinterpret_cast<const uint8_t*>(ImageBase_);
        const size_t n = bytes.size();
        if (n == 0 || ImageSize_ < n) return 0;
#ifdef _MSC_VER
        __try {
#endif
            for (size_t i = 0; i <= ImageSize_ - n; ++i) {
                bool ok = true;
                for (size_t j = 0; j < n; ++j) {
                    if (bytes[j] != -1 && data[i + j] != static_cast<uint8_t>(bytes[j])) {
                        ok = false;
                        break;
                    }
                }
                if (ok) return ImageBase_ + i;
            }
#ifdef _MSC_VER
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            return 0;
        }
#endif
        return 0;
    }

    static uintptr_t ResolveRipRelative(uintptr_t instr_addr, int disp_offset, int instr_len) {
        if (!instr_addr) return 0;
#ifdef _MSC_VER
        __try {
#endif
            const int32_t disp = *reinterpret_cast<const int32_t*>(instr_addr + disp_offset);
            return instr_addr + instr_len + disp;
#ifdef _MSC_VER
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            return 0;
        }
#endif
    }

    uintptr_t ImageBase_ = 0;
    size_t ImageSize_ = 0;
    uintptr_t GObjectsAddr_ = 0;
    uintptr_t GNamesAddr_ = 0;
    uintptr_t ProcessEventAddr_ = 0;
    bool Initialized_ = false;
    mutable std::unordered_map<std::string, UObject*> CachedObjects_;
};

} // namespace ProjectR::UE5

namespace ProjectR::Server {

enum class GamePlaylistMode {
    BattleRoyale,
    ZeroBuild,
    Reload,
    PartyRoyale,
    Creative,
    SaveTheWorld
};

struct MatchRewardPayload {
    std::string mode;
    uint32_t eliminations = 0;
    bool victory_royale = false;
    uint32_t creative_minutes = 0;
    bool stw_mission_completed = false;
};

enum class MatchPhase {
    WaitingForPlayers,
    Warmup,
    BusDrop,
    InMatch,
    EndGame
};

class GameModeManager {
public:
    static GameModeManager& Instance();
    bool Start(uint16_t udp_port, uint32_t tick_rate_hz);
    void Stop();
    void SetPlaylist(const std::string& playlist_id);
    void SetBuildVersion(const std::string& version);
    std::string CurrentBuildVersion() const;
    std::string CurrentPlaylist() const;
    GamePlaylistMode CurrentMode() const;
    MatchPhase CurrentPhase() const;
    double StormRadius() const;
    uint32_t TickRate() const;
    uint64_t TickCount() const;

private:
    GameModeManager() = default;
    void TickLoop();
};

class BotManager {
public:
    static BotManager& Instance();
    void ConfigureBotFill(uint32_t count);
    uint32_t ActiveBotCount() const;
    void SpawnBotsForMatch();
    void TickBots(double delta_seconds);
};

class ServerShield {
public:
    static ServerShield& Instance();
    bool AuthorizeAdminSecret(const std::string& secret);
    bool ValidatePlayerMovement(const std::string& player_id,
                                const ProjectR::UE5::FVector& prev_pos,
                                const ProjectR::UE5::FVector& next_pos,
                                double delta_seconds);
    bool ValidateFireRate(const std::string& player_id,
                          double seconds_since_last_shot,
                          double min_weapon_interval);
    uint64_t BlockedViolations() const;
};

class RewardReporter {
public:
    static RewardReporter& Instance();
    bool PostMatchReward(const MatchRewardPayload& payload);
};

} // namespace ProjectR::Server
