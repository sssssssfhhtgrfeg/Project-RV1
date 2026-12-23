#pragma once

// Automated --e2e-test runner.
// Online mode launches the Rust backend (optional), waits for /health, checks
// OAuth + party create/join over HTTP, then starts the UDP game server and
// connects two clients (Hello / Login / Join), triggers a live event and
// verifies the hardware scaler. Offline mode skips the HTTP steps and drives
// the UDP protocol in memory through ProcessIncomingDatagram.

#include <cstdint>
#include <string>

namespace ProjectR::Server {

struct E2EOptions {
    std::string BackendExe;
    std::string BackendAddr = "127.0.0.1:3551";
    uint16_t UdpPort = 0; // 0 = pick a free port
    int ClientCount = 2;
    bool Offline = false;
    bool Verbose = true;
};

struct E2EResult {
    bool Passed = false;
    int StepsPassed = 0;
    int StepsFailed = 0;
    int StepsSkipped = 0;
    std::string Report;
};

E2EResult RunE2ETest(const E2EOptions& options);

} // namespace ProjectR::Server
