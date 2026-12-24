#include "ue5_reflection.hpp"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <atomic>
#include <chrono>
#include <mutex>
#include <thread>

namespace ProjectR::Server {

namespace {
std::atomic<bool> g_running{false};
std::atomic<uint32_t> g_tick_rate{60};
std::atomic<uint64_t> g_tick_count{0};
std::atomic<int> g_phase{static_cast<int>(MatchPhase::WaitingForPlayers)};
std::atomic<double> g_storm_radius{18000.0};
std::mutex g_playlist_mtx;
std::string g_playlist_id = "Playlist_DefaultSolo";
std::string g_build_version = "44.10";
std::thread g_tick_thread;
SOCKET g_udp_socket = INVALID_SOCKET;
} // namespace

GameModeManager& GameModeManager::Instance() {
    static GameModeManager inst;
    return inst;
}

static GamePlaylistMode ClassifyPlaylist(const std::string& id) {
    if (id.find("NoBuild") != std::string::npos) return GamePlaylistMode::ZeroBuild;
    if (id.find("BlastBerry") != std::string::npos) return GamePlaylistMode::Reload;
    if (id.find("Papaya") != std::string::npos) return GamePlaylistMode::PartyRoyale;
    if (id.find("PlaygroundV2") != std::string::npos) return GamePlaylistMode::Creative;
    if (id.find("Campaign") != std::string::npos || id.find("Twine") != std::string::npos) {
        return GamePlaylistMode::SaveTheWorld;
    }
    return GamePlaylistMode::BattleRoyale;
}

bool GameModeManager::Start(uint16_t udp_port, uint32_t tick_rate_hz) {
    if (g_running.exchange(true)) {
        return true;
    }
    g_tick_rate.store(tick_rate_hz > 0 ? tick_rate_hz : 60);

    WSADATA wsa{};
    if (WSAStartup(MAKEWORD(2, 2), &wsa) == 0) {
        g_udp_socket = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
        if (g_udp_socket != INVALID_SOCKET) {
            sockaddr_in addr{};
            addr.sin_family = AF_INET;
            addr.sin_port = htons(udp_port);
            inet_pton(AF_INET, "127.0.0.1", &addr.sin_addr);
            u_long non_blocking = 1;
            ioctlsocket(g_udp_socket, FIONBIO, &non_blocking);
            if (bind(g_udp_socket, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == SOCKET_ERROR) {
                closesocket(g_udp_socket);
                g_udp_socket = INVALID_SOCKET;
            }
        }
    }

    auto& reflection = ProjectR::UE5::ReflectionResolver::Instance();
    reflection.InitializeRuntime();
    reflection.WriteRuntimeDiagnosticsJson("runtime_diagnostics.json");
    g_phase.store(static_cast<int>(MatchPhase::Warmup));
    g_storm_radius.store(18000.0);
    BotManager::Instance().SpawnBotsForMatch();

    g_tick_thread = std::thread([this]() { TickLoop(); });
    return true;
}

void GameModeManager::Stop() {
    if (!g_running.exchange(false)) return;
    if (g_tick_thread.joinable()) {
        g_tick_thread.join();
    }
    if (g_udp_socket != INVALID_SOCKET) {
        closesocket(g_udp_socket);
        g_udp_socket = INVALID_SOCKET;
        WSACleanup();
    }
}

void GameModeManager::SetPlaylist(const std::string& playlist_id) {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    g_playlist_id = playlist_id;
}

void GameModeManager::SetBuildVersion(const std::string& version) {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    g_build_version = version;
}

std::string GameModeManager::CurrentBuildVersion() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_build_version;
}

std::string GameModeManager::CurrentPlaylist() const {
    std::lock_guard<std::mutex> lock(g_playlist_mtx);
    return g_playlist_id;
}

GamePlaylistMode GameModeManager::CurrentMode() const {
    return ClassifyPlaylist(CurrentPlaylist());
}

MatchPhase GameModeManager::CurrentPhase() const {
    return static_cast<MatchPhase>(g_phase.load());
}

double GameModeManager::StormRadius() const {
    return g_storm_radius.load();
}

uint32_t GameModeManager::TickRate() const {
    return g_tick_rate.load();
}

uint64_t GameModeManager::TickCount() const {
    return g_tick_count.load();
}

void GameModeManager::TickLoop() {
    const uint32_t hz = g_tick_rate.load();
    const auto interval = std::chrono::microseconds(1'000'000 / (hz > 0 ? hz : 60));
    const double dt = 1.0 / static_cast<double>(hz > 0 ? hz : 60);
    double match_seconds = 0.0;
    char pkt_buf[1024]{};

    while (g_running.load()) {
        auto frame_start = std::chrono::steady_clock::now();
        g_tick_count.fetch_add(1);
        match_seconds += dt;

        // Non-blocking UDP control/heartbeat poll
        if (g_udp_socket != INVALID_SOCKET) {
            sockaddr_in sender{};
            int sender_len = sizeof(sender);
            const int recvd = recvfrom(
                g_udp_socket,
                pkt_buf,
                static_cast<int>(sizeof(pkt_buf) - 1),
                0,
                reinterpret_cast<sockaddr*>(&sender),
                &sender_len);
            if (recvd > 0) {
                pkt_buf[recvd] = '\0';
                // Acknowledge lightweight local health/heartbeat datagrams.
                if (std::string(pkt_buf).find("PING") == 0) {
                    const char* pong = "PONG";
                    sendto(g_udp_socket, pong, 4, 0, reinterpret_cast<sockaddr*>(&sender), sender_len);
                }
            }
        }

        // Advance match lifecycle phases and shrink storm radius during active play.
        if (match_seconds < 15.0) {
            g_phase.store(static_cast<int>(MatchPhase::Warmup));
        } else if (match_seconds < 45.0) {
            g_phase.store(static_cast<int>(MatchPhase::BusDrop));
        } else {
            g_phase.store(static_cast<int>(MatchPhase::InMatch));
            const double next_r = g_storm_radius.load() - (12.0 * dt);
            g_storm_radius.store(next_r > 500.0 ? next_r : 500.0);
        }

        BotManager::Instance().TickBots(dt);

        // Creative / Party Royale periodic 15-minute reward heartbeat (54,000 ticks at 60 Hz)
        const uint64_t tick = g_tick_count.load();
        const auto mode = CurrentMode();
        if ((mode == GamePlaylistMode::Creative || mode == GamePlaylistMode::PartyRoyale) &&
            tick > 0 && (tick % (60ULL * 60ULL * 15ULL) == 0)) {
            MatchRewardPayload reward;
            reward.mode = (mode == GamePlaylistMode::Creative) ? "creative" : "party_royale";
            reward.creative_minutes = 15;
            RewardReporter::Instance().PostMatchReward(reward);
        }

        auto elapsed = std::chrono::steady_clock::now() - frame_start;
        if (elapsed < interval) {
            std::this_thread::sleep_for(interval - elapsed);
        }
    }
}

} // namespace ProjectR::Server
