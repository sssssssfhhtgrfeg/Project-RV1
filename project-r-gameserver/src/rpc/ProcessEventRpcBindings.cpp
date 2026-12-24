#include "ProcessEventRpcBindings.h"

#include "../gameplay/ModernMechanics.h"
#include "../stw/StwCampaignManager.h"
#include "../../ue_helpers.h"
#include "../../ue_reflection.h"
#include "../security/SafetyHooks.hpp"

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstring>
#include <initializer_list>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace ProjectR::Rpc {

namespace {

using ProjectR::UE::FName;
using ProjectR::UE::FString;
using ProjectR::UE::PropertyInfo;
using ProjectR::UE::ReflectionResolver;
using ProjectR::UE::UObject;

// ---------------------------------------------------------------------------
// Legacy raw payload helpers. Used only when reflection is unavailable or a
// UFunction exposes no resolved parameters (for example a stripped build).
// ---------------------------------------------------------------------------

template <typename T>
bool ReadStruct(const void* params, size_t params_size, T& out) {
    if (!params || params_size < sizeof(T)) return false;
    std::memcpy(&out, params, sizeof(T));
    return true;
}

std::string ReadBoundedCString(const char* ptr, size_t max_len = 160) {
    if (!ptr) return {};
    const uintptr_t base = reinterpret_cast<uintptr_t>(ptr);
    if (base < 0x10000) return {};
    auto& reflection = ReflectionResolver::Instance();
    std::string out;
    out.reserve(32);
    for (size_t i = 0; i < max_len; ++i) {
        char c = '\0';
        if (!reflection.ReadBytes(reinterpret_cast<const void*>(base + i), &c, 1)) {
            out.clear();
            break;
        }
        if (c == '\0') break;
        if (static_cast<unsigned char>(c) < 0x20 || c == 0x7F) {
            out.clear();
            break;
        }
        out.push_back(c);
    }
    return out;
}

std::string ReadInlineString(const void* params, size_t params_size, size_t max_len = 160) {
    if (!params || params_size == 0) return {};
    const size_t limit = std::min(params_size, max_len);
    const uintptr_t base = reinterpret_cast<uintptr_t>(params);
    if (base < 0x10000) return {};
    auto& reflection = ReflectionResolver::Instance();
    std::string out;
    out.reserve(limit);
    bool found_terminator = false;
    for (size_t i = 0; i < limit; ++i) {
        char c = '\0';
        if (!reflection.ReadBytes(reinterpret_cast<const void*>(base + i), &c, 1)) return {};
        if (c == '\0') {
            found_terminator = true;
            break;
        }
        if (static_cast<unsigned char>(c) < 0x20 || c == 0x7F) return {};
        out.push_back(c);
    }
    if (!found_terminator && params_size > max_len) return {};
    return out;
}

std::string ReadStringField(const void* params, size_t params_size) {
    if (!params || params_size == 0) return {};
    if (params_size >= sizeof(const char*)) {
        const char* ptr = nullptr;
        std::memcpy(&ptr, params, sizeof(ptr));
        std::string value = ReadBoundedCString(ptr);
        if (!value.empty()) return value;
    }
    return ReadInlineString(params, params_size);
}

uint8_t ReadByteAt(const void* params, size_t params_size, size_t offset, uint8_t fallback) {
    if (!params || offset >= params_size) return fallback;
    uint8_t value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

int32_t ReadIntAt(const void* params, size_t params_size, size_t offset, int32_t fallback) {
    if (!params || offset + sizeof(int32_t) > params_size) return fallback;
    int32_t value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

float ReadFloatAt(const void* params, size_t params_size, size_t offset, float fallback) {
    if (!params || offset + sizeof(float) > params_size) return fallback;
    float value = fallback;
    std::memcpy(&value, static_cast<const uint8_t*>(params) + offset, sizeof(value));
    return value;
}

bool IsName(const std::string& function_name, std::initializer_list<const char*> names) {
    for (const char* name : names) {
        if (function_name == name) return true;
    }
    return false;
}

// ---------------------------------------------------------------------------
// Reflection-driven argument reader.
//
// UFunction parameters are resolved from the incoming UObject's class with
// ResolveFunctionParams(). Every read goes through the reflected property's
// Name/Offset/Size and ReflectionResolver::ReadBytes(), so UE4 (UProperty) and
// UE5 (FField/FProperty) layouts and build-specific parameter packing are
// handled without hard-coded offsets.
// ---------------------------------------------------------------------------

std::string NormalizeParamName(std::string_view raw) {
    std::string out;
    out.reserve(raw.size());
    for (unsigned char c : raw) {
        if (std::isalnum(c)) out.push_back(static_cast<char>(std::tolower(c)));
    }
    return out;
}

bool IsPrintableTextChar(unsigned char c) {
    return c >= 0x20 && c != 0x7F;
}

class ReflectedArguments {
public:
    ReflectedArguments(void* object, const std::string& function_name, const void* params,
                       size_t params_size)
        : buffer_(static_cast<const uint8_t*>(params)), buffer_size_(params_size) {
        if (!object || !buffer_ || buffer_size_ == 0) return;
        auto& reflection = ReflectionResolver::Instance();
        if (!reflection.IsInitialized()) return;
        auto* instance = static_cast<UObject*>(object);
        if (!reflection.IsValidObject(instance)) return;
        UObject* cls = reflection.GetClass(instance);
        if (!cls) return;
        UObject* function = reflection.FindFunction(cls, function_name);
        if (!function) return;
        int32_t reflected_size = 0;
        if (!reflection.ResolveFunctionParams(function, properties_, reflected_size)) return;
        reflected_buffer_size_ = reflected_size;
        resolved_ = true;
    }

    bool Resolved() const noexcept { return resolved_; }
    int32_t ReflectedBufferSize() const noexcept { return reflected_buffer_size_; }

    const PropertyInfo* Find(std::initializer_list<const char*> aliases) const {
        for (const char* alias : aliases) {
            const std::string wanted = NormalizeParamName(alias);
            if (wanted.empty()) continue;
            for (const PropertyInfo& prop : properties_) {
                if (NormalizeParamName(prop.Name) == wanted) return &prop;
            }
        }
        return nullptr;
    }

    std::vector<const PropertyInfo*> OrderedParameters() const {
        std::vector<const PropertyInfo*> ordered;
        ordered.reserve(properties_.size());
        for (const PropertyInfo& prop : properties_) {
            if (NormalizeParamName(prop.Name) == "returnvalue") continue;
            ordered.push_back(&prop);
        }
        std::stable_sort(ordered.begin(), ordered.end(),
                         [](const PropertyInfo* a, const PropertyInfo* b) {
                             return a->Offset < b->Offset;
                         });
        return ordered;
    }

    bool ReadInt(const PropertyInfo& prop, int64_t& out) const {
        size_t width = prop.Size > 0 ? std::min<size_t>(static_cast<size_t>(prop.Size), 8) : 4;
        if (width == 0) return false;
        uint8_t bytes[8]{};
        if (!CopyFromProperty(prop, bytes, width)) return false;
        uint64_t raw = 0;
        for (size_t i = 0; i < width; ++i) {
            raw |= static_cast<uint64_t>(bytes[i]) << (8u * i);
        }
        if (width < 8) {
            const uint64_t sign_bit = uint64_t{1} << (width * 8u - 1u);
            if (raw & sign_bit) raw |= (~uint64_t{0}) << (width * 8u);
        }
        out = static_cast<int64_t>(raw);
        return true;
    }

    bool ReadBool(const PropertyInfo& prop, bool& out) const {
        uint8_t byte = 0;
        if (!CopyFromProperty(prop, &byte, sizeof(byte))) return false;
        out = byte != 0;
        return true;
    }

    bool ReadFloat(const PropertyInfo& prop, float& out) const {
        if (prop.Size >= 8 || prop.Size == 0) {
            double value = 0.0;
            if (CopyFromProperty(prop, &value, sizeof(value))) {
                out = static_cast<float>(value);
                return true;
            }
        }
        if (prop.Size >= 4 || prop.Size == 0) {
            float value = 0.0f;
            if (CopyFromProperty(prop, &value, sizeof(value))) {
                out = value;
                return true;
            }
        }
        return false;
    }

    bool ReadPointer(const PropertyInfo& prop, void*& out) const {
        size_t width = prop.Size > 0 ? std::min<size_t>(static_cast<size_t>(prop.Size), sizeof(void*))
                                     : sizeof(void*);
        if (width < 4) return false;
        uint8_t bytes[sizeof(void*)]{};
        if (!CopyFromProperty(prop, bytes, width)) return false;
        uint64_t raw = 0;
        for (size_t i = 0; i < width; ++i) {
            raw |= static_cast<uint64_t>(bytes[i]) << (8u * i);
        }
        out = reinterpret_cast<void*>(static_cast<uintptr_t>(raw));
        return true;
    }

    bool ReadString(const PropertyInfo& prop, std::string& out, size_t max_len = 160) const {
        const int32_t size = prop.Size;
        // FString is 16 bytes on x64 (TArray<wchar_t>: Data, Num, Max). Try it
        // first for string-sized properties so wide buffers are not misread as
        // narrow C strings.
        if (size >= static_cast<int32_t>(sizeof(FString)) || size == 0) {
            if (ReadFStringProperty(prop, out, max_len)) return true;
        }
        if (size >= static_cast<int32_t>(sizeof(void*)) || size == 0) {
            if (ReadPointerStringProperty(prop, out, max_len)) return true;
        }
        // FName is {int32 ComparisonIndex, int32 Number}; it is also 8 bytes,
        // so it is tried after the C-string pointer interpretation fails.
        if (size >= static_cast<int32_t>(sizeof(FName)) || size == 0) {
            if (ReadFNameProperty(prop, out, max_len)) return true;
        }
        return ReadInlineStringProperty(prop, out, max_len);
    }

    int64_t GetIntAt(std::initializer_list<const char*> aliases, size_t positional_index,
                     int64_t fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            int64_t value = fallback;
            return ReadInt(*prop, value) ? value : fallback;
        }
        const auto ordered = OrderedParameters();
        if (positional_index < ordered.size()) {
            int64_t value = fallback;
            if (ReadInt(*ordered[positional_index], value)) return value;
        }
        return fallback;
    }

    int64_t GetInt(std::initializer_list<const char*> aliases, int64_t fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            int64_t value = fallback;
            return ReadInt(*prop, value) ? value : fallback;
        }
        return fallback;
    }

    bool GetBool(std::initializer_list<const char*> aliases, bool fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            bool value = fallback;
            return ReadBool(*prop, value) ? value : fallback;
        }
        return fallback;
    }

    float GetFloatAt(std::initializer_list<const char*> aliases, size_t positional_index,
                     float fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            float value = fallback;
            return ReadFloat(*prop, value) ? value : fallback;
        }
        const auto ordered = OrderedParameters();
        if (positional_index < ordered.size()) {
            float value = fallback;
            if (ReadFloat(*ordered[positional_index], value)) return value;
        }
        return fallback;
    }

    float GetFloat(std::initializer_list<const char*> aliases, float fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            float value = fallback;
            return ReadFloat(*prop, value) ? value : fallback;
        }
        return fallback;
    }

    void* GetPointer(std::initializer_list<const char*> aliases, void* fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            void* value = fallback;
            return ReadPointer(*prop, value) ? value : fallback;
        }
        return fallback;
    }

    void* GetPointerAt(std::initializer_list<const char*> aliases, void* fallback) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            void* value = fallback;
            return ReadPointer(*prop, value) ? value : fallback;
        }
        const auto ordered = OrderedParameters();
        // Pick the first pointer-sized parameter when the build renamed the
        // argument. Small enum/bool parameters are skipped.
        for (const PropertyInfo* prop : ordered) {
            if (prop->Size > 0 && prop->Size < static_cast<int32_t>(sizeof(void*))) continue;
            void* value = fallback;
            if (ReadPointer(*prop, value)) return value;
        }
        return fallback;
    }

    std::string GetString(std::initializer_list<const char*> aliases,
                          const PropertyInfo** matched = nullptr) const {
        if (const PropertyInfo* prop = Find(aliases)) {
            if (matched) *matched = prop;
            std::string value;
            if (ReadString(*prop, value)) return value;
            return {};
        }
        return {};
    }

    std::vector<std::string> GetSupportHeroes() const {
        if (const PropertyInfo* array = Find({"supportheroes", "supportsquad", "supportheroids",
                                              "supportteam", "supportheroesarray", "supports"})) {
            std::vector<std::string> values = ReadStringArray(*array);
            if (!values.empty()) return values;
        }
        std::vector<std::string> values;
        for (const PropertyInfo* prop : OrderedParameters()) {
            const std::string normalized = NormalizeParamName(prop->Name);
            if (normalized == "supportcount" || normalized == "supportheroes" ||
                normalized == "supportteam" || normalized == "supports" ||
                normalized.rfind("supportheroes", 0) == 0) {
                continue;
            }
            const bool looks_like_support =
                normalized.rfind("supporthero", 0) == 0 ||
                normalized.rfind("supportsoldier", 0) == 0 ||
                normalized.rfind("supportslot", 0) == 0 ||
                normalized.rfind("supportninja", 0) == 0 ||
                normalized.rfind("supportconstructor", 0) == 0 ||
                normalized.rfind("supportoutlander", 0) == 0;
            if (!looks_like_support) continue;
            std::string hero;
            if (ReadString(*prop, hero) && !hero.empty()) {
                values.push_back(std::move(hero));
                if (values.size() >= 6) break;
            }
        }
        return values;
    }

    const PropertyInfo* FindContaining(std::initializer_list<const char*> fragments,
                                       std::initializer_list<const char*> excludes = {}) const {
        const auto ordered = OrderedParameters();
        for (const char* fragment : fragments) {
            const std::string wanted = NormalizeParamName(fragment);
            if (wanted.empty()) continue;
            for (const PropertyInfo* prop : ordered) {
                const std::string normalized = NormalizeParamName(prop->Name);
                if (normalized.find(wanted) == std::string::npos) continue;
                bool excluded = false;
                for (const char* exclude : excludes) {
                    const std::string blocked = NormalizeParamName(exclude);
                    if (!blocked.empty() && normalized.find(blocked) != std::string::npos) {
                        excluded = true;
                        break;
                    }
                }
                if (!excluded) return prop;
            }
        }
        return nullptr;
    }

private:
    bool InBuffer(const PropertyInfo& prop, size_t width) const noexcept {
        if (!resolved_ || prop.Offset < 0 || width == 0) return false;
        const size_t offset = static_cast<size_t>(prop.Offset);
        return offset <= buffer_size_ && width <= buffer_size_ - offset;
    }

    bool CopyFromProperty(const PropertyInfo& prop, void* out, size_t width) const {
        if (!out || !InBuffer(prop, width)) return false;
        return ReflectionResolver::Instance().ReadBytes(
            buffer_ + static_cast<size_t>(prop.Offset), out, width);
    }

    static bool ReadMemoryBytes(uintptr_t address, void* out, size_t width) {
        if (address < 0x10000 || !out || width == 0) return false;
        return ReflectionResolver::Instance().ReadBytes(
            reinterpret_cast<const void*>(address), out, width);
    }

    static bool ReadCStringAt(uintptr_t address, std::string& out, size_t max_len) {
        if (address < 0x10000) return false;
        auto& reflection = ReflectionResolver::Instance();
        std::string value;
        value.reserve(std::min<size_t>(32, max_len));
        for (size_t i = 0; i < max_len; ++i) {
            char c = '\0';
            if (!reflection.ReadBytes(reinterpret_cast<const void*>(address + i), &c, 1)) {
                return false;
            }
            if (c == '\0') {
                if (value.empty()) return false;
                out = std::move(value);
                return true;
            }
            if (!IsPrintableTextChar(static_cast<unsigned char>(c))) return false;
            value.push_back(c);
        }
        return false;
    }

    static bool ReadFStringAt(uintptr_t address, std::string& out, size_t max_len) {
        auto& reflection = ReflectionResolver::Instance();
        FString str{};
        if (!ReadMemoryBytes(address, &str, sizeof(str))) return false;
        if (!str.Data || str.NumElements <= 0 || str.NumElements > 4096) return false;
        const int32_t limit = std::min<int32_t>(str.NumElements, 1024);
        if (!reflection.IsReadable(str.Data,
                                   static_cast<size_t>(limit) * sizeof(wchar_t))) {
            return false;
        }
        std::string value;
        value.reserve(std::min<size_t>(32, max_len));
        for (int32_t i = 0; i < limit; ++i) {
            wchar_t wide = L'\0';
            if (!ReadMemoryBytes(reinterpret_cast<uintptr_t>(str.Data) +
                                     static_cast<uintptr_t>(i) * sizeof(wchar_t),
                                 &wide, sizeof(wide))) {
                return false;
            }
            if (wide == L'\0') break;
            if (wide < 0x20 || wide > 0x7E) return false;
            if (value.size() >= max_len) return false;
            value.push_back(static_cast<char>(wide));
        }
        if (value.empty()) return false;
        out = std::move(value);
        return true;
    }

    static bool ReadFNameAt(uintptr_t address, std::string& out, size_t max_len) {
        auto& reflection = ReflectionResolver::Instance();
        FName name{};
        if (!ReadMemoryBytes(address, &name, sizeof(name))) return false;
        const std::string value = reflection.ResolveFName(name);
        if (value.empty() || value.size() > max_len) return false;
        for (unsigned char c : value) {
            if (!IsPrintableTextChar(c)) return false;
        }
        out = value;
        return true;
    }

    bool ReadFStringProperty(const PropertyInfo& prop, std::string& out,
                             size_t max_len) const {
        if (!InBuffer(prop, sizeof(FString))) return false;
        return ReadFStringAt(reinterpret_cast<uintptr_t>(buffer_) +
                                 static_cast<uintptr_t>(prop.Offset),
                             out, max_len);
    }

    bool ReadPointerStringProperty(const PropertyInfo& prop, std::string& out,
                                   size_t max_len) const {
        void* pointer = nullptr;
        if (!ReadPointer(prop, pointer) || !pointer) return false;
        return ReadCStringAt(reinterpret_cast<uintptr_t>(pointer), out, max_len);
    }

    bool ReadFNameProperty(const PropertyInfo& prop, std::string& out,
                           size_t max_len) const {
        if (!InBuffer(prop, sizeof(FName))) return false;
        return ReadFNameAt(reinterpret_cast<uintptr_t>(buffer_) +
                               static_cast<uintptr_t>(prop.Offset),
                           out, max_len);
    }

    bool ReadInlineStringProperty(const PropertyInfo& prop, std::string& out,
                                  size_t max_len) const {
        if (!resolved_ || prop.Offset < 0) return false;
        const size_t offset = static_cast<size_t>(prop.Offset);
        if (offset >= buffer_size_) return false;
        const size_t available = buffer_size_ - offset;
        const size_t declared = prop.Size > 0 ? static_cast<size_t>(prop.Size) : available;
        const size_t width = std::min(available, std::min(declared, max_len + 1));
        if (width == 0) return false;
        std::string value;
        value.reserve(width);
        bool terminated = false;
        const uintptr_t start = reinterpret_cast<uintptr_t>(buffer_) + offset;
        for (size_t i = 0; i < width; ++i) {
            char c = '\0';
            if (!ReadMemoryBytes(start + i, &c, 1)) return false;
            if (c == '\0') {
                terminated = true;
                break;
            }
            if (!IsPrintableTextChar(static_cast<unsigned char>(c))) return false;
            value.push_back(c);
        }
        if (value.empty()) return false;
        if (!terminated && declared > max_len) return false;
        out = std::move(value);
        return true;
    }

    std::vector<std::string> ReadStringArray(const PropertyInfo& prop) const {
        if (prop.Size > 0 && prop.Size < 16) return {};
        uint8_t header[16]{};
        if (!CopyFromProperty(prop, header, sizeof(header))) return {};
        uint64_t data = 0;
        int32_t num = 0;
        int32_t max = 0;
        std::memcpy(&data, header, sizeof(data));
        std::memcpy(&num, header + sizeof(data), sizeof(num));
        std::memcpy(&max, header + sizeof(data) + sizeof(num), sizeof(max));
        (void)max;
        if (data < 0x10000 || num <= 0 || num > 64) return {};
        const size_t count = std::min<size_t>(static_cast<size_t>(num), 6);
        const uintptr_t base = static_cast<uintptr_t>(data);
        auto& reflection = ReflectionResolver::Instance();

        // TArray<FString> (most common reflected hero list).
        if (reflection.IsReadable(reinterpret_cast<const void*>(base),
                                  count * sizeof(FString))) {
            std::vector<std::string> values;
            bool ok = true;
            for (size_t i = 0; i < count && ok; ++i) {
                std::string hero;
                if (!ReadFStringAt(base + i * sizeof(FString), hero, 160) || hero.empty()) {
                    ok = false;
                    break;
                }
                values.push_back(std::move(hero));
            }
            if (ok && !values.empty()) return values;
        }
        // TArray<const char*> / TArray<FString*> legacy pointer array.
        if (reflection.IsReadable(reinterpret_cast<const void*>(base),
                                  count * sizeof(void*))) {
            std::vector<std::string> values;
            bool ok = true;
            for (size_t i = 0; i < count && ok; ++i) {
                const char* raw = nullptr;
                if (!ReadMemoryBytes(base + i * sizeof(void*), &raw, sizeof(raw)) || !raw) {
                    ok = false;
                    break;
                }
                std::string hero;
                if (!ReadCStringAt(reinterpret_cast<uintptr_t>(raw), hero, 160) ||
                    hero.empty()) {
                    ok = false;
                    break;
                }
                values.push_back(std::move(hero));
            }
            if (ok && !values.empty()) return values;
        }
        // TArray<FName>.
        if (reflection.IsReadable(reinterpret_cast<const void*>(base),
                                  count * sizeof(FName))) {
            std::vector<std::string> values;
            bool ok = true;
            for (size_t i = 0; i < count && ok; ++i) {
                std::string hero;
                if (!ReadFNameAt(base + i * sizeof(FName), hero, 160) || hero.empty()) {
                    ok = false;
                    break;
                }
                values.push_back(std::move(hero));
            }
            if (ok && !values.empty()) return values;
        }
        return {};
    }

    const uint8_t* buffer_ = nullptr;
    size_t buffer_size_ = 0;
    std::vector<PropertyInfo> properties_;
    int32_t reflected_buffer_size_ = 0;
    bool resolved_ = false;
};

void UpdateStwAccountFromObject(ProjectR::STW::StwCampaignManager& stw, void* object) {
    if (!object) return;
    auto& reflection = ReflectionResolver::Instance();
    if (!reflection.IsInitialized()) return;
    auto* controller = static_cast<UObject*>(object);
    if (!reflection.IsValidObject(controller)) return;
    const std::string account = ProjectR::UE::ControllerAccountId(controller);
    if (!account.empty()) stw.SetPlayerAccount(account);
}

} // namespace

bool DispatchIncomingProcessEventRpc(const std::string& function_name,
                                     void* object,
                                     const void* params,
                                     size_t params_size) {
    if (!ProjectR::Security::ValidateIncomingRpcPayload(function_name, object, params, params_size)) {
        return false;
    }

    auto& stw = ProjectR::STW::StwCampaignManager::Get();
    auto& modern = ProjectR::Gameplay::ModernMechanicsManager::Get();
    const ReflectedArguments args(object, function_name, params, params_size);

    // ----- Save the World campaign RPCs -----
    if (IsName(function_name, {"ServerStartSTWMission", "ServerStartStwMission", "ServerStartMission",
                               "StartSTWMission", "StartMission"})) {
        StwMissionStartRpc start{};
        if (args.Resolved()) {
            start.zone = static_cast<uint8_t>(std::clamp<int64_t>(
                args.GetIntAt({"zone", "zoneid", "theater", "theaterid", "zoneindex"}, 0,
                              start.zone),
                1, 7));
            start.objective = static_cast<uint8_t>(std::clamp<int64_t>(
                args.GetIntAt({"objective", "objectiveid", "objectivetype", "missiontype",
                               "missionobjective"},
                              1, start.objective),
                0, 5));
            start.ssd_level = static_cast<int32_t>(args.GetIntAt(
                {"ssdlevel", "ssd", "ssdlevelid", "stormshieldlevel",
                 "stormshielddefenselevel", "defenselevel"},
                2, start.ssd_level));
        } else if (params && params_size > 0) {
            start.zone = ReadByteAt(params, params_size, 0, start.zone);
            start.objective = ReadByteAt(params, params_size, 1, start.objective);
            start.ssd_level = ReadIntAt(params, params_size, 4, start.ssd_level);
        }
        const uint8_t zone_value = std::clamp<uint8_t>(start.zone, 1, 7);
        const uint8_t objective_value = std::clamp<uint8_t>(start.objective, 0, 5);
        UpdateStwAccountFromObject(stw, object);
        stw.StartMission(static_cast<ProjectR::STW::StwZone>(zone_value),
                         static_cast<ProjectR::STW::MissionObjectiveType>(objective_value),
                         start.ssd_level);
        return true;
    }
    if (IsName(function_name, {"ServerCompleteSTWMission", "ServerCompleteStwMission",
                               "ServerCompleteMission", "CompleteSTWMission", "CompleteStwMission"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.CompleteMission();
        return true;
    }
    if (IsName(function_name, {"OnMskCrystalDestroyed", "ServerMskCrystalDestroyed",
                               "ServerDamageMskCrystal", "DamageMskCrystal"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.OnMskCrystalDestroyed();
        return true;
    }
    if (IsName(function_name, {"OnMskHornBroken", "ServerMskHornBroken", "ServerDamageMskHorn",
                               "DamageMskHorn"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.OnMskHornBroken();
        return true;
    }
    if (IsName(function_name, {"OnMskDefeated", "ServerMskDefeated", "ServerMskVictory", "MskVictory"})) {
        UpdateStwAccountFromObject(stw, object);
        stw.GrantMskMythicCache();
        return true;
    }
    if (IsName(function_name, {"ServerCraftSchematic", "CraftSchematic", "CraftWorldItem", "ServerCraftWorldItem"})) {
        const bool world_item = IsName(function_name, {"CraftWorldItem", "ServerCraftWorldItem"});
        std::string schematic_id;
        int32_t tier = 1;
        if (args.Resolved()) {
            const PropertyInfo* schematic_prop =
                args.Find({"schematicid", "schematic", "schematicname", "schematictemplate",
                           "itemid", "recipeid", "id"});
            if (!schematic_prop) {
                schematic_prop = args.FindContaining({"schematic", "recipe"},
                                                     {"tier", "level"});
            }
            if (schematic_prop) args.ReadString(*schematic_prop, schematic_id);
            const int64_t reflected_tier = args.GetIntAt(
                {"tier", "crafttier", "schematictier", "itemtier", "level", "rarity"}, 1, 1);
            tier = reflected_tier > 0 ? static_cast<int32_t>(reflected_tier) : 1;
            if (schematic_id.empty()) return false;
        } else {
            SchematicCraftRpc craft{};
            if (ReadStruct(params, params_size, craft) && craft.schematic_id) {
                schematic_id = ReadBoundedCString(craft.schematic_id);
            }
            if (schematic_id.empty()) schematic_id = ReadStringField(params, params_size);
            const int64_t legacy_tier =
                ReadIntAt(params, params_size, 8, craft.tier > 0 ? craft.tier : 1);
            tier = legacy_tier > 0 ? static_cast<int32_t>(legacy_tier) : 1;
            if (schematic_id.empty()) return false;
        }
        return world_item ? stw.CraftWorldItem(object, schematic_id, tier)
                          : stw.CraftSchematic(object, schematic_id, tier);
    }
    if (IsName(function_name, {"ServerApplyHeroLoadout", "ApplyHeroLoadout"})) {
        ProjectR::STW::HeroLoadout loadout;
        if (args.Resolved()) {
            const PropertyInfo* commander = args.Find(
                {"commanderid", "commander", "commanderhero", "commanderheroid",
                 "commanderheroes", "primaryhero", "leadhero"});
            if (!commander) {
                commander = args.FindContaining({"commander", "leadhero"},
                                                {"perk", "support"});
            }
            if (commander) args.ReadString(*commander, loadout.commander_id);

            const PropertyInfo* team_perk = args.Find(
                {"teamperkid", "teamperk", "perktemplate", "teamperktemplate", "perk"});
            if (!team_perk) {
                team_perk = args.FindContaining({"teamperk", "perk"}, {"commander"});
            }
            if (team_perk) args.ReadString(*team_perk, loadout.team_perk_id);

            loadout.support_heroes = args.GetSupportHeroes();
        } else {
            HeroLoadoutRpc rpc{};
            if (ReadStruct(params, params_size, rpc)) {
                loadout.commander_id = ReadBoundedCString(rpc.commander_id);
                loadout.team_perk_id = ReadBoundedCString(rpc.team_perk_id);
                if (rpc.support_heroes && rpc.support_count > 0) {
                    const uint32_t count = std::min<uint32_t>(rpc.support_count, 6);
                    for (uint32_t i = 0; i < count; ++i) {
                        const char* hero = nullptr;
                        auto& reflection = ReflectionResolver::Instance();
                        if (!reflection.ReadBytes(rpc.support_heroes + i, &hero, sizeof(hero)) || !hero) {
                            continue;
                        }
                        std::string hero_id = ReadBoundedCString(hero);
                        if (!hero_id.empty()) loadout.support_heroes.push_back(std::move(hero_id));
                    }
                }
            }
            if (loadout.commander_id.empty()) loadout.commander_id = ReadStringField(params, params_size);
        }
        if (loadout.commander_id.empty()) return false;
        stw.ApplyHeroLoadout(object, loadout);
        return true;
    }

    // ----- Followers, DBNO, Reboot Van, Wingsuit and Simple Building RPCs -----
    if (IsName(function_name, {"ServerSpawnHireableFollower", "ServerHireFollowerNpc", "HireFollowerNpc"})) {
        std::string npc_template;
        if (args.Resolved()) {
            const PropertyInfo* npc_prop = args.Find(
                {"npctemplate", "npctemplateid", "npctypetemplate", "npc", "followertemplate",
                 "templateid", "template", "follower"});
            if (!npc_prop) {
                npc_prop = args.FindContaining({"npc", "follower", "template"});
            }
            if (npc_prop) args.ReadString(*npc_prop, npc_template);
        } else {
            FollowerHireRpc rpc{};
            if (ReadStruct(params, params_size, rpc) && rpc.npc_template) {
                npc_template = ReadBoundedCString(rpc.npc_template);
            }
            if (npc_template.empty()) npc_template = ReadStringField(params, params_size);
        }
        modern.HireFollowerNpc(object, npc_template);
        return true;
    }
    if (IsName(function_name, {"ExecuteFollowerCommand", "ServerExecuteFollowerCommand",
                               "ServerIssueFollowerCommand", "IssueFollowerCommand"})) {
        const uint8_t default_command =
            static_cast<uint8_t>(ProjectR::Gameplay::FollowerCommand::Follow);
        uint8_t command_id = default_command;
        void* target_actor = nullptr;
        if (args.Resolved()) {
            const int64_t command_value = args.GetIntAt(
                {"command", "commandid", "followercommand", "ordertype", "order"}, 0,
                default_command);
            command_id = static_cast<uint8_t>(std::clamp<int64_t>(command_value, 0, 4));
            target_actor = args.GetPointerAt(
                {"targetactor", "target", "targetnpc", "targetpawn", "actor"}, nullptr);
        } else {
            FollowerCommandRpc rpc{};
            if (ReadStruct(params, params_size, rpc)) {
                target_actor = rpc.target_actor;
            } else if (params && params_size >= sizeof(void*) * 2) {
                std::memcpy(&target_actor, static_cast<const uint8_t*>(params) + sizeof(void*),
                            sizeof(void*));
            }
            command_id = std::clamp<uint8_t>(
                params_size >= 1 ? ReadByteAt(params, params_size, 0, default_command)
                                 : default_command,
                0, 4);
        }
        modern.IssueFollowerCommand(object,
                                    static_cast<ProjectR::Gameplay::FollowerCommand>(command_id),
                                    target_actor);
        return true;
    }
    if (IsName(function_name, {"ServerStartSelfRevive", "ServerSelfRevive", "TryStartSelfRevive",
                               "ServerTryStartSelfRevive"})) {
        modern.TryStartSelfRevive(object);
        return true;
    }
    if (IsName(function_name, {"ServerCancelSelfRevive", "ServerDamageCancelSelfRevive",
                               "ServerOnPawnDamaged", "OnPawnDamaged"})) {
        modern.OnPawnDamaged(object);
        return true;
    }
    if (IsName(function_name, {"EnableDrivableRebootVan", "ServerEnableDrivableRebootVan",
                               "ServerSetDrivableRebootVanMode"})) {
        modern.EnableDrivableRebootVan(object);
        return true;
    }
    if (IsName(function_name, {"ServerExecuteSquadReboot", "ServerTriggerMobileRebootPulse",
                               "TriggerMobileRebootPulse", "ServerRebootVanPulse"})) {
        void* instigator = nullptr;
        if (args.Resolved()) {
            instigator = args.GetPointerAt(
                {"instigatorcontroller", "instigator", "controller", "ownercontroller",
                 "rebootinstigator"},
                nullptr);
        } else {
            RebootPulseRpc rpc{};
            if (ReadStruct(params, params_size, rpc)) {
                instigator = rpc.instigator_controller;
            } else if (params && params_size >= sizeof(void*)) {
                std::memcpy(&instigator, params, sizeof(void*));
            }
        }
        modern.TriggerMobileRebootPulse(object, instigator);
        return true;
    }
    if (IsName(function_name, {"ServerActivateWingsuitGlide", "ServerDeployWingsuit", "DeployWingsuit"})) {
        modern.DeployWingsuit(object);
        return true;
    }
    if (IsName(function_name, {"ServerUpdateWingsuitKinematics", "ServerUpdateWingsuitFlight",
                               "UpdateWingsuitFlight"})) {
        float pitch = 0.0f;
        float delta_seconds = 0.0f;
        if (args.Resolved()) {
            const PropertyInfo* pitch_prop = args.Find(
                {"pitch", "pitchdegrees", "camerapitchdegrees", "camerapitch", "glidepitch"});
            const PropertyInfo* forward_prop = args.Find(
                {"forwardspeed", "flightspeed", "forwardvelocity", "speed", "velocity"});
            const float fallback_delta =
                args.GetFloatAt({"deltaseconds", "deltatime", "dt", "delta", "stepseconds"}, 2,
                                0.0f);
            delta_seconds = fallback_delta;
            float forward_speed = 0.0f;
            const bool have_forward =
                forward_prop && args.ReadFloat(*forward_prop, forward_speed);
            if (pitch_prop) {
                float reflected_pitch = 0.0f;
                if (args.ReadFloat(*pitch_prop, reflected_pitch)) pitch = reflected_pitch;
            } else if (have_forward) {
                // ForwardSpeed/SinkRate/DeltaTime payload: invert forward speed
                // into a pitch in the wingsuit clamp range.
                pitch = std::clamp((1450.0f - forward_speed) / 18.0f, -65.0f, 45.0f);
            } else if (const PropertyInfo* speed_prop =
                           args.FindContaining({"speed", "velocity"}, {"delta", "sink"})) {
                if (args.ReadFloat(*speed_prop, forward_speed)) {
                    pitch = std::clamp((1450.0f - forward_speed) / 18.0f, -65.0f, 45.0f);
                }
            }
        } else {
            pitch = ReadFloatAt(params, params_size, 0, 0.0f);
            delta_seconds = ReadFloatAt(params, params_size, 4, 0.0f);
            if (params && params_size >= sizeof(float) * 3) {
                // Raw kinematics payload (ForwardSpeed, SinkRate, DeltaTime):
                // invert forward speed into a pitch in the wingsuit clamp range.
                const float forward_speed = ReadFloatAt(params, params_size, 0, 1450.0f);
                delta_seconds = ReadFloatAt(params, params_size, 8, 0.0f);
                pitch = std::clamp((1450.0f - forward_speed) / 18.0f, -65.0f, 45.0f);
            } else if (params && params_size >= sizeof(WingsuitFlightRpc)) {
                WingsuitFlightRpc rpc{};
                std::memcpy(&rpc, params, sizeof(rpc));
                pitch = rpc.pitch_degrees;
                delta_seconds = rpc.delta_seconds;
            }
        }
        modern.UpdateWingsuitFlight(object, pitch, delta_seconds);
        return true;
    }
    if (IsName(function_name, {"ServerPlaceSimpleBuildingPiece", "ServerExecuteSimpleBuild",
                               "ExecuteSimpleBuild"})) {
        float pitch = 0.0f;
        float trace = 0.0f;
        if (args.Resolved()) {
            pitch = args.GetFloatAt(
                {"camerapitchdegrees", "camerapitch", "pitchdegrees", "pitch", "buildpitch"}, 0,
                0.0f);
            trace = args.GetFloatAt(
                {"tracedistancecm", "tracedistance", "trace", "distance", "builddistance"}, 1,
                0.0f);
        } else {
            SimpleBuildRpc rpc{};
            if (ReadStruct(params, params_size, rpc)) {
                pitch = rpc.camera_pitch_degrees;
                trace = rpc.trace_distance_cm;
            } else {
                pitch = ReadFloatAt(params, params_size, 0, 0.0f);
                trace = ReadFloatAt(params, params_size, 4, 0.0f);
            }
        }
        modern.ExecuteSimpleBuild(object, pitch, trace);
        return true;
    }

    return false;
}

} // namespace ProjectR::Rpc
