// Host test for the C++ Sprite runtime. Compiles on Linux/macOS and Windows.
#include "sprites/SpriteSystem.hpp"
#include "cosmetics/CosmeticLockPolicy.hpp"

#include <iostream>
#include <string>

using ProjectR::Sprites::ActiveSpriteSlot;
using ProjectR::Sprites::PlayerSpriteState;
using ProjectR::Sprites::SpriteManager;

namespace {
int g_failures = 0;
void Check(bool condition, const char* what) {
    if (!condition) {
        std::cerr << "FAIL: " << what << "\n";
        ++g_failures;
    }
}
ActiveSpriteSlot Slot(const std::string& id, const std::string& variant = "Base", uint8_t level = 1) {
    ActiveSpriteSlot slot{};
    slot.spriteId = id;
    slot.variant = variant;
    slot.level = level;
    return slot;
}
} // namespace

int main() {
    SpriteManager manager;
    int lost_calls = 0;
    int extracted_calls = 0;
    int pickup_calls = 0;
    manager.callbacks.onLostOnDeath = [&](const std::string& account) {
        ++lost_calls;
        Check(account == "victim", "lost callback account");
    };
    manager.callbacks.onExtracted = [&](const std::string&, const ActiveSpriteSlot&) { ++extracted_calls; };
    manager.callbacks.onWorldPickup = [&](const std::string&, const ActiveSpriteSlot&) { ++pickup_calls; };

    PlayerSpriteState thief{};
    thief.accountId = "thief";
    thief.teamId = 1;
    PlayerSpriteState victim{};
    victim.accountId = "victim";
    victim.teamId = 2;

    Check(!manager.TryStealSpriteFromKnockedPlayer(thief, victim, nullptr), "empty victim cannot be stolen");
    victim.equippedBackSlot = Slot("Sprite_A");
    victim.carriedSlots.push_back(Slot("Sprite_B"));

    PlayerSpriteState teammate{};
    teammate.accountId = "mate";
    teammate.teamId = 2;
    Check(!manager.TryStealSpriteFromKnockedPlayer(teammate, victim, nullptr), "teammate steal blocked by default");
    manager.allowTeammateSteal = true;
    Check(manager.TryStealSpriteFromKnockedPlayer(teammate, victim, nullptr), "teammate steal allowed when configured");
    Check(teammate.equippedBackSlot.spriteId == "Sprite_A", "teammate stole equipped sprite");
    victim.equippedBackSlot = Slot("Sprite_C");
    manager.allowTeammateSteal = false;

    Check(manager.TryStealSpriteFromKnockedPlayer(thief, victim, nullptr), "opponent steal succeeds");
    Check(thief.equippedBackSlot.spriteId == "Sprite_C", "thief receives equipped sprite");
    Check(victim.carriedSlots.size() == 1 && victim.carriedSlots[0].spriteId == "Sprite_B", "carried sprite remains");
    Check(manager.TryStealSpriteFromKnockedPlayer(thief, victim, nullptr), "second steal from carry slot");
    Check(thief.carriedSlots.size() == 1 && thief.carriedSlots[0].spriteId == "Sprite_B", "thief carries second sprite");
    Check(!victim.HasAnySprite(), "victim has no sprites left");

    victim.carriedSlots.push_back(Slot("Sprite_D"));
    victim.carriedSlots.push_back(Slot("Sprite_E"));
    Check(manager.DropRemainingSpritesOnElimination(victim, nullptr) == 2, "elimination drops all sprites");
    Check(lost_calls == 1, "mark-lost callback sent once");
    Check(pickup_calls == 2, "world pickup callback for each dropped sprite");

    for (int i = 0; i < 10; ++i) manager.AddCarriedSprite(thief, Slot("Extra_" + std::to_string(i)));
    Check(thief.carriedSlots.size() == SpriteManager::kMaxCarriedSlots, "carry cap enforced");
    Check(!manager.AddCarriedSprite(thief, Slot("Overflow")), "overflow rejected");
    Check(manager.CommitExtractionOnVictory(thief) == 6, "extract equipped + 5 carried");
    Check(extracted_calls >= 2, "extraction callbacks fired");
    Check(!thief.HasAnySprite(), "slots cleared after extraction");

    // C ABI account registry.
    ProjectR_GS_SpriteReset();
    Check(ProjectR_GS_SpriteRegisterPlayer("p1", 1) == 1, "register p1");
    Check(ProjectR_GS_SpriteRegisterPlayer("p2", 2) == 1, "register p2");
    Check(ProjectR_GS_SpriteGrantCarried("p2", "Athena_Sprite_Earth", "Gold", 5, 0) == 1, "grant sprite to p2");
    Check(ProjectR_GS_SpriteTrySteal("p1", "p2") == 1, "C ABI steal");
    Check(ProjectR_GS_SpritePlayerHasAny("p1") == 1, "p1 now holds sprite");
    Check(ProjectR_GS_SpritePlayerHasAny("p2") == 0, "p2 lost sprite");
    Check(ProjectR_GS_SpriteExtract("p1") == 1, "C ABI extract");
    Check(ProjectR_GS_SpritePlayerHasAny("p1") == 0, "p1 cleared after extract");
    Check(ProjectR_GS_SpriteRegisterPlayer("p3", 3) == 1, "register p3");
    Check(ProjectR_GS_SpriteGrantCarried("p3", "Athena_Sprite_Earth", "Base", 1, 0) == 1, "grant p3");
    Check(ProjectR_GS_SpriteEliminate("p3") == 1, "C ABI eliminate drops");
    std::string status = ProjectR_GS_SpriteStatusJson();
    Check(status.find("\"ok\":true") != std::string::npos, "status JSON ok");
    Check(status.find("\"playerCount\":3") != std::string::npos, "status player count");
    ProjectR_GS_SpriteReset();
    Check(ProjectR_GS_SpriteSetAllowTeammateSteal(1) == 1, "set teammate steal");

    // Cosmetic compatibility lock policy mirror.
    const auto locks = ProjectR::Cosmetics::CosmeticLockPolicy::Default();
    Check(!locks.IsAllowed("AthenaPickaxe:Pickaxe_ID_WolverineClaws", "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold"), "wrong outfit rejected");
    Check(locks.IsAllowed("AthenaPickaxe:Pickaxe_ID_WolverineClaws", "AthenaCharacter:CID_408_Athena_Commando_M_Wolverine"), "owner outfit allowed");
    Check(locks.IsAllowed("AthenaPickaxe:Pickaxe_ID_StarWand", "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold"), "unlocked cosmetic allowed");
    auto disabled = locks;
    disabled.enforce = false;
    Check(disabled.IsAllowed("AthenaPickaxe:Pickaxe_ID_WolverineClaws", "CID_Other"), "offline bypass works");

    if (g_failures == 0) {
        std::cout << "sprite_system_test: all checks passed\n";
        return 0;
    }
    std::cerr << g_failures << " sprite system checks failed\n";
    return 1;
}
