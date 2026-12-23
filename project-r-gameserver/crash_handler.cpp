#include "crash_handler.h"

#include "rewards.h"
#include "ue_reflection.h"

#include <atomic>
#include <cstdlib>
#include <fstream>
#include <iomanip>
#include <mutex>
#include <sstream>

namespace ProjectR::Server {

namespace {

std::mutex g_crash_mtx;
std::string g_log_dir = ".";
std::string g_last_report_path;
void* g_veh_handle = nullptr;
std::atomic<bool> g_veh_installed{false};
std::atomic<bool> g_handling_crash{false};

thread_local std::string t_server_object;
thread_local std::string t_server_function;

std::string EnvString(const char* name) {
    char buf[512]{};
    const DWORD len = GetEnvironmentVariableA(name, buf, static_cast<DWORD>(sizeof(buf)));
    if (len > 0 && len < static_cast<DWORD>(sizeof(buf))) return std::string(buf, len);
    return "";
}

std::string HexPtr(const void* ptr) {
    std::ostringstream os;
    os << "0x" << std::hex << std::uppercase << reinterpret_cast<uintptr_t>(ptr);
    return os.str();
}

std::string JsonEscape(const std::string& in) {
    std::string out;
    out.reserve(in.size() + 8);
    for (char c : in) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': break;
            case '\t': out += " "; break;
            default:
                if (static_cast<unsigned char>(c) >= 0x20) out += c;
                break;
        }
    }
    return out;
}

std::string DecodeException(const unsigned long code) {
    switch (code) {
        case 0xC0000005: return "EXCEPTION_ACCESS_VIOLATION";
        case 0xC0000094: return "EXCEPTION_INT_DIVIDE_BY_ZERO";
        case 0xC00000FD: return "EXCEPTION_STACK_OVERFLOW";
        case 0xC000001D: return "EXCEPTION_ILLEGAL_INSTRUCTION";
        case 0xC0000409: return "STATUS_STACK_BUFFER_OVERRUN";
        case 0xC000008C: return "EXCEPTION_ARRAY_BOUNDS_EXCEEDED";
        case 0xC0000006: return "EXCEPTION_IN_PAGE_ERROR";
        case 0xC0000017: return "STATUS_NO_MEMORY";
        default: return "EXCEPTION_UNKNOWN";
    }
}

bool IsFatalCode(unsigned long code) {
    switch (code) {
        case 0xC0000005:
        case 0xC0000094:
        case 0xC00000FD:
        case 0xC000001D:
        case 0xC0000409:
        case 0xC000008C:
        case 0xC0000006:
        case 0xC0000017:
            return true;
        default:
            return false;
    }
}

std::vector<std::string> CaptureStack() {
    std::vector<std::string> frames;
    using RtlCaptureFn = unsigned short(WINAPI*)(unsigned long, unsigned long, void**, unsigned long*);
    HMODULE kernel = GetModuleHandleA("kernel32.dll");
    if (!kernel) return frames;
    auto capture = reinterpret_cast<RtlCaptureFn>(GetProcAddress(kernel, "RtlCaptureStackBackTrace"));
    if (!capture) return frames;
    void* addresses[32]{};
    unsigned long hash = 0;
    const unsigned short count = capture(0, 32, addresses, &hash);
    frames.reserve(count);
    for (unsigned short i = 0; i < count; ++i) {
        frames.push_back(HexPtr(addresses[i]));
    }
    return frames;
}

long OnVectoredException(void* exception_pointers) {
    // EXCEPTION_POINTERS { EXCEPTION_RECORD* ExceptionRecord; CONTEXT* ContextRecord; }
    if (!exception_pointers) return -1; // EXCEPTION_CONTINUE_SEARCH
    auto* info = static_cast<EXCEPTION_POINTERS*>(exception_pointers);
    if (!info->ExceptionRecord) return -1;
    const unsigned long code = static_cast<unsigned long>(info->ExceptionRecord->ExceptionCode);
    if (!IsFatalCode(code)) return -1;
    if (g_handling_crash.exchange(true)) return -1; // avoid recursive crashes
    RecordCrashReport(code, info->ExceptionRecord->ExceptionAddress, CaptureStack());
    g_handling_crash.store(false);
    return -1; // EXCEPTION_CONTINUE_SEARCH: let the debugger / WER see it too
}

} // namespace

void SetCrashLogDir(const std::string& dir) {
    std::lock_guard<std::mutex> lock(g_crash_mtx);
    if (!dir.empty()) g_log_dir = dir;
}

std::string CrashLogDir() {
    std::lock_guard<std::mutex> lock(g_crash_mtx);
    return g_log_dir;
}

void InstallCrashHandler(const std::string& log_dir) {
    const std::string env_dir = EnvString("PROJECTR_CRASH_LOG_DIR");
    {
        std::lock_guard<std::mutex> lock(g_crash_mtx);
        if (!log_dir.empty()) g_log_dir = log_dir;
        else if (!env_dir.empty()) g_log_dir = env_dir;
    }
    if (g_veh_installed.exchange(true)) return;
    g_veh_handle = AddVectoredExceptionHandler(1, reinterpret_cast<PVECTORED_EXCEPTION_HANDLER>(&OnVectoredException));
    if (!g_veh_handle) {
        g_veh_installed.store(false);
    }
}

void UninstallCrashHandler() {
    if (!g_veh_installed.exchange(false)) return;
    if (g_veh_handle) {
        RemoveVectoredExceptionHandler(g_veh_handle);
        g_veh_handle = nullptr;
    }
}

bool CrashHandlerInstalled() {
    return g_veh_installed.load();
}

void SetServerCrashContext(const std::string& object_name, const std::string& function_name) {
    t_server_object = object_name;
    t_server_function = function_name;
}

void ClearServerCrashContext() {
    t_server_object.clear();
    t_server_function.clear();
}

std::string BuildCrashContextLine() {
    const ProjectR::UE::ReflectionOperation op = ProjectR::UE::GetLastReflectionOperation();
    const std::string object = !op.ObjectPath.empty() ? op.ObjectPath : t_server_object;
    const std::string function = !op.FunctionName.empty() ? op.FunctionName : t_server_function;
    std::ostringstream os;
    os << "active UObject: " << (object.empty() ? "<none>" : object)
       << " | active UFunction: " << (function.empty() ? "<none>" : function)
       << " | reflection sequence: " << op.Sequence;
    return os.str();
}

std::string LastCrashReportPath() {
    std::lock_guard<std::mutex> lock(g_crash_mtx);
    return g_last_report_path;
}

std::string CrashReportToJson(unsigned long exception_code, const void* exception_address,
                              const std::vector<std::string>& stack, const std::string& context) {
    std::ostringstream os;
    os << "{"
       << "\"source\":\"ProjectR_GS\","
       << "\"process\":\"FortniteClient-Win64-Shipping.exe\","
       << "\"pid\":" << GetCurrentProcessId() << ","
       << "\"thread\":" << GetCurrentThreadId() << ","
       << "\"exceptionCode\":" << exception_code << ","
       << "\"reason\":\"" << DecodeException(exception_code) << "\","
       << "\"address\":\"" << HexPtr(exception_address) << "\","
       << "\"context\":\"" << JsonEscape(context) << "\","
       << "\"object\":\"" << JsonEscape(ProjectR::UE::GetLastReflectionOperation().ObjectPath) << "\","
       << "\"function\":\"" << JsonEscape(ProjectR::UE::GetLastReflectionOperation().FunctionName) << "\","
       << "\"stack\":[";
    for (size_t i = 0; i < stack.size(); ++i) {
        if (i) os << ",";
        os << "\"" << JsonEscape(stack[i]) << "\"";
    }
    os << "],\"capturedAtMs\":" << GetTickCount64() << "}";
    return os.str();
}

std::string RecordCrashReport(unsigned long exception_code, const void* exception_address,
                              const std::vector<std::string>& stack) {
    const std::string context = BuildCrashContextLine();
    const std::string json = CrashReportToJson(exception_code, exception_address, stack, context);
    std::string dir;
    {
        std::lock_guard<std::mutex> lock(g_crash_mtx);
        dir = g_log_dir.empty() ? "." : g_log_dir;
    }
    std::ostringstream name;
    name << dir << "/ProjectR_GS_crash_" << GetCurrentProcessId() << "_" << GetTickCount64() << ".log";
    const std::string path = name.str();
    {
        std::ofstream out(path.c_str(), std::ios::out | std::ios::trunc);
        if (out) {
            out << "ProjectR_GS crash report\n";
            out << "exception: " << DecodeException(exception_code) << " (0x" << std::hex << exception_code << std::dec << ")\n";
            out << "address: " << HexPtr(exception_address) << "\n";
            out << context << "\n";
            out << "stack:\n";
            for (const auto& frame : stack) out << "  " << frame << "\n";
            out << "json: " << json << "\n";
        }
    }
    {
        std::lock_guard<std::mutex> lock(g_crash_mtx);
        g_last_report_path = path;
    }
    RewardReporter::Instance().PostJson("/api/projectr/shield/crash", json);
    return path;
}

} // namespace ProjectR::Server
