#include "SpriteSystem.hpp"

#include <cstdint>
#include <sstream>
#include <string>
#include <utility>
#include <vector>

#if defined(_WIN32)
#include <windows.h>
#define PROJECTR_SEH_TRY __try
#define PROJECTR_SEH_EXCEPT __except (EXCEPTION_EXECUTE_HANDLER)
#else
#define PROJECTR_SEH_TRY if (true)
#define PROJECTR_SEH_EXCEPT if (false)
#endif

namespace ProjectR::Sprites {

namespace {

std::string JsonEscape(const std::string& input) {
    std::string out;
    out.reserve(input.size() + 8);
    for (char c : input) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (static_cast<unsigned char>(c) >= 0x20) out.push_back(c);
                break;
        }
    }
    return out;
}

std::string SlotJson(const ActiveSpriteSlot& slot) {
    std::ostringstream out;
    out << "{\"spriteId\":\"" << JsonEscape(slot.spriteId) << "\","
        << "\"variant\":\"" << JsonEscape(slot.variant) << "\","
        << "\"level\":" << static_cast<int>(slot.level) << ","
        << "\"xp\":" << slot.xp << ","
        << "\"extracted\":" << (slot.extracted ? "true" : "false") << "}";
    return out.str();
}

} // namespace

void SpriteManager::SetAllowTeammateSteal(bool allow) {
    std::lock_guard<std::mutex> lock(mutex_);
    allowTeammateSteal = allow;
}

SpriteManager& GlobalSpriteManager() {
    static SpriteManager manager;
    return manager;
}

bool SpriteManager::TryStealSpriteFromKnockedPlayer(
    PlayerSpriteState& thief,
    PlayerSpriteState& knockedVictim,
    void* worldContext) {
    if (thief.accountId == knockedVictim.accountId) return false;
    if (thief.teamId == knockedVictim.teamId && !allowTeammateSteal) {
        return false;
    }
    if (!knockedVictim.HasAnySprite()) {
        return false;
    }
    ActiveSpriteSlot stolen{};
    if (!knockedVictim.equippedBackSlot.spriteId.empty()) {
        stolen = knockedVictim.equippedBackSlot;
        knockedVictim.equippedBackSlot = {};
        DetachFromExtractionFrameSEH(knockedVictim.accountId, stolen.spawnedActor);
    } else {
        stolen = knockedVictim.carriedSlots.back();
        knockedVictim.carriedSlots.pop_back();
    }
    if (thief.equippedBackSlot.spriteId.empty()) {
        thief.equippedBackSlot = stolen;
        AttachToExtractionFrameSEH(thief.accountId, stolen.spawnedActor);
    } else if (thief.carriedSlots.size() < kMaxCarriedSlots) {
        thief.carriedSlots.push_back(stolen);
    } else {
        // Full inventory: the stolen Sprite drops instead of vanishing.
        SpawnWorldSpritePickupSEH(thief.accountId, stolen, worldContext);
        return true;
    }
    ApplySpritePassiveAndAbilitySEH(thief.accountId, stolen, worldContext);
    return true;
}

size_t SpriteManager::DropRemainingSpritesOnElimination(
    PlayerSpriteState& eliminatedVictim,
    void* worldContext) {
    size_t dropped = 0;
    if (!eliminatedVictim.equippedBackSlot.spriteId.empty()) {
        SpawnWorldSpritePickupSEH(eliminatedVictim.accountId, eliminatedVictim.equippedBackSlot, worldContext);
        eliminatedVictim.equippedBackSlot = {};
        ++dropped;
    }
    for (auto& slot : eliminatedVictim.carriedSlots) {
        SpawnWorldSpritePickupSEH(eliminatedVictim.accountId, slot, worldContext);
        ++dropped;
    }
    eliminatedVictim.carriedSlots.clear();
    if (dropped > 0) {
        NotifyBackendSpriteLostOnDeath(eliminatedVictim.accountId);
    }
    return dropped;
}

bool SpriteManager::AddCarriedSprite(PlayerSpriteState& player, const ActiveSpriteSlot& slot) {
    if (slot.spriteId.empty()) return false;
    if (player.equippedBackSlot.spriteId.empty()) {
        player.equippedBackSlot = slot;
        AttachToExtractionFrameSEH(player.accountId, player.equippedBackSlot.spawnedActor);
        ApplySpritePassiveAndAbilitySEH(player.accountId, player.equippedBackSlot, nullptr);
        return true;
    }
    if (player.carriedSlots.size() >= kMaxCarriedSlots) return false;
    player.carriedSlots.push_back(slot);
    return true;
}

size_t SpriteManager::CommitExtractionOnVictory(PlayerSpriteState& player) {
    size_t extracted = 0;
    auto commit = [&](ActiveSpriteSlot& slot) {
        if (slot.spriteId.empty()) return;
        slot.extracted = true;
        ++extracted;
        if (callbacks.onExtracted) callbacks.onExtracted(player.accountId, slot);
    };
    commit(player.equippedBackSlot);
    for (auto& slot : player.carriedSlots) commit(slot);
    player.equippedBackSlot = {};
    player.carriedSlots.clear();
    return extracted;
}

bool SpriteManager::NotifyBackendSpriteLostOnDeath(const std::string& accountId) {
    if (callbacks.onLostOnDeath) {
        callbacks.onLostOnDeath(accountId);
        return true;
    }
    return false;
}

void SpriteManager::RegisterPlayer(const std::string& accountId, uint8_t teamId) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto& player = players_[accountId];
    player.accountId = accountId;
    player.teamId = teamId;
}

bool SpriteManager::GrantCarriedSprite(const std::string& accountId,
                                       const std::string& spriteId,
                                       const std::string& variant,
                                       uint8_t level,
                                       bool extracted,
                                       void* spawnedActor) {
    if (accountId.empty() || spriteId.empty()) return false;
    std::lock_guard<std::mutex> lock(mutex_);
    auto& player = players_[accountId];
    player.accountId = accountId;
    ActiveSpriteSlot slot{};
    slot.spriteId = spriteId;
    slot.variant = variant.empty() ? "Base" : variant;
    slot.level = level < 1 ? 1 : (level > 5 ? 5 : level);
    slot.extracted = extracted;
    slot.spawnedActor = spawnedActor;
    return AddCarriedSprite(player, slot);
}

bool SpriteManager::TryStealByAccount(const std::string& thiefAccountId,
                                      const std::string& victimAccountId,
                                      void* worldContext) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto thief = players_.find(thiefAccountId);
    auto victim = players_.find(victimAccountId);
    if (thief == players_.end() || victim == players_.end()) return false;
    return TryStealSpriteFromKnockedPlayer(thief->second, victim->second, worldContext);
}

size_t SpriteManager::EliminateByAccount(const std::string& accountId, void* worldContext) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = players_.find(accountId);
    if (it == players_.end()) return 0;
    return DropRemainingSpritesOnElimination(it->second, worldContext);
}

size_t SpriteManager::ExtractByAccount(const std::string& accountId) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = players_.find(accountId);
    if (it == players_.end()) return 0;
    return CommitExtractionOnVictory(it->second);
}

PlayerSpriteState SpriteManager::SnapshotPlayer(const std::string& accountId) const {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = players_.find(accountId);
    if (it == players_.end()) {
        PlayerSpriteState empty{};
        empty.accountId = accountId;
        return empty;
    }
    return it->second;
}

void SpriteManager::Reset() {
    std::lock_guard<std::mutex> lock(mutex_);
    players_.clear();
}

std::string SpriteManager::StatusJson() const {
    std::lock_guard<std::mutex> lock(mutex_);
    std::ostringstream out;
    out << "{\"ok\":true,\"allowTeammateSteal\":"
        << (allowTeammateSteal ? "true" : "false")
        << ",\"maxCarriedSlots\":" << kMaxCarriedSlots
        << ",\"playerCount\":" << players_.size()
        << ",\"players\":[";
    bool first_player = true;
    for (const auto& [account, player] : players_) {
        if (!first_player) out << ",";
        first_player = false;
        out << "{\"accountId\":\"" << JsonEscape(account) << "\","
            << "\"teamId\":" << static_cast<int>(player.teamId) << ","
            << "\"equippedBackSlot\":" << SlotJson(player.equippedBackSlot) << ","
            << "\"carriedSlots\":[";
        for (size_t i = 0; i < player.carriedSlots.size(); ++i) {
            if (i) out << ",";
            out << SlotJson(player.carriedSlots[i]);
        }
        out << "]}";
    }
    out << "]}";
    return out.str();
}

void SpriteManager::DetachFromExtractionFrameSEH(const std::string& accountId, void* spriteActor) {
    PROJECTR_SEH_TRY {
        if (spriteActor && callbacks.onDetachFromFrame) {
            ActiveSpriteSlot slot{};
            slot.spawnedActor = spriteActor;
            callbacks.onDetachFromFrame(accountId, slot);
        }
    } PROJECTR_SEH_EXCEPT {}
}

void SpriteManager::AttachToExtractionFrameSEH(const std::string& accountId, void* spriteActor) {
    PROJECTR_SEH_TRY {
        if (spriteActor && callbacks.onAttachToFrame) {
            ActiveSpriteSlot slot{};
            slot.spawnedActor = spriteActor;
            callbacks.onAttachToFrame(accountId, slot);
        }
    } PROJECTR_SEH_EXCEPT {}
}

void SpriteManager::ApplySpritePassiveAndAbilitySEH(
    const std::string& accountId,
    const ActiveSpriteSlot& slot,
    void* worldContext) {
    (void)worldContext;
    PROJECTR_SEH_TRY {
        if (callbacks.onApplyAbility) callbacks.onApplyAbility(accountId, slot);
    } PROJECTR_SEH_EXCEPT {}
}

void SpriteManager::SpawnWorldSpritePickupSEH(
    const std::string& accountId,
    const ActiveSpriteSlot& slot,
    void* worldContext) {
    (void)worldContext;
    PROJECTR_SEH_TRY {
        if (callbacks.onWorldPickup) callbacks.onWorldPickup(accountId, slot);
    } PROJECTR_SEH_EXCEPT {}
}

} // namespace ProjectR::Sprites

extern "C" {

using ProjectR::Sprites::GlobalSpriteManager;

namespace {
bool SpriteAcountOrDefault(const char* input, std::string& out) {
    if (!input || !*input) return false;
    out = input;
    return out.size() <= 128;
}
} // namespace

void ProjectR_GS_SpriteReset() {
    GlobalSpriteManager().Reset();
}

int ProjectR_GS_SpriteRegisterPlayer(const char* accountId, unsigned char teamId) {
    std::string account;
    if (!SpriteAcountOrDefault(accountId, account)) return 0;
    GlobalSpriteManager().RegisterPlayer(account, teamId);
    return 1;
}

int ProjectR_GS_SpriteGrantCarried(const char* accountId,
                                   const char* spriteId,
                                   const char* variant,
                                   unsigned char level,
                                   int extracted) {
    std::string account;
    if (!SpriteAcountOrDefault(accountId, account) || !spriteId || !*spriteId) return 0;
    return GlobalSpriteManager().GrantCarriedSprite(
               account,
               spriteId,
               variant ? variant : "Base",
               level,
               extracted != 0,
               nullptr)
        ? 1
        : 0;
}

int ProjectR_GS_SpriteTrySteal(const char* thiefAccountId, const char* victimAccountId) {
    std::string thief;
    std::string victim;
    if (!SpriteAcountOrDefault(thiefAccountId, thief) || !SpriteAcountOrDefault(victimAccountId, victim)) return 0;
    return GlobalSpriteManager().TryStealByAccount(thief, victim, nullptr) ? 1 : 0;
}

int ProjectR_GS_SpriteEliminate(const char* accountId) {
    std::string account;
    if (!SpriteAcountOrDefault(accountId, account)) return 0;
    return static_cast<int>(GlobalSpriteManager().EliminateByAccount(account, nullptr));
}

int ProjectR_GS_SpriteExtract(const char* accountId) {
    std::string account;
    if (!SpriteAcountOrDefault(accountId, account)) return 0;
    return static_cast<int>(GlobalSpriteManager().ExtractByAccount(account));
}

const char* ProjectR_GS_SpriteStatusJson() {
    static thread_local std::string cached;
    cached = GlobalSpriteManager().StatusJson();
    return cached.c_str();
}

int ProjectR_GS_SpriteSetAllowTeammateSteal(int allow) {
    GlobalSpriteManager().SetAllowTeammateSteal(allow != 0);
    return 1;
}

int ProjectR_GS_SpritePlayerHasAny(const char* accountId) {
    std::string account;
    if (!SpriteAcountOrDefault(accountId, account)) return 0;
    return GlobalSpriteManager().SnapshotPlayer(account).HasAnySprite() ? 1 : 0;
}

} // extern "C"
