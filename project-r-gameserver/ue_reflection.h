#pragma once

// Universal UE4.16 - UE5.5+ runtime reflection layer for Project R.
// Everything here is resolved at runtime: GObjects layout, GNames layout,
// ProcessEvent, class/function/property chains (UField and FField),
// double-precision LWC math, and dynamic UFunction argument buffers.

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>
#include <chrono>
#include <cstdint>
#include <cstddef>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>
#include <functional>
#include <unordered_map>

namespace ProjectR::UE {

// ---------------------------------------------------------------------------
// UE math and containers
// ---------------------------------------------------------------------------

struct FVector {
    double X = 0.0;
    double Y = 0.0;
    double Z = 0.0;

    FVector() = default;
    FVector(double x, double y, double z) : X(x), Y(y), Z(z) {}
    FVector operator+(const FVector& o) const { return {X + o.X, Y + o.Y, Z + o.Z}; }
    FVector operator-(const FVector& o) const { return {X - o.X, Y - o.Y, Z - o.Z}; }
    FVector operator*(double s) const { return {X * s, Y * s, Z * s}; }
    double SizeSquared() const { return X * X + Y * Y + Z * Z; }
    double Size() const;
    double Distance(const FVector& o) const { return (*this - o).Size(); }
};

struct FVector4 {
    double X = 0.0, Y = 0.0, Z = 0.0, W = 0.0;
};

struct FQuat {
    double X = 0.0, Y = 0.0, Z = 0.0, W = 1.0;
};

struct FRotator {
    double Pitch = 0.0, Yaw = 0.0, Roll = 0.0;
};

struct FTransform {
    FQuat Rotation{};
    FVector Translation{};
    FVector Scale3D{1.0, 1.0, 1.0};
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
    std::wstring ToWString() const;
    std::string ToString() const;
};

// Raw UObject view. The UObjectBase layout (vtable, ObjectFlags, InternalIndex,
// ClassPrivate, NamePrivate, OuterPrivate) is stable from UE4.16 through UE5.5+.
struct UObject {
    void** VTable = nullptr;
    int32_t ObjectFlags = 0;
    int32_t InternalIndex = 0;
    UObject* ClassPrivate = nullptr;
    FName NamePrivate{};
    UObject* OuterPrivate = nullptr;
};

struct FUObjectItem {
    UObject* Object = nullptr;
    int32_t Flags = 0;
    int32_t ClusterRootIndex = 0;
    int32_t SerialNumber = 0;
};

enum class EObjectArrayLayout : uint8_t {
    Unknown = 0,
    LegacyContiguous, // UE4 <= 4.24: FUObjectItem* Objects, MaxElements, NumElements
    Chunked64k,       // UE4.25 - UE5.5+: FUObjectItem** chunks of 65536 items
};

enum class ENamePoolLayout : uint8_t {
    Unknown = 0,
    TNameEntryArray, // UE4 < 4.23
    FNamePool,       // UE4.23+ / UE5
};

enum class EUeVersionFamily : uint8_t {
    Unknown = 0,
    Ue4Legacy, // 4.16 - 4.24 (UField properties, TNameEntryArray or FNamePool)
    Ue4Late,   // 4.25 - 4.27 (FField chain)
    Ue5Early,  // 5.0 - 5.3
    Ue5Modern, // 5.4 - 5.5+
};

// One argument passed to a reflected UFunction.
struct FunctionArg {
    enum class Kind : uint8_t { Pointer, Int, Float, Bool, Raw };
    std::string Name;
    Kind ArgKind = Kind::Pointer;
    UObject* Pointer = nullptr;
    int64_t Integer = 0;
    double Floating = 0.0;
    bool Boolean = false;
    const void* RawData = nullptr;
    size_t RawSize = 0;

    static FunctionArg Ptr(const std::string& name, UObject* value);
    static FunctionArg Int(const std::string& name, int64_t value);
    static FunctionArg Float(const std::string& name, double value);
    static FunctionArg Bool(const std::string& name, bool value);
    static FunctionArg Raw(const std::string& name, const void* data, size_t size);
};

// One reflected property resolved on a UStruct / UFunction.
struct PropertyInfo {
    std::string Name;
    int32_t Offset = 0;
    int32_t Size = 0;
    bool IsLegacyUProperty = false;
};

// Runtime pattern and reflection resolver (one per process).
class ReflectionResolver {
public:
    static ReflectionResolver& Instance();

    bool InitializeRuntime();
    bool IsInitialized() const noexcept { return Initialized_; }

    // Re-scan patterns (for example after a module reload in tests).
    bool Rescan() { Initialized_ = false; return InitializeRuntime(); }

    uintptr_t ImageBase() const noexcept { return ImageBase_; }
    size_t ImageSize() const noexcept { return ImageSize_; }
    uintptr_t GObjectsAddress() const noexcept { return GObjectsAddr_; }
    uintptr_t GNamesAddress() const noexcept { return GNamesAddr_; }
    uintptr_t ProcessEventAddress() const noexcept { return ProcessEventAddr_; }

    // Guarded ProcessEvent validation and adjacent-vtable fallback. Signature
    // scanning stays primary; this validates the pointer with VirtualQuery +
    // IsBadReadPtr and probes vtable slots (hint +-1..4, then 58..78) when the
    // scanned pointer is missing or invalid.
    bool ValidateAndResolveProcessEvent(int32_t hint_index = -1);
    bool ValidateProcessEventPointer(uintptr_t addr) const;
    bool IsProcessEventValidated() const;
    // First 3 distinct UFunction names observed through ProcessEvent. Logs
    // VERIFIED when the hook works and warns after the startup window if not.
    void RecordObservedProcessEventFunction(const std::string& function_name) const;
    void TickProcessEventVerification();
    std::string ProcessEventHookState() const;
    EObjectArrayLayout ObjectLayout() const noexcept { return ObjectLayout_; }
    ENamePoolLayout NameLayout() const noexcept { return NameLayout_; }
    EUeVersionFamily VersionFamily() const noexcept { return VersionFamily_; }
    // JSON snapshot of the resolved GUObjectArray/FName/ProcessEvent probes.
    std::string ReflectionStatusJson() const;

    // ----- Object array -----
    int32_t NumObjects() const;
    UObject* ObjectAt(int32_t index) const;
    bool IsValidObject(const UObject* obj) const;
    UObject* FindObject(const std::string& name_or_path) const;
    UObject* FindObjectFast(const std::string& name) const;
    template <typename T>
    T* FindObjectAs(const std::string& name_or_path) const {
        return reinterpret_cast<T*>(FindObject(name_or_path));
    }
    std::vector<UObject*> FindObjectsByClass(const std::string& class_name, size_t max_results = 4096) const;
    void ForEachObject(const std::function<void(UObject*, const std::string& class_name)>& visitor) const;

    // ----- Names and object identity -----
    std::string ResolveFName(const FName& name) const;
    std::string GetObjectName(const UObject* obj) const;
    std::string GetClassName(const UObject* obj) const;
    std::string GetObjectPath(const UObject* obj) const;
    UObject* GetOuter(const UObject* obj) const;
    UObject* GetClass(const UObject* obj) const;
    bool IsA(const UObject* obj, const std::string& class_name) const;
    UObject* FindClass(const std::string& class_name) const;
    UObject* GetWorld() const;

    // ----- Struct, function, property reflection -----
    UObject* GetSuperStruct(const UObject* struct_obj) const;
    UObject* FindFunction(const UObject* class_or_struct, const std::string& function_name) const;
    bool FindFunctionChecked(const UObject* class_or_struct, const std::string& function_name, UObject** out_fn) const;
    bool HasFunction(const UObject* obj, const std::string& function_name) const;
    std::vector<PropertyInfo> ListProperties(const UObject* struct_or_function) const;
    bool FindProperty(const UObject* struct_or_function, const std::string& prop_name, PropertyInfo& out) const;
    int32_t GetPropertyOffset(const UObject* struct_obj, const std::string& prop_name) const;
    int32_t GetPropertySize(const UObject* struct_obj, const std::string& prop_name) const;
    int32_t GetStructSize(const UObject* struct_obj) const;

    // ----- Property access on live instances -----
    bool GetBoolProperty(const UObject* obj, const std::string& name, bool& out) const;
    bool SetBoolProperty(UObject* obj, const std::string& name, bool value) const;
    bool GetIntProperty(const UObject* obj, const std::string& name, int64_t& out) const;
    bool SetIntProperty(UObject* obj, const std::string& name, int64_t value) const;
    bool GetFloatProperty(const UObject* obj, const std::string& name, double& out) const;
    bool SetFloatProperty(UObject* obj, const std::string& name, double value) const;
    bool GetObjectProperty(const UObject* obj, const std::string& name, UObject*& out) const;
    bool SetObjectProperty(UObject* obj, const std::string& name, UObject* value) const;
    bool GetStringProperty(const UObject* obj, const std::string& name, std::string& out) const;
    // Writes value in place into a reflected FString property when the
    // existing engine-owned buffer has enough capacity. Returns false instead
    // of aliasing a temporary buffer or freeing engine memory.
    bool SetStringProperty(UObject* obj, const std::string& name, const std::string& value) const;
    bool GetVectorProperty(const UObject* obj, const std::string& name, FVector& out) const;
    bool SetVectorProperty(UObject* obj, const std::string& name, const FVector& value) const;
    bool GetNameProperty(const UObject* obj, const std::string& name, std::string& out) const;

    // ----- ProcessEvent and dynamic calls -----
    void ProcessEvent(UObject* obj, UObject* function, void* params) const;
    bool CallFunction(UObject* obj, const std::string& function_name,
                      const std::vector<FunctionArg>& args = {},
                      std::vector<uint8_t>* out_params = nullptr) const;
    bool CallFunctionOn(UObject* obj, UObject* function,
                        const std::vector<FunctionArg>& args = {},
                        std::vector<uint8_t>* out_params = nullptr) const;

    // ----- Safe memory helpers -----
    bool IsReadable(const void* ptr, size_t size) const;
    bool IsWritable(const void* ptr, size_t size) const;
    // SEH-safe copies. On Windows an MSVC __try/__except guard catches a
    // racing unmap or bad page after the VirtualQuery page check.
    bool ReadBytes(const void* ptr, void* out, size_t size) const;
    bool WriteBytes(void* ptr, const void* in, size_t size) const;
    template <typename T>
    bool Read(const void* ptr, T& out) const {
        return ReadBytes(ptr, &out, sizeof(T));
    }
    template <typename T>
    bool Write(void* ptr, const T& value) const {
        return WriteBytes(ptr, &value, sizeof(T));
    }

    // Shared helper: resolve the legacy/FField property chain of a function into
    // a parameter buffer. Public so test harnesses can inspect offsets.
    bool ResolveFunctionParams(const UObject* function, std::vector<PropertyInfo>& out_params,
                               int32_t& out_buffer_size, bool* out_has_return = nullptr) const;

#ifdef PROJECTR_PROBE_SELF_TEST
    // Host-only hooks for tests/windows_stub/reflection_probe_test.cpp.
    void TestResetProbeState(uintptr_t image_base, size_t image_size);
    void TestSetProcessEventCandidate(uintptr_t addr) { ProcessEventAddr_ = addr; }
    void TestExpireProcessEventVerificationWindow() {
        std::lock_guard<std::mutex> lock(ProcessEventMutex_);
        ProcessEventResolveTime_ = std::chrono::steady_clock::now() - std::chrono::seconds(60);
    }
    bool TestProbeObjectArray(uintptr_t addr);
    bool TestProbeNamePool(uintptr_t addr);
    bool TestProbeProcessEvent(uintptr_t addr);
    bool TestProbeVersionFamily();
    void TestSetInitialized(bool value) { Initialized_ = value; }
#endif

private:
    ReflectionResolver() = default;

    uintptr_t FindPattern(const char* pattern) const;
    uintptr_t FindPatternRange(const char* pattern, uintptr_t start, size_t size) const;
    uintptr_t ResolveRipRelative(uintptr_t instr_addr, int disp_offset, int instr_len) const;

    bool ProbeObjectArray(uintptr_t addr);
    bool ProbeNamePool(uintptr_t addr);
    bool ProbeProcessEvent(uintptr_t addr);
    bool LooksLikeProcessEvent(uintptr_t addr) const;
    void LogProcessEvent(const std::string& message) const;
    bool ProbeVersionFamily();
    bool IsExecutable(const void* ptr, size_t size) const;
    std::string ReadLegacyNameEntry(uintptr_t entry, uint8_t len_offset_hint) const;
    std::string DecodeNamePoolEntry(uint32_t name_index) const;
    std::string DecodeLegacyNameEntry(uint32_t name_index) const;
    std::string ReadFStringRaw(uintptr_t addr) const;
    bool ReadPropertyMeta(uintptr_t field, bool legacy_uproperty, PropertyInfo& out) const;
    uintptr_t ChildPropertiesField(const UObject* struct_obj) const;
    uintptr_t ChildrenField(const UObject* struct_obj) const;
    uintptr_t SuperStructField(const UObject* struct_obj) const;
    UObject* FindFunctionInternal(const UObject* class_or_struct, const std::string& function_name) const;

    bool IsObjectPointerPlausible(const UObject* obj) const;

    uintptr_t ImageBase_ = 0;
    size_t ImageSize_ = 0;
    uint32_t ObjectArrayOffset_ = 0;
    uint8_t ObjectCountOffset_ = 0x0C;
    uintptr_t GObjectsAddr_ = 0;
    uintptr_t GNamesAddr_ = 0;
    uintptr_t ProcessEventAddr_ = 0;
    int32_t ProcessEventVtableIndex_ = -1;
    mutable bool ProcessEventValidated_ = false;
    mutable bool ProcessEventVerified_ = false;
    mutable bool ProcessEventWarningEmitted_ = false;
    mutable std::mutex ProcessEventMutex_;
    mutable std::vector<std::string> ObservedProcessEventFunctions_;
    mutable std::chrono::steady_clock::time_point ProcessEventResolveTime_{};
    EObjectArrayLayout ObjectLayout_ = EObjectArrayLayout::Unknown;
    ENamePoolLayout NameLayout_ = ENamePoolLayout::Unknown;
    EUeVersionFamily VersionFamily_ = EUeVersionFamily::Unknown;
    uint8_t LegacyNameOffset_ = 8;
    bool Initialized_ = false;
    mutable std::unordered_map<std::string, UObject*> NameCache_;
};

// Last UObject/UFunction pair executed through ProcessEvent on the calling
// thread. The crash handler logs this so a crash report names the active
// object and function even without a debugger.
struct ReflectionOperation {
    std::string ObjectPath;
    std::string FunctionName;
    uint64_t Sequence = 0;
};

void RecordReflectionOperation(const std::string& object_path, const std::string& function_name);
ReflectionOperation GetLastReflectionOperation();

} // namespace ProjectR::UE
