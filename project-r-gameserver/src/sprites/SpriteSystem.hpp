#pragma once

#include <cstdint>
#include <functional>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

namespace ProjectR::Sprites {

// Runtime-only Sprite state. Picking up/stealing a Sprite never writes the
// player's permanent collection; only an explicit extraction event calls the
// backend `POST /api/sprites/extract` through the callback bridge.
struct ActiveSpriteSlot {
    std::string spriteId;
    std::string variant = "Base";
    uint8_t level = 1; // 1..=5 Mastery
    uint32_t xp = 0;
    bool extracted = false;
    void* spawnedActor = nullptr;
};

struct PlayerSpriteState {
    std::string accountId;
    uint8_t teamId = 0;
    ActiveSpriteSlot equippedBackSlot;
    std::vector<ActiveSpriteSlot> carriedSlots;

    bool HasAnySprite() const {
        return !equippedBackSlot.spriteId.empty() || !carriedSlots.empty();
    }
};

struct SpriteRuntimeCallbacks {
    // Called when a player is eliminated while holding Sprites. The native RPC
    // bridge uses this to POST `/api/sprites/mark-lost` so the Sprite requires
    // Sprite Dust to summon again.
    std::function<void(const std::string& accountId)> onLostOnDeath;
    // Called for every Sprite that reaches a successful extraction. The
    // backend extraction route is the only writer of collection rows.
    std::function<void(const std::string& accountId, const ActiveSpriteSlot& sprite)> onExtracted;
    // Optional gameplay hooks for world pickups / extraction frame attachment.
    std::function<void(const std::string& accountId, const ActiveSpriteSlot& sprite)> onWorldPickup;
    std::function<void(const std::string& accountId, const ActiveSpriteSlot& sprite)> onAttachToFrame;
    std::function<void(const std::string& accountId, const ActiveSpriteSlot& sprite)> onDetachFromFrame;
    std::function<void(const std::string& accountId, const ActiveSpriteSlot& sprite)> onApplyAbility;
};

class SpriteManager {
public:
    static constexpr size_t kMaxCarriedSlots = 5;

    bool allowTeammateSteal = false;
    SpriteRuntimeCallbacks callbacks;

    bool TryStealSpriteFromKnockedPlayer(
        PlayerSpriteState& thief,
        PlayerSpriteState& knockedVictim,
        void* worldContext);

    // Eliminated players drop every held Sprite into the world and notify the
    // backend that the Sprites were lost on death.
    size_t DropRemainingSpritesOnElimination(PlayerSpriteState& eliminatedVictim, void* worldContext);

    // Add a carried Sprite (e.g. from a world pickup). Returns false if full.
    bool AddCarriedSprite(PlayerSpriteState& player, const ActiveSpriteSlot& slot);

    // Successful extraction: marks Sprites extracted, invokes onExtracted for
    // each, and clears the in-match slots. Permanent persistence is done by the
    // backend only.
    size_t CommitExtractionOnVictory(PlayerSpriteState& player);

    // Returns true when the lost-on-death callback ran.
    bool NotifyBackendSpriteLostOnDeath(const std::string& accountId);

    // ---- Thread-safe account registry used by the native RPC/C ABI bridge ----
    void RegisterPlayer(const std::string& accountId, uint8_t teamId);
    bool GrantCarriedSprite(const std::string& accountId,
                            const std::string& spriteId,
                            const std::string& variant,
                            uint8_t level,
                            bool extracted,
                            void* spawnedActor = nullptr);
    bool TryStealByAccount(const std::string& thiefAccountId,
                           const std::string& victimAccountId,
                           void* worldContext = nullptr);
    size_t EliminateByAccount(const std::string& accountId, void* worldContext = nullptr);
    size_t ExtractByAccount(const std::string& accountId);
    PlayerSpriteState SnapshotPlayer(const std::string& accountId) const;
    void SetAllowTeammateSteal(bool allow);
    void Reset();

    std::string StatusJson() const;

private:
    void DetachFromExtractionFrameSEH(const std::string& accountId, void* spriteActor);
    void AttachToExtractionFrameSEH(const std::string& accountId, void* spriteActor);
    void ApplySpritePassiveAndAbilitySEH(const std::string& accountId,
                                         const ActiveSpriteSlot& slot,
                                         void* worldContext);
    void SpawnWorldSpritePickupSEH(const std::string& accountId,
                                   const ActiveSpriteSlot& slot,
                                   void* worldContext);

    mutable std::mutex mutex_;
    std::unordered_map<std::string, PlayerSpriteState> players_;
};

SpriteManager& GlobalSpriteManager();

} // namespace ProjectR::Sprites

extern "C" {

// C ABI consumed by dllmain / native RPC bindings and UE ProcessEvent hooks.
// All strings returned by StatusJson stay valid until the next call.
#if defined(_WIN32)
#define PROJECTR_SPRITE_API __declspec(dllexport)
#else
#define PROJECTR_SPRITE_API __attribute__((visibility("default")))
#endif

PROJECTR_SPRITE_API void ProjectR_GS_SpriteReset();
PROJECTR_SPRITE_API int ProjectR_GS_SpriteRegisterPlayer(const char* accountId, unsigned char teamId);
PROJECTR_SPRITE_API int ProjectR_GS_SpriteGrantCarried(const char* accountId,
                                                       const char* spriteId,
                                                       const char* variant,
                                                       unsigned char level,
                                                       int extracted);
PROJECTR_SPRITE_API int ProjectR_GS_SpriteTrySteal(const char* thiefAccountId,
                                                   const char* victimAccountId);
PROJECTR_SPRITE_API int ProjectR_GS_SpriteEliminate(const char* accountId);
PROJECTR_SPRITE_API int ProjectR_GS_SpriteExtract(const char* accountId);
PROJECTR_SPRITE_API const char* ProjectR_GS_SpriteStatusJson();
PROJECTR_SPRITE_API int ProjectR_GS_SpriteSetAllowTeammateSteal(int allow);
PROJECTR_SPRITE_API int ProjectR_GS_SpritePlayerHasAny(const char* accountId);

} // extern "C"
