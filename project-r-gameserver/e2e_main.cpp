// Console entry point for `ProjectR-E2E.exe --e2e-test`.
// On Windows the runner launches the Rust backend (optional), the UDP game
// server and two test clients, then prints PASS/FAIL lines and exits with the
// step result (0 = all passed).

#include "e2e_test.h"

#include <cstdlib>
#include <cstring>
#include <iostream>
#include <string>

int main(int argc, char** argv) {
    using namespace ProjectR::Server;
    bool e2e = false;
    E2EOptions options;
    for (int i = 1; i < argc; ++i) {
        const std::string arg = argv[i];
        if (arg == "--e2e-test" || arg == "--e2e") {
            e2e = true;
        } else if (arg == "--offline") {
            options.Offline = true;
        } else if (arg == "--backend" && i + 1 < argc) {
            options.BackendExe = argv[++i];
        } else if (arg == "--url" && i + 1 < argc) {
            options.BackendAddr = argv[++i];
        } else if (arg == "--port" && i + 1 < argc) {
            options.UdpPort = static_cast<uint16_t>(std::atoi(argv[++i]));
        } else if (arg == "--clients" && i + 1 < argc) {
            options.ClientCount = std::atoi(argv[++i]);
        } else if (arg == "--quiet") {
            options.Verbose = false;
        } else if (arg == "--help" || arg == "-h") {
            std::cout << "Usage: ProjectR-E2E --e2e-test [--offline] [--backend <ProjectR-Backend.exe>] "
                         "[--url 127.0.0.1:3551] [--port 7787] [--clients 2]\n";
            return 0;
        }
    }
    if (!e2e) {
        std::cout << "ProjectR-E2E: pass --e2e-test to run the automated test.\n";
        return 2;
    }
    const E2EResult result = RunE2ETest(options);
    std::cout << result.Report;
    return result.Passed ? 0 : 1;
}
