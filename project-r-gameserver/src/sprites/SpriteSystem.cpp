#include <cstdint>
#include <string>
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

struct ActiveSpriteSlot {
    std::string spriteId;
    std::string variant;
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
};

class SpriteManager {
public:
    bool allowTeammateSteal = false;

    bool TryStealSpriteFromKnockedPlayer(
        PlayerSpriteState& thief,
        PlayerSpriteState& knockedVictim,
        void* worldContext) {
        if (thief.teamId == knockedVictim.teamId && !allowTeammateSteal) {
            return false;
        }
        if (knockedVictim.equippedBackSlot.spriteId.empty() && knockedVictim.carriedSlots.empty()) {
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
        } else {
            thief.carriedSlots.push_back(stolen);
        }
        ApplySpritePassiveAndAbilitySEH(thief.accountId, stolen, worldContext);
        return true;
    }

    void DropRemainingSpritesOnElimination(PlayerSpriteState& eliminatedVictim, void* worldContext) {
        if (!eliminatedVictim.equippedBackSlot.spriteId.empty()) {
            SpawnWorldSpritePickupSEH(eliminatedVictim.equippedBackSlot, worldContext);
            eliminatedVictim.equippedBackSlot = {};
        }
        for (auto& slot : eliminatedVictim.carriedSlots) {
            SpawnWorldSpritePickupSEH(slot, worldContext);
        }
        eliminatedVictim.carriedSlots.clear();
        NotifyBackendSpriteLostOnDeath(eliminatedVictim.accountId);
    }

private:
    void DetachFromExtractionFrameSEH(const std::string&, void* spriteActor) {
        PROJECTR_SEH_TRY {
            if (!spriteActor) return;
        } PROJECTR_SEH_EXCEPT {}
    }

    void AttachToExtractionFrameSEH(const std::string&, void* spriteActor) {
        PROJECTR_SEH_TRY {
            if (!spriteActor) return;
        } PROJECTR_SEH_EXCEPT {}
    }

    void ApplySpritePassiveAndAbilitySEH(const std::string&, const ActiveSpriteSlot&, void* worldContext) {
        PROJECTR_SEH_TRY {
            if (!worldContext) return;
        } PROJECTR_SEH_EXCEPT {}
    }

    void SpawnWorldSpritePickupSEH(const ActiveSpriteSlot&, void* worldContext) {
        PROJECTR_SEH_TRY {
            if (!worldContext) return;
        } PROJECTR_SEH_EXCEPT {}
    }

    void NotifyBackendSpriteLostOnDeath(const std::string&) {
        // Async HTTP POST to /api/sprites/mark-lost is issued by the native RPC bridge.
    }
};

} // namespace ProjectR::Sprites
