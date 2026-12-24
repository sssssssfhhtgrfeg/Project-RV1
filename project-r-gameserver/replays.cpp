#include "replays.h"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <sstream>
#include <thread>
#include <utility>

namespace ProjectR::Server {

namespace {

constexpr size_t kMaxReplayEvents = 4096;
constexpr size_t kMaxReplayNameLength = 160;
constexpr int kMaxEliminationEvents = 1000;

std::string LowerAscii(std::string value) {
    for (char& c : value) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return value;
}

std::string TrimAscii(const std::string& value) {
    size_t begin = 0;
    while (begin < value.size() && std::isspace(static_cast<unsigned char>(value[begin]))) ++begin;
    size_t end = value.size();
    while (end > begin && std::isspace(static_cast<unsigned char>(value[end - 1]))) --end;
    return value.substr(begin, end - begin);
}

bool ContainsNoCase(const std::string& haystack, const char* needle) {
    return LowerAscii(haystack).find(LowerAscii(needle ? needle : "")) != std::string::npos;
}

std::string EnvironmentString(const char* name) {
#ifdef _WIN32
    // Use the Win32 API on MSVC so /W4 /WX does not emit CRT C4996 for getenv.
    char buffer[2048]{};
    const DWORD length = GetEnvironmentVariableA(name, buffer, static_cast<DWORD>(sizeof(buffer)));
    if (length == 0 || length >= static_cast<DWORD>(sizeof(buffer))) return std::string();
    return std::string(buffer, length);
#else
    const char* value = std::getenv(name);
    return value ? std::string(value) : std::string();
#endif
}

bool ParseBoolText(const std::string& raw, bool fallback) {
    const std::string value = LowerAscii(TrimAscii(raw));
    if (value.empty()) return fallback;
    if (value == "0" || value == "false" || value == "off" || value == "no" ||
        value == "disabled") {
        return false;
    }
    if (value == "1" || value == "true" || value == "on" || value == "yes" ||
        value == "enabled") {
        return true;
    }
    return fallback;
}

std::string EscapeJson(const std::string& value) {
    std::string out;
    out.reserve(value.size() + 8);
    for (unsigned char c : value) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\b': out += "\\b"; break;
            case '\f': out += "\\f"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) {
                    static const char* hex = "0123456789abcdef";
                    out += "\\u00";
                    out.push_back(hex[(c >> 4) & 0x0F]);
                    out.push_back(hex[c & 0x0F]);
                } else {
                    out.push_back(static_cast<char>(c));
                }
                break;
        }
    }
    return out;
}

std::string SanitizeNameComponent(const std::string& raw, const std::string& fallback) {
    std::string out;
    out.reserve(std::min(raw.size(), kMaxReplayNameLength));
    for (char c : raw) {
        const unsigned char u = static_cast<unsigned char>(c);
        if (std::isalnum(u) || c == '.' || c == '_' || c == '-' || c == ' ') {
            out.push_back(c);
        } else if (c == '/' || c == '\\' || c == ':' || c == '"' || c == '\'' ||
                   c == '|' || c == '<' || c == '>' || c == '?' || c == '*') {
            out.push_back('_');
        } else if (u >= 0x20 && u < 0x7F) {
            out.push_back(c);
        }
    }
    out = TrimAscii(out);
    if (out.size() > kMaxReplayNameLength) out.resize(kMaxReplayNameLength);
    return out.empty() ? fallback : out;
}

std::string SafeArtifactFileName(const std::string& raw) {
    std::string out;
    out.reserve(raw.size() + 16);
    for (char c : raw) {
        const unsigned char u = static_cast<unsigned char>(c);
        if (std::isalnum(u) || c == '.' || c == '_' || c == '-') {
            out.push_back(c);
        } else {
            out.push_back('_');
        }
    }
    while (out.find("..") != std::string::npos) {
        const size_t pos = out.find("..");
        out.replace(pos, 2, "__");
    }
    while (!out.empty() && (out.front() == '.' || out.front() == ' ')) out.erase(0, 1);
    if (out.size() > 140) out.resize(140);
    if (out.empty()) out = "replay";
    out += ".replay.json";
    return out;
}

std::string FormatDouble(double value) {
    if (!std::isfinite(value)) value = 0.0;
    std::ostringstream out;
    out << std::fixed << std::setprecision(3) << value;
    return out.str();
}

std::string EventJson(const ReplayEvent& event) {
    std::ostringstream out;
    out << "{";
    out << "\"type\":\"" << EscapeJson(event.Type) << "\",";
    out << "\"actor\":\"" << EscapeJson(event.Actor) << "\",";
    out << "\"target\":\"" << EscapeJson(event.Target) << "\",";
    out << "\"weapon\":\"" << EscapeJson(event.Weapon) << "\",";
    out << "\"botId\":" << event.BotId << ",";
    out << "\"timeSeconds\":" << FormatDouble(event.TimeSeconds) << ",";
    out << "\"timestampMs\":" << static_cast<long long>(event.TimeSeconds * 1000.0) << ",";
    out << "\"detail\":\"" << EscapeJson(event.Detail) << "\"";
    out << "}";
    return out.str();
}

// A UE FString is a TArray<wchar_t>: 8-byte data pointer, 4-byte num, 4-byte max.
// Kept layout-compatible on x64 for UFunction parameter buffers.
struct InlineFString {
    const wchar_t* Data = nullptr;
    int32_t Num = 0;
    int32_t Max = 0;
};
static_assert(sizeof(InlineFString) == 16, "FString layout must stay 16 bytes on x64");

std::wstring WidenAscii(const std::string& value) {
    std::wstring out;
    out.reserve(value.size());
    for (unsigned char c : value) {
        out.push_back(c < 0x80 ? static_cast<wchar_t>(c) : static_cast<wchar_t>('?'));
    }
    return out;
}

InlineFString MakeInlineFString(const std::wstring& value, const wchar_t* fallback) {
    InlineFString fs;
    fs.Data = value.empty() ? fallback : value.c_str();
    fs.Num = static_cast<int32_t>(value.size());
    fs.Max = static_cast<int32_t>(value.size() + 1);
    return fs;
}

bool AppendStringArgument(const ProjectR::UE::PropertyInfo& param, const InlineFString& fs,
                          std::vector<ProjectR::UE::FunctionArg>& args) {
    if (param.Size >= 8 || param.Size == 0) {
        if (param.Size > 0 && param.Size < static_cast<int32_t>(sizeof(InlineFString))) {
            const void* pointer = &fs;
            args.push_back(ProjectR::UE::FunctionArg::Raw(param.Name, &pointer, sizeof(pointer)));
        } else {
            args.push_back(ProjectR::UE::FunctionArg::Raw(param.Name, &fs, sizeof(fs)));
        }
        return true;
    }
    return false;
}

const char* const kStartRecordingName = "StartRecordingReplay";
const char* const kStopRecordingName = "StopRecordingReplay";

#ifdef _MSC_VER
bool SehCallFunctionOnRaw(const ProjectR::UE::ReflectionResolver* resolver,
                          ProjectR::UE::UObject* object, ProjectR::UE::UObject* function,
                          const std::vector<ProjectR::UE::FunctionArg>* args) {
    __try {
        return resolver->CallFunctionOn(object, function, *args, nullptr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool SehCallFunctionByNameRaw(const ProjectR::UE::ReflectionResolver* resolver,
                              ProjectR::UE::UObject* object, const std::string* name,
                              const std::vector<ProjectR::UE::FunctionArg>* args) {
    __try {
        return resolver->CallFunction(object, *name, *args, nullptr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}
#else
bool SehCallFunctionOnRaw(const ProjectR::UE::ReflectionResolver* resolver,
                          ProjectR::UE::UObject* object, ProjectR::UE::UObject* function,
                          const std::vector<ProjectR::UE::FunctionArg>* args) {
    try {
        return resolver->CallFunctionOn(object, function, *args, nullptr);
    } catch (...) {
        return false;
    }
}

bool SehCallFunctionByNameRaw(const ProjectR::UE::ReflectionResolver* resolver,
                              ProjectR::UE::UObject* object, const std::string* name,
                              const std::vector<ProjectR::UE::FunctionArg>* args) {
    try {
        return resolver->CallFunction(object, *name, *args, nullptr);
    } catch (...) {
        return false;
    }
}
#endif

ProjectR::UE::UObject* ResolveMethodOn(const ProjectR::UE::ReflectionResolver& resolver,
                                       ProjectR::UE::UObject* target, const char* name) {
    if (!target || !name) return nullptr;
    ProjectR::UE::UObject* function = nullptr;
    ProjectR::UE::UObject* klass = resolver.GetClass(target);
    if (klass && resolver.FindFunctionChecked(klass, name, &function)) return function;
    if (resolver.FindFunctionChecked(target, name, &function)) return function;
    return nullptr;
}

std::string BuildEliminationPayload(const std::string& killer, const std::string& victim,
                                    const std::string& weapon, bool victim_is_bot, int bot_id,
                                    bool killer_is_bot, double time_seconds) {
    std::ostringstream out;
    out << "{";
    out << "\"eventType\":\"elimination\",";
    out << "\"killer\":\"" << EscapeJson(killer) << "\",";
    out << "\"victim\":\"" << EscapeJson(victim) << "\",";
    out << "\"weapon\":\"" << EscapeJson(weapon) << "\",";
    out << "\"botId\":" << bot_id << ",";
    out << "\"isBot\":" << (victim_is_bot ? "true" : "false") << ",";
    out << "\"killerIsBot\":" << (killer_is_bot ? "true" : "false") << ",";
    out << "\"timestamp\":" << FormatDouble(time_seconds) << ",";
    out << "\"timestampMs\":" << static_cast<long long>(time_seconds * 1000.0);
    out << "}";
    return out.str();
}

std::string BuildLoadoutPayload(int bot_id, const std::string& bot_name,
                                const std::string& weapon_id, double time_seconds) {
    std::ostringstream out;
    out << "{";
    out << "\"eventType\":\"loadout\",";
    out << "\"botId\":" << bot_id << ",";
    out << "\"botName\":\"" << EscapeJson(bot_name) << "\",";
    out << "\"weapon\":\"" << EscapeJson(weapon_id) << "\",";
    out << "\"timestamp\":" << FormatDouble(time_seconds) << ",";
    out << "\"timestampMs\":" << static_cast<long long>(time_seconds * 1000.0);
    out << "}";
    return out.str();
}

} // namespace

ReplayRecorder::ReplayRecorder() {
    ReloadConfigurationLocked();
}

ReplayRecorder& ReplayRecorder::Instance() {
    static ReplayRecorder instance;
    return instance;
}

bool ReplayRecorder::RecordingEnabled() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Enabled_;
}

void ReplayRecorder::ReloadConfigurationLocked() {
    bool enabled = true;
    bool found = false;
    for (const char* key : {"PROJECTR_RECORD_REPLAYS", "PROJECTR_REPLAYS",
                            "PROJECTR_REPLAYS_ENABLED", "PROJECTR_ERAS_RECORD_REPLAYS"}) {
        const std::string raw = EnvironmentString(key);
        if (raw.empty()) continue;
        enabled = ParseBoolText(raw, true);
        found = true;
        break;
    }
    if (!found) enabled = true;
    Enabled_ = enabled;
}

void ReplayRecorder::ReloadConfiguration() {
    std::lock_guard<std::mutex> lock(Mutex_);
    ReloadConfigurationLocked();
}

void ReplayRecorder::SetRecordingEnabled(bool enabled) {
    std::lock_guard<std::mutex> lock(Mutex_);
    Enabled_ = enabled;
}

bool ReplayRecorder::InvokeConsoleCommandLocked(ProjectR::UE::UObject* controller,
                                                const std::string& command) {
    if (!controller) return false;
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized() || !resolver.IsValidObject(controller)) return false;
    ProjectR::UE::UObject* function = ResolveMethodOn(resolver, controller, "ConsoleCommand");
    if (!function || !resolver.IsValidObject(function)) return false;
    std::vector<ProjectR::UE::PropertyInfo> params;
    int32_t buffer_size = 0;
    if (!resolver.ResolveFunctionParams(function, params, buffer_size, nullptr) || params.empty()) {
        return false;
    }
    std::wstring wide = WidenAscii(command);
    InlineFString fs = MakeInlineFString(wide, L"");
    std::vector<ProjectR::UE::FunctionArg> args;
    bool command_assigned = false;
    for (const auto& param : params) {
        if (ContainsNoCase(param.Name, "command") || ContainsNoCase(param.Name, "cmd")) {
            if (!command_assigned) {
                AppendStringArgument(param, fs, args);
                command_assigned = true;
            }
        } else if (ContainsNoCase(param.Name, "log") || ContainsNoCase(param.Name, "write") ||
                   ContainsNoCase(param.Name, "print") || ContainsNoCase(param.Name, "echo")) {
            args.push_back(ProjectR::UE::FunctionArg::Bool(param.Name, false));
        }
    }
    if (!command_assigned) AppendStringArgument(params[0], fs, args);
    return SehCallFunctionOnRaw(&resolver, controller, function, &args);
}

void ReplayRecorder::ApplyEngineReplayCvarsLocked() {
    if (CvarsApplied_) return;
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return;
    bool applied = false;
    ProjectR::UE::UObject* controller = nullptr;
    for (const char* class_name : {"FortPlayerControllerAthena", "FortPlayerController",
                                   "PlayerController"}) {
        const auto objects = resolver.FindObjectsByClass(class_name, 4);
        for (ProjectR::UE::UObject* candidate : objects) {
            if (!candidate || !resolver.IsValidObject(candidate)) continue;
            const std::string name = resolver.GetObjectName(candidate);
            if (name.rfind("Default__", 0) == 0) continue;
            controller = candidate;
            break;
        }
        if (controller) break;
    }
    if (controller) {
        for (const char* line : {"demo.ClientRecordAsyncEndOfFrame 1", "bEnableReplays 1",
                                 "demo.RecordHz 30"}) {
            if (InvokeConsoleCommandLocked(controller, line)) applied = true;
        }
    }
    if (GameInstance_) {
        if (resolver.SetBoolProperty(GameInstance_, "bEnableReplays", true)) applied = true;
        if (resolver.SetBoolProperty(GameInstance_, "bRecordReplays", true)) applied = true;
        if (resolver.SetIntProperty(GameInstance_, "ClientRecordAsyncEndOfFrame", 1)) applied = true;
    }
    CvarsApplied_ = applied;
}

bool ReplayRecorder::ApplyConsoleCommand(const std::string& command,
                                         const std::string& argument) {
    std::string cmd = LowerAscii(TrimAscii(command));
    while (!cmd.empty() && (cmd.front() == '!' || cmd.front() == '/')) cmd.erase(0, 1);
    const std::string arg = TrimAscii(argument);
    if (cmd.empty()) return false;
    const bool is_stop = cmd == "stoprecordingreplay" || cmd == "stoprecording" ||
                         cmd == "demostop" || cmd == "stopdemo";
    const bool is_start = cmd == "startrecordingreplay" || cmd == "demorec" ||
                          cmd == "recordreplay";
    const bool is_cvar = cmd == "benablereplays" ||
                         cmd == "demo.clientrecordasyncendofframe" ||
                         cmd == "clientrecordasyncendofframe" || cmd == "demo.recordhz" ||
                         cmd == "demo.recording" || cmd == "recordreplays" ||
                         cmd == "demo.flushcheckpoint" || cmd == "flushcheckpoint";
    if (!is_stop && !is_start && !is_cvar) return false;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Enabled_) return false;
    if (is_stop) {
        if (!Recording_ && !Finalized_) return false;
        const bool ok = StopRecordingLocked("console_stop", false);
        return ok || Finalized_;
    }
    if (is_start) {
        ResolveReflectionLocked();
        if (!EngineAvailable_ || !GameInstance_) return false;
        if (Recording_ && !Finalized_ && EngineRecording_) return true;
        const std::string name =
            arg.empty() ? (ReplayName_.empty() ? BuildReplayName("Playlist_DefaultSolo", "Unknown")
                                              : ReplayName_)
                        : SanitizeNameComponent(arg, "ProjectR Replay");
        if (!InvokeStartRecordingLocked(GameInstance_, name, name)) {
            LastError_ = "StartRecordingReplay console command failed";
            return false;
        }
        if (!Recording_ || Finalized_) {
            Recording_ = true;
            Finalized_ = false;
            ++StartAttempts_;
        }
        EngineRecording_ = true;
        FallbackMode_ = false;
        ReplayName_ = name;
        FriendlyName_ = name;
        LastError_.clear();
        return true;
    }
    ResolveReflectionLocked();
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    ProjectR::UE::UObject* controller = nullptr;
    if (resolver.IsInitialized()) {
        for (const char* class_name : {"FortPlayerControllerAthena", "FortPlayerController",
                                       "PlayerController"}) {
            const auto objects = resolver.FindObjectsByClass(class_name, 4);
            for (ProjectR::UE::UObject* candidate : objects) {
                if (!candidate || !resolver.IsValidObject(candidate)) continue;
                if (resolver.GetObjectName(candidate).rfind("Default__", 0) == 0) continue;
                controller = candidate;
                break;
            }
            if (controller) break;
        }
    }
    const std::string line = arg.empty() ? cmd : (cmd + " " + arg);
    if (controller && InvokeConsoleCommandLocked(controller, line)) CvarsApplied_ = true;
    return true;
}

void ReplayRecorder::ResolveReflectionLocked() {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!CvarsApplied_) ApplyEngineReplayCvarsLocked();
    StartResolved_ = false;
    StopResolved_ = false;
    DemoNetDriverResolved_ = false;
    AddEventResolved_ = false;
    StartFunction_ = nullptr;
    StopFunction_ = nullptr;
    DemoNetDriver_ = nullptr;
    AddEventFunction_ = nullptr;
    FlushCheckpointFunction_ = nullptr;
    StopDemoFunction_ = nullptr;
    FlushNetDormancyFunction_ = nullptr;

    if (!resolver.IsInitialized()) {
        GameInstance_ = nullptr;
        EngineAvailable_ = false;
        FallbackMode_ = true;
        return;
    }

    ProjectR::UE::UObject* game_instance = nullptr;
    for (const char* class_name : {"FortGameInstance", "AthenaGameInstance", "GameInstance",
                                   "FortGameInstanceBase"}) {
        const auto objects = resolver.FindObjectsByClass(class_name, 16);
        for (ProjectR::UE::UObject* object : objects) {
            if (!object) continue;
            const std::string name = resolver.GetObjectName(object);
            if (name.empty() || name.rfind("Default__", 0) == 0) continue;
            game_instance = object;
            break;
        }
        if (game_instance) break;
    }
    GameInstance_ = game_instance;
    if (!GameInstance_) {
        EngineAvailable_ = false;
        FallbackMode_ = true;
        LastError_ = "UGameInstance is not available; replay recording runs in metadata fallback";
        return;
    }

    StartFunction_ = ResolveMethodOn(resolver, GameInstance_, kStartRecordingName);
    StopFunction_ = ResolveMethodOn(resolver, GameInstance_, kStopRecordingName);
    StartResolved_ = StartFunction_ != nullptr;
    StopResolved_ = StopFunction_ != nullptr;

    ProjectR::UE::UObject* driver = nullptr;
    for (const char* property_name : {"DemoNetDriver", "ReplayNetDriver", "NetDriver"}) {
        ProjectR::UE::UObject* candidate = nullptr;
        if (resolver.GetObjectProperty(GameInstance_, property_name, candidate) && candidate &&
            resolver.IsValidObject(candidate)) {
            const std::string class_name = resolver.GetClassName(candidate);
            if (property_name[0] != 'N' || ContainsNoCase(class_name, "Demo") ||
                ContainsNoCase(class_name, "Replay")) {
                driver = candidate;
                break;
            }
        }
    }
    if (!driver) {
        for (const char* class_name : {"DemoNetDriver", "ReplayNetDriver"}) {
            const auto drivers = resolver.FindObjectsByClass(class_name, 8);
            for (ProjectR::UE::UObject* candidate : drivers) {
                if (!candidate) continue;
                const std::string name = resolver.GetObjectName(candidate);
                if (name.rfind("Default__", 0) == 0) continue;
                driver = candidate;
                break;
            }
            if (driver) break;
        }
    }
    DemoNetDriver_ = driver;
    DemoNetDriverResolved_ = driver != nullptr;
    if (driver) {
        AddEventFunction_ = ResolveMethodOn(resolver, driver, "AddEvent");
        FlushCheckpointFunction_ = ResolveMethodOn(resolver, driver, "FlushCheckpoint");
        StopDemoFunction_ = ResolveMethodOn(resolver, driver, "StopDemo");
        FlushNetDormancyFunction_ = ResolveMethodOn(resolver, driver, "FlushNetDormancy");
        AddEventResolved_ = AddEventFunction_ != nullptr;
    }

    EngineAvailable_ = GameInstance_ && StartFunction_ && StopFunction_;
    if (!EngineAvailable_) {
        FallbackMode_ = true;
        LastError_ = "StartRecordingReplay/StopRecordingReplay not resolved; using metadata fallback";
    }
}

void ReplayRecorder::ResolveReflection() {
    std::lock_guard<std::mutex> lock(Mutex_);
    ResolveReflectionLocked();
}

std::string ReplayRecorder::BuildReplayName(const std::string& playlist,
                                            const std::string& build_version) const {
    const std::string override_name =
        TrimAscii(EnvironmentString("PROJECTR_REPLAY_NAME_OVERRIDE"));
    if (!override_name.empty()) {
        return SanitizeNameComponent(override_name, "ProjectR Replay");
    }
    const std::string playlist_part =
        SanitizeNameComponent(TrimAscii(playlist), "Playlist_DefaultSolo");
    const std::string build_part =
        SanitizeNameComponent(TrimAscii(build_version), "Unknown");
    std::string combined = playlist_part + " - " + build_part;
    if (combined.size() > kMaxReplayNameLength) combined.resize(kMaxReplayNameLength);
    return combined;
}

bool ReplayRecorder::InvokeStartRecordingLocked(ProjectR::UE::UObject* game_instance,
                                                const std::string& name,
                                                const std::string& friendly) {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return false;
    if (!game_instance) game_instance = GameInstance_;
    if (!game_instance || !resolver.IsValidObject(game_instance)) return false;
    if (!StartFunction_ || !resolver.IsValidObject(StartFunction_)) {
        ResolveReflectionLocked();
        if (!game_instance) game_instance = GameInstance_;
        if (!game_instance || !resolver.IsValidObject(game_instance)) return false;
    }

    const std::wstring wide_name = WidenAscii(name);
    const std::wstring wide_friendly = WidenAscii(friendly);
    InlineFString name_fs = MakeInlineFString(wide_name, L"Replay");
    InlineFString friendly_fs = MakeInlineFString(wide_friendly, L"Replay");

    std::vector<ProjectR::UE::PropertyInfo> params;
    int32_t buffer_size = 0;
    if (StartFunction_ && resolver.IsValidObject(StartFunction_)) {
        resolver.ResolveFunctionParams(StartFunction_, params, buffer_size, nullptr);
    }

    std::vector<ProjectR::UE::FunctionArg> args;
    bool name_assigned = false;
    bool friendly_assigned = false;
    for (const auto& param : params) {
        if (ContainsNoCase(param.Name, "option") || ContainsNoCase(param.Name, "additional")) {
            continue;
        }
        InlineFString* selected = nullptr;
        if (ContainsNoCase(param.Name, "friendly") || ContainsNoCase(param.Name, "display")) {
            if (!friendly_assigned) {
                selected = &friendly_fs;
                friendly_assigned = true;
            }
        } else if (ContainsNoCase(param.Name, "name") || ContainsNoCase(param.Name, "session") ||
                   ContainsNoCase(param.Name, "replay")) {
            if (!name_assigned) {
                selected = &name_fs;
                name_assigned = true;
            }
        } else if (!name_assigned) {
            selected = &name_fs;
            name_assigned = true;
        } else if (!friendly_assigned) {
            selected = &friendly_fs;
            friendly_assigned = true;
        }
        if (selected) AppendStringArgument(param, *selected, args);
    }

    if (!params.empty() && args.empty()) {
        LastError_ = "StartRecordingReplay parameter layout was not usable";
        return false;
    }

    const std::string function_name(kStartRecordingName);
    bool ok = false;
    if (StartFunction_ && resolver.IsValidObject(StartFunction_)) {
        ok = SehCallFunctionOnRaw(&resolver, game_instance, StartFunction_, &args);
    }
    if (!ok) ok = SehCallFunctionByNameRaw(&resolver, game_instance, &function_name, &args);
    if (!ok && !args.empty() && params.empty() && buffer_size == 0) {
        const std::vector<ProjectR::UE::FunctionArg> no_args;
        ok = SehCallFunctionByNameRaw(&resolver, game_instance, &function_name, &no_args);
    }
    return ok;
}

bool ReplayRecorder::InvokeStopRecordingLocked(ProjectR::UE::UObject* game_instance) {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return false;
    if (!game_instance) game_instance = GameInstance_;
    if (!game_instance || !resolver.IsValidObject(game_instance)) return false;
    if (!StopFunction_ || !resolver.IsValidObject(StopFunction_)) {
        ResolveReflectionLocked();
        if (!game_instance) game_instance = GameInstance_;
        if (!game_instance || !resolver.IsValidObject(game_instance)) return false;
    }

    const std::vector<ProjectR::UE::FunctionArg> no_args;
    bool ok = false;
    if (StopFunction_ && resolver.IsValidObject(StopFunction_)) {
        ok = SehCallFunctionOnRaw(&resolver, game_instance, StopFunction_, &no_args);
    }
    const std::string function_name(kStopRecordingName);
    if (!ok) ok = SehCallFunctionByNameRaw(&resolver, game_instance, &function_name, &no_args);
    return ok;
}

void ReplayRecorder::InvokeDemoFlushLocked() {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return;
    if ((!DemoNetDriver_ || !resolver.IsValidObject(DemoNetDriver_)) && Recording_) {
        ResolveReflectionLocked();
    }
    if (!DemoNetDriver_ || !resolver.IsValidObject(DemoNetDriver_)) return;
    const std::vector<ProjectR::UE::FunctionArg> no_args;
    if (FlushCheckpointFunction_ && resolver.IsValidObject(FlushCheckpointFunction_)) {
        SehCallFunctionOnRaw(&resolver, DemoNetDriver_, FlushCheckpointFunction_, &no_args);
    }
}

bool ReplayRecorder::InvokeDemoEventLocked(const std::string& event_type,
                                           const std::string& payload_json) {
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!resolver.IsInitialized()) return false;
    if (!DemoNetDriver_ || !AddEventFunction_ || !resolver.IsValidObject(DemoNetDriver_) ||
        !resolver.IsValidObject(AddEventFunction_)) {
        ResolveReflectionLocked();
    }
    if (!DemoNetDriver_ || !AddEventFunction_ || !resolver.IsValidObject(DemoNetDriver_) ||
        !resolver.IsValidObject(AddEventFunction_)) {
        return false;
    }

    const std::wstring wide_type = WidenAscii(event_type);
    const std::wstring wide_payload = WidenAscii(payload_json);
    InlineFString type_fs = MakeInlineFString(wide_type, L"event");
    InlineFString payload_fs = MakeInlineFString(wide_payload, L"{}");

    std::vector<ProjectR::UE::PropertyInfo> params;
    int32_t buffer_size = 0;
    resolver.ResolveFunctionParams(AddEventFunction_, params, buffer_size, nullptr);
    std::vector<ProjectR::UE::FunctionArg> args;
    size_t string_index = 0;
    for (const auto& param : params) {
        InlineFString* selected = nullptr;
        if (ContainsNoCase(param.Name, "type") || ContainsNoCase(param.Name, "name")) {
            selected = &type_fs;
        } else if (ContainsNoCase(param.Name, "payload") || ContainsNoCase(param.Name, "data") ||
                   ContainsNoCase(param.Name, "json") || ContainsNoCase(param.Name, "event")) {
            selected = &payload_fs;
        } else if (string_index == 0) {
            selected = &type_fs;
        } else if (string_index == 1) {
            selected = &payload_fs;
        }
        ++string_index;
        if (selected) AppendStringArgument(param, *selected, args);
    }
    if (!params.empty() && args.empty()) return false;
    return SehCallFunctionOnRaw(&resolver, DemoNetDriver_, AddEventFunction_, &args);
}

bool ReplayRecorder::AddEventLocked(const ReplayEvent& event, bool count_elimination) {
    if (!Recording_ || Finalized_) return false;
    const bool is_elimination = event.Type == "elimination";
    if (is_elimination) {
        if (event.BotId > 0 && EliminatedBotIds_.count(event.BotId) > 0) return false;
        const std::string key = LowerAscii(TrimAscii(event.Target));
        if (!key.empty() && EliminatedVictimKeys_.count(key) > 0) return false;
        if (Eliminations_ >= kMaxEliminationEvents) return false;
        if (event.BotId > 0) EliminatedBotIds_.insert(event.BotId);
        if (!key.empty()) EliminatedVictimKeys_.insert(key);
        ++Eliminations_;
    } else if (count_elimination) {
        ++Eliminations_;
    }
    if (Events_.size() >= kMaxReplayEvents) {
        LastError_ = "Replay event buffer reached its safety cap";
        return false;
    }

    ReplayEvent stored = event;
    stored.TimeSeconds = LengthSeconds_;
    Events_.push_back(stored);
    ++EventsRecorded_;

    std::string payload = stored.Detail;
    if (payload.empty() || payload.front() != '{') {
        if (stored.Type == "elimination") {
            payload = BuildEliminationPayload(stored.Actor, stored.Target, stored.Weapon, true,
                                              static_cast<int>(stored.BotId), false,
                                              stored.TimeSeconds);
        } else {
            std::ostringstream out;
            out << "{";
            out << "\"eventType\":\"" << EscapeJson(stored.Type) << "\",";
            out << "\"actor\":\"" << EscapeJson(stored.Actor) << "\",";
            out << "\"target\":\"" << EscapeJson(stored.Target) << "\",";
            out << "\"weapon\":\"" << EscapeJson(stored.Weapon) << "\",";
            out << "\"botId\":" << stored.BotId << ",";
            out << "\"detail\":\"" << EscapeJson(stored.Detail) << "\",";
            out << "\"timestamp\":" << FormatDouble(stored.TimeSeconds) << ",";
            out << "\"timestampMs\":" << static_cast<long long>(stored.TimeSeconds * 1000.0);
            out << "}";
            payload = out.str();
        }
    }
    InvokeDemoEventLocked(stored.Type, payload);
    return true;
}

bool ReplayRecorder::StartRecording(const std::string& playlist, const std::string& build_version,
                                    int player_count, int bot_count, int starting_phase,
                                    bool late_game_drop) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Enabled_) return false;
    if (Recording_ && !Finalized_) return true;

    MatchId_ += 1;
    Recording_ = true;
    Finalized_ = false;
    EngineRecording_ = false;
    FallbackMode_ = false;
    FallbackArtifactWritten_ = false;
    VictoryRecorded_ = false;
    StartAttempts_ = 0;
    StopAttempts_ = 0;
    Eliminations_ = 0;
    EventsRecorded_ = 0;
    LengthSeconds_ = 0.0;
    LateGameDrop_ = late_game_drop;
    PlayerCount_ = std::max(0, player_count);
    BotCount_ = std::max(0, bot_count);
    Playlist_ = playlist;
    BuildVersion_ = build_version;
    ReplayName_ = BuildReplayName(playlist, build_version);
    FriendlyName_ = ReplayName_;
    StopReason_.clear();
    FallbackArtifactPath_.clear();
    LastError_.clear();
    Events_.clear();
    EliminatedBotIds_.clear();
    EliminatedVictimKeys_.clear();
    StartRetryRemaining_ = 15.0;
    StartRetryCooldown_ = 0.0;

    ResolveReflectionLocked();
    ++StartAttempts_;
    if (EngineAvailable_ && GameInstance_ && StartFunction_) {
        if (InvokeStartRecordingLocked(GameInstance_, ReplayName_, FriendlyName_)) {
            EngineRecording_ = true;
            FallbackMode_ = false;
            StartRetryRemaining_ = 0.0;
            LastError_.clear();
        } else {
            FallbackMode_ = true;
            LastError_ = "StartRecordingReplay call failed; keeping metadata fallback";
        }
    } else {
        FallbackMode_ = true;
        if (LastError_.empty()) {
            LastError_ = "Replay entry points unavailable; keeping metadata fallback";
        }
    }
    (void)starting_phase;
    return true;
}

bool ReplayRecorder::OnMatchStarted(const std::string& playlist, const std::string& build_version,
                                    int player_count, int bot_count, int starting_phase,
                                    bool late_game_drop) {
    return StartRecording(playlist, build_version, player_count, bot_count, starting_phase,
                          late_game_drop);
}

bool ReplayRecorder::StopRecordingLocked(const std::string& reason, bool force) {
    (void)force;
    if (Finalized_) return true;
    if (!Recording_) return false;

    StopReason_ = reason;
    ++StopAttempts_;

    bool stopped = !EngineRecording_;
    if (EngineRecording_) {
        auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
        if (!resolver.IsInitialized() || !EngineAvailable_ || !GameInstance_) {
            ResolveReflectionLocked();
        }
        InvokeDemoFlushLocked();
        stopped = false;
        for (int attempt = 0; attempt < 3 && !stopped; ++attempt) {
            if (GameInstance_ && resolver.IsInitialized() &&
                resolver.IsValidObject(GameInstance_)) {
                stopped = InvokeStopRecordingLocked(GameInstance_);
            }
            if (!stopped && attempt < 2) {
                std::this_thread::sleep_for(std::chrono::milliseconds(5));
            }
        }
        if (stopped) {
            EngineRecording_ = false;
        } else {
            EngineRecording_ = false;
            FallbackMode_ = true;
            LastError_ = "StopRecordingReplay failed after retries; finalized with fallback metadata";
        }

        // Flush/stop the demo net driver helpers as well (when present).
        if (DemoNetDriver_ && resolver.IsInitialized() && resolver.IsValidObject(DemoNetDriver_)) {
            const std::vector<ProjectR::UE::FunctionArg> no_args;
            if (StopDemoFunction_ && resolver.IsValidObject(StopDemoFunction_)) {
                SehCallFunctionOnRaw(&resolver, DemoNetDriver_, StopDemoFunction_, &no_args);
            }
            if (FlushNetDormancyFunction_ && resolver.IsValidObject(FlushNetDormancyFunction_)) {
                SehCallFunctionOnRaw(&resolver, DemoNetDriver_, FlushNetDormancyFunction_, &no_args);
            }
        }
    }

    Recording_ = false;
    Finalized_ = true;
    if (FallbackMode_ || !EngineAvailable_) WriteFallbackArtifactLocked();
    return true;
}

bool ReplayRecorder::StopRecording(const std::string& reason) {
    std::lock_guard<std::mutex> lock(Mutex_);
    return StopRecordingLocked(reason, false);
}

bool ReplayRecorder::OnMatchEnded(const std::string& reason) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Finalized_) return true;
    if (!Recording_) return false;
    if (reason == "victory_royale" && !VictoryRecorded_) {
        VictoryRecorded_ = true;
        ReplayEvent victory;
        victory.Type = "victory";
        std::ostringstream out;
        out << "{\"eventType\":\"victory\",\"winner\":\"\",\"timestamp\":"
            << FormatDouble(LengthSeconds_) << ",\"timestampMs\":"
            << static_cast<long long>(LengthSeconds_ * 1000.0) << "}";
        victory.Detail = out.str();
        AddEventLocked(victory, false);
    }
    ReplayEvent end_event;
    end_event.Type = "match_end";
    std::ostringstream out;
    out << "{\"eventType\":\"match_end\",\"reason\":\"" << EscapeJson(reason)
        << "\",\"timestamp\":" << FormatDouble(LengthSeconds_) << ",\"timestampMs\":"
        << static_cast<long long>(LengthSeconds_ * 1000.0) << "}";
    end_event.Detail = out.str();
    AddEventLocked(end_event, false);
    return StopRecordingLocked(reason, true);
}

void ReplayRecorder::OnServerShutdown() {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (Recording_ && !Finalized_) {
        StopRecordingLocked("server_shutdown", true);
    }
}

void ReplayRecorder::OnTick(double delta_seconds) {
    if (delta_seconds <= 0.0) return;
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_) return;
    LengthSeconds_ += delta_seconds;
    if (EngineRecording_ || !Enabled_) return;
    if (StartRetryRemaining_ <= 0.0) {
        FallbackMode_ = true;
        return;
    }
    StartRetryRemaining_ -= delta_seconds;
    StartRetryCooldown_ -= delta_seconds;
    if (StartRetryCooldown_ > 0.0) return;
    StartRetryCooldown_ = 0.5;
    ++StartAttempts_;
    ResolveReflectionLocked();
    if (EngineAvailable_ && GameInstance_ && StartFunction_ &&
        InvokeStartRecordingLocked(GameInstance_, ReplayName_, FriendlyName_)) {
        EngineRecording_ = true;
        FallbackMode_ = false;
        StartRetryRemaining_ = 0.0;
        LastError_.clear();
    } else if (StartRetryRemaining_ <= 0.0) {
        FallbackMode_ = true;
        if (LastError_.empty()) {
            LastError_ = "Replay start retry window expired; using metadata fallback";
        }
    }
}

void ReplayRecorder::OnElimination(const std::string& killer, const std::string& victim,
                                   const std::string& weapon, bool victim_is_bot, int bot_id,
                                   bool killer_is_bot) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_) return;
    ReplayEvent event;
    event.Type = "elimination";
    event.Actor = killer;
    event.Target = victim;
    event.Weapon = weapon;
    event.BotId = bot_id;
    event.TimeSeconds = LengthSeconds_;
    event.Detail = BuildEliminationPayload(killer, victim, weapon, victim_is_bot, bot_id,
                                           killer_is_bot, LengthSeconds_);
    AddEventLocked(event, true);
}

void ReplayRecorder::OnVictoryRoyale(const std::string& winner) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_ || VictoryRecorded_) return;
    VictoryRecorded_ = true;
    ReplayEvent event;
    event.Type = "victory";
    event.Actor = winner;
    std::ostringstream out;
    out << "{\"eventType\":\"victory\",\"winner\":\"" << EscapeJson(winner)
        << "\",\"timestamp\":" << FormatDouble(LengthSeconds_) << ",\"timestampMs\":"
        << static_cast<long long>(LengthSeconds_ * 1000.0) << "}";
    event.Detail = out.str();
    AddEventLocked(event, false);
}

void ReplayRecorder::OnLoadoutChanged(int bot_id, const std::string& bot_name,
                                      const std::string& weapon_id) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_) return;
    ReplayEvent event;
    event.Type = "loadout";
    event.Actor = bot_name;
    event.Weapon = weapon_id;
    event.BotId = bot_id;
    event.Detail = BuildLoadoutPayload(bot_id, bot_name, weapon_id, LengthSeconds_);
    AddEventLocked(event, false);
}

bool ReplayRecorder::RecordDemoEvent(const std::string& event_type,
                                     const std::string& payload_json) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_) return false;
    ReplayEvent event;
    event.Type = event_type;
    event.Detail = payload_json;
    event.TimeSeconds = LengthSeconds_;
    return AddEventLocked(event, event_type == "elimination");
}

ReplayStatus ReplayRecorder::Snapshot() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    ReplayStatus status;
    status.Enabled = Enabled_;
    status.Recording = Recording_;
    status.Finalized = Finalized_;
    status.EngineAvailable = EngineAvailable_;
    status.StartResolved = StartResolved_;
    status.StopResolved = StopResolved_;
    status.DemoNetDriverResolved = DemoNetDriverResolved_;
    status.AddEventResolved = AddEventResolved_;
    status.FallbackMode = FallbackMode_;
    status.LateGameDrop = LateGameDrop_;
    status.MatchId = MatchId_;
    status.PlayerCount = PlayerCount_;
    status.BotCount = BotCount_;
    status.Eliminations = Eliminations_;
    status.EventsRecorded = EventsRecorded_;
    status.StartAttempts = StartAttempts_;
    status.StopAttempts = StopAttempts_;
    status.LengthSeconds = LengthSeconds_;
    status.ReplayName = ReplayName_;
    status.FriendlyName = FriendlyName_;
    status.Playlist = Playlist_;
    status.BuildVersion = BuildVersion_;
    status.LastError = LastError_;
    status.Events = Events_;
    return status;
}

std::string ReplayRecorder::BuildFallbackJsonLocked() const {
    std::ostringstream out;
    out << "{";
    out << "\"format\":\"project-r-replay-fallback-v1\",";
    out << "\"replayName\":\"" << EscapeJson(ReplayName_) << "\",";
    out << "\"friendlyName\":\"" << EscapeJson(FriendlyName_) << "\",";
    out << "\"playlist\":\"" << EscapeJson(Playlist_) << "\",";
    out << "\"buildVersion\":\"" << EscapeJson(BuildVersion_) << "\",";
    out << "\"matchId\":" << MatchId_ << ",";
    out << "\"playerCount\":" << PlayerCount_ << ",";
    out << "\"botCount\":" << BotCount_ << ",";
    out << "\"eliminations\":" << Eliminations_ << ",";
    out << "\"eventsRecorded\":" << EventsRecorded_ << ",";
    out << "\"lengthMs\":" << static_cast<long long>(LengthSeconds_ * 1000.0) << ",";
    out << "\"lengthSeconds\":" << FormatDouble(LengthSeconds_) << ",";
    out << "\"lateGameDrop\":" << (LateGameDrop_ ? "true" : "false") << ",";
    out << "\"engineAvailable\":" << (EngineAvailable_ ? "true" : "false") << ",";
    out << "\"fallbackMode\":" << (FallbackMode_ ? "true" : "false") << ",";
    out << "\"finalized\":" << (Finalized_ ? "true" : "false") << ",";
    out << "\"stopReason\":\"" << EscapeJson(StopReason_) << "\",";
    out << "\"events\":[";
    for (size_t i = 0; i < Events_.size(); ++i) {
        if (i > 0) out << ",";
        out << EventJson(Events_[i]);
    }
    out << "]";
    out << "}";
    return out.str();
}

void ReplayRecorder::WriteFallbackArtifactLocked() {
    if (FallbackArtifactWritten_) return;
    std::string directory = EnvironmentString("PROJECTR_REPLAY_FALLBACK_DIR");
    if (directory.empty()) directory = "ProjectR_Data/replays";
    std::error_code ec;
    std::filesystem::create_directories(directory, ec);
    if (ec && !std::filesystem::exists(directory)) {
        LastError_ = "Unable to create replay fallback directory";
        return;
    }
    const std::filesystem::path target =
        std::filesystem::path(directory) / SafeArtifactFileName(ReplayName_);
    const std::filesystem::path temp =
        std::filesystem::path(target.string() + ".tmp-" + std::to_string(MatchId_));
    {
        std::ofstream stream(temp, std::ios::binary | std::ios::trunc);
        if (!stream) {
            LastError_ = "Unable to open replay fallback temp file";
            return;
        }
        const std::string json = BuildFallbackJsonLocked();
        stream.write(json.data(), static_cast<std::streamsize>(json.size()));
        stream.flush();
        if (!stream.good()) {
            stream.close();
            std::filesystem::remove(temp, ec);
            LastError_ = "Unable to write replay fallback artifact";
            return;
        }
    }
    if (std::filesystem::exists(target, ec)) std::filesystem::remove(target, ec);
    ec.clear();
    std::filesystem::rename(temp, target, ec);
    if (ec) {
        std::error_code cleanup;
        std::filesystem::remove(temp, cleanup);
        LastError_ = "Unable to atomically finalize replay fallback artifact";
        return;
    }
    FallbackArtifactPath_ = target.string();
    FallbackArtifactWritten_ = true;
}

std::string ReplayRecorder::StatusJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    std::ostringstream out;
    out << "{";
    out << "\"enabled\":" << (Enabled_ ? "true" : "false") << ",";
    out << "\"recording\":" << (Recording_ ? "true" : "false") << ",";
    out << "\"finalized\":" << (Finalized_ ? "true" : "false") << ",";
    out << "\"engineAvailable\":" << (EngineAvailable_ ? "true" : "false") << ",";
    out << "\"engineRecording\":" << (EngineRecording_ ? "true" : "false") << ",";
    out << "\"startResolved\":" << (StartResolved_ ? "true" : "false") << ",";
    out << "\"stopResolved\":" << (StopResolved_ ? "true" : "false") << ",";
    out << "\"demoNetDriverResolved\":" << (DemoNetDriverResolved_ ? "true" : "false") << ",";
    out << "\"addEventResolved\":" << (AddEventResolved_ ? "true" : "false") << ",";
    out << "\"cvarsApplied\":" << (CvarsApplied_ ? "true" : "false") << ",";
    out << "\"consoleCommands\":[\"demo.ClientRecordAsyncEndOfFrame 1\",\"bEnableReplays 1\",\"demo.RecordHz 30\"],";
    out << "\"fallbackMode\":" << (FallbackMode_ ? "true" : "false") << ",";
    out << "\"lateGameDrop\":" << (LateGameDrop_ ? "true" : "false") << ",";
    out << "\"matchId\":" << MatchId_ << ",";
    out << "\"replayName\":\"" << EscapeJson(ReplayName_) << "\",";
    out << "\"friendlyName\":\"" << EscapeJson(FriendlyName_) << "\",";
    out << "\"playlist\":\"" << EscapeJson(Playlist_) << "\",";
    out << "\"buildVersion\":\"" << EscapeJson(BuildVersion_) << "\",";
    out << "\"playerCount\":" << PlayerCount_ << ",";
    out << "\"botCount\":" << BotCount_ << ",";
    out << "\"eliminations\":" << Eliminations_ << ",";
    out << "\"eventsRecorded\":" << EventsRecorded_ << ",";
    out << "\"startAttempts\":" << StartAttempts_ << ",";
    out << "\"stopAttempts\":" << StopAttempts_ << ",";
    out << "\"lengthMs\":" << static_cast<long long>(LengthSeconds_ * 1000.0) << ",";
    out << "\"lengthSeconds\":" << FormatDouble(LengthSeconds_) << ",";
    out << "\"lastError\":\"" << EscapeJson(LastError_) << "\",";
    out << "\"stopReason\":\"" << EscapeJson(StopReason_) << "\",";
    out << "\"fallbackArtifactPath\":\"" << EscapeJson(FallbackArtifactPath_) << "\",";
    out << "\"events\":[";
    for (size_t i = 0; i < Events_.size(); ++i) {
        if (i > 0) out << ",";
        out << EventJson(Events_[i]);
    }
    out << "]";
    out << "}";
    return out.str();
}

std::string ReplayRecorder::FallbackHeaderJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return BuildFallbackJsonLocked();
}

bool ReplayRecorder::StartFromExternalHook(ProjectR::UE::UObject* game_instance,
                                           const std::string& name,
                                           const std::string& friendly_name) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Enabled_) return false;
    if (Recording_ && !Finalized_) return true;
    auto& resolver = ProjectR::UE::ReflectionResolver::Instance();
    if (!game_instance) {
        ResolveReflectionLocked();
        game_instance = GameInstance_;
    }
    if (!game_instance) return false;
    if (resolver.IsInitialized()) {
        GameInstance_ = game_instance;
        StartFunction_ = ResolveMethodOn(resolver, game_instance, kStartRecordingName);
        StopFunction_ = ResolveMethodOn(resolver, game_instance, kStopRecordingName);
        StartResolved_ = StartFunction_ != nullptr;
        StopResolved_ = StopFunction_ != nullptr;
        EngineAvailable_ = StartFunction_ && StopFunction_;
    }
    MatchId_ += 1;
    Recording_ = true;
    Finalized_ = false;
    EngineRecording_ = false;
    FallbackMode_ = false;
    FallbackArtifactWritten_ = false;
    VictoryRecorded_ = false;
    StartAttempts_ = 0;
    StopAttempts_ = 0;
    Eliminations_ = 0;
    EventsRecorded_ = 0;
    LengthSeconds_ = 0.0;
    ReplayName_ = name.empty() ? BuildReplayName(Playlist_, BuildVersion_) : name;
    FriendlyName_ = friendly_name.empty() ? ReplayName_ : friendly_name;
    LastError_.clear();
    StopReason_.clear();
    FallbackArtifactPath_.clear();
    Events_.clear();
    EliminatedBotIds_.clear();
    EliminatedVictimKeys_.clear();
    StartRetryRemaining_ = 15.0;
    StartRetryCooldown_ = 0.0;
    ++StartAttempts_;
    const bool ok = InvokeStartRecordingLocked(game_instance, ReplayName_, FriendlyName_);
    EngineRecording_ = ok;
    FallbackMode_ = !ok;
    if (!ok) LastError_ = "External StartRecordingReplay call failed";
    return ok;
}

bool ReplayRecorder::StopFromExternalHook(ProjectR::UE::UObject* game_instance) {
    std::lock_guard<std::mutex> lock(Mutex_);
    if (!Recording_ || Finalized_) return Finalized_;
    ++StopAttempts_;
    const bool ok = InvokeStopRecordingLocked(game_instance ? game_instance : GameInstance_);
    EngineRecording_ = false;
    Recording_ = false;
    Finalized_ = true;
    if (!ok) {
        FallbackMode_ = true;
        LastError_ = "External StopRecordingReplay call failed";
        WriteFallbackArtifactLocked();
    }
    return ok;
}

void ReplayRecorder::ResetForTests() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Enabled_ = true;
    Recording_ = false;
    Finalized_ = false;
    EngineAvailable_ = false;
    EngineRecording_ = false;
    FallbackMode_ = false;
    FallbackArtifactWritten_ = false;
    VictoryRecorded_ = false;
    StartResolved_ = false;
    StopResolved_ = false;
    DemoNetDriverResolved_ = false;
    AddEventResolved_ = false;
    LateGameDrop_ = false;
    MatchId_ = 0;
    PlayerCount_ = 0;
    BotCount_ = 0;
    Eliminations_ = 0;
    EventsRecorded_ = 0;
    StartAttempts_ = 0;
    StopAttempts_ = 0;
    LengthSeconds_ = 0.0;
    StartRetryRemaining_ = 0.0;
    StartRetryCooldown_ = 0.0;
    ReplayName_.clear();
    FriendlyName_.clear();
    Playlist_.clear();
    BuildVersion_.clear();
    LastError_.clear();
    StopReason_.clear();
    FallbackArtifactPath_.clear();
    Events_.clear();
    EliminatedBotIds_.clear();
    EliminatedVictimKeys_.clear();
    CvarsApplied_ = false;
    GameInstance_ = nullptr;
    StartFunction_ = nullptr;
    StopFunction_ = nullptr;
    DemoNetDriver_ = nullptr;
    AddEventFunction_ = nullptr;
    FlushCheckpointFunction_ = nullptr;
    StopDemoFunction_ = nullptr;
    FlushNetDormancyFunction_ = nullptr;
}

void NotifyReplayElimination(const std::string& killer, const std::string& victim,
                             const std::string& weapon, bool victim_is_bot, int bot_id,
                             bool killer_is_bot) {
    ReplayRecorder::Instance().OnElimination(killer, victim, weapon, victim_is_bot, bot_id,
                                             killer_is_bot);
}

void NotifyReplayLoadoutChange(int bot_id, const std::string& bot_name,
                               const std::string& weapon_id) {
    ReplayRecorder::Instance().OnLoadoutChanged(bot_id, bot_name, weapon_id);
}

void NotifyReplayVictory(const std::string& winner) {
    ReplayRecorder::Instance().OnVictoryRoyale(winner);
}

} // namespace ProjectR::Server
