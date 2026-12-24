#include "ue5_reflection.hpp"
#include <algorithm>
#include <atomic>
#include <cmath>
#include <mutex>
#include <vector>

namespace ProjectR::Server {

namespace {
struct BotActorState {
    uint32_t bot_index = 0;
    std::string display_name;
    ProjectR::UE5::FVector location{};
    bool alive = true;
    ProjectR::UE5::UObject* controller = nullptr;
};

std::atomic<uint32_t> g_configured_bots{99};
std::mutex g_bots_mtx;
std::vector<BotActorState> g_bots;
} // namespace

BotManager& BotManager::Instance() {
    static BotManager inst;
    return inst;
}

void BotManager::ConfigureBotFill(uint32_t count) {
    g_configured_bots.store(std::min<uint32_t>(count, 99));
}

uint32_t BotManager::ActiveBotCount() const {
    std::lock_guard<std::mutex> lock(g_bots_mtx);
    return static_cast<uint32_t>(g_bots.size());
}

void BotManager::SpawnBotsForMatch() {
    std::lock_guard<std::mutex> lock(g_bots_mtx);
    g_bots.clear();

    const uint32_t count = g_configured_bots.load();
    auto& reflection = ProjectR::UE5::ReflectionResolver::Instance();
    ProjectR::UE5::UObject* bot_class =
        reflection.FindObjectByFullName("AFortAthenaAIBotController");

    for (uint32_t i = 0; i < count; ++i) {
        BotActorState bot;
        bot.bot_index = i + 1;
        bot.display_name = "ProjectR_Bot_" + std::to_string(i + 1);
        bot.location = {
            static_cast<double>((i % 10) * 1200) - 6000.0,
            static_cast<double>((i / 10) * 1200) - 6000.0,
            2500.0
        };
        bot.alive = true;
        bot.controller = bot_class;
        g_bots.push_back(std::move(bot));
    }
}

void BotManager::TickBots(double delta_seconds) {
    const double safe_radius = GameModeManager::Instance().StormRadius() * 0.85;
    std::lock_guard<std::mutex> lock(g_bots_mtx);
    for (auto& bot : g_bots) {
        if (!bot.alive) continue;
        const auto prev = bot.location;
        const double dist = std::sqrt(bot.location.X * bot.location.X + bot.location.Y * bot.location.Y);
        if (dist > safe_radius && dist > 1.0) {
            const double move = 320.0 * delta_seconds;
            bot.location.X -= (bot.location.X / dist) * move;
            bot.location.Y -= (bot.location.Y / dist) * move;
        }
        (void)ServerShield::Instance().ValidatePlayerMovement(
            bot.display_name, prev, bot.location, delta_seconds);
    }
}

} // namespace ProjectR::Server
