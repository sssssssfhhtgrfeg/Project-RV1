#pragma once

// Windows Vectored Exception Handler for ProjectR_GS.
// On a crash it logs the exception code/address, the active UObject/UFunction
// (tracked by the reflection layer) and a stack trace, writes a crash log next
// to the server and posts the report to /api/projectr/shield/crash.

#include <cstdint>
#include <string>
#include <vector>

namespace ProjectR::Server {

void InstallCrashHandler(const std::string& log_dir = "");
void UninstallCrashHandler();
bool CrashHandlerInstalled();
void SetCrashLogDir(const std::string& dir);
std::string CrashLogDir();

/// Thread-local server context (for example the active match tick or actor).
void SetServerCrashContext(const std::string& object_name, const std::string& function_name);
void ClearServerCrashContext();

/// One line describing the active UObject and UFunction at crash time.
std::string BuildCrashContextLine();

std::string LastCrashReportPath();

/// Build the JSON crash report (no side effects).
std::string CrashReportToJson(unsigned long exception_code, const void* exception_address,
                              const std::vector<std::string>& stack, const std::string& context);

/// Write the log file, update LastCrashReportPath, and POST to the backend.
/// Returns the log file path (empty on failure).
std::string RecordCrashReport(unsigned long exception_code, const void* exception_address,
                              const std::vector<std::string>& stack);

} // namespace ProjectR::Server
