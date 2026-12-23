#pragma once

// Small reflection-driven helpers shared by the gameplay modules.

#include "ue_reflection.h"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace ProjectR::UE {

inline std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

inline std::wstring WidenAscii(const std::string& s) {
    std::wstring out;
    out.reserve(s.size());
    for (unsigned char c : s) out.push_back(static_cast<wchar_t>(c));
    return out;
}

// Builds a temporary FString that points at the given wide buffer (which must
// outlive the call).
inline FString TempFString(const std::wstring& wide) {
    FString s;
    s.Data = const_cast<wchar_t*>(wide.c_str());
    s.NumElements = static_cast<int32_t>(wide.size() + 1);
    s.MaxElements = s.NumElements;
    return s;
}

// Spawns an actor through UWorld::SpawnActor (or BeginDeferredActorSpawnFromClass)
// with arguments filled from the function's real reflected parameter list, so
// the call adapts to engine version differences.
inline UObject* SpawnActorThroughWorld(UObject* world, UObject* actor_class, const FVector& location,
                                       const FRotator& rotation) {
    if (!world || !actor_class || !world->ClassPrivate) return nullptr;
    auto& r = ReflectionResolver::Instance();
    UObject* fn = r.FindFunction(world->ClassPrivate, "SpawnActor");
    if (!fn) fn = r.FindFunction(world->ClassPrivate, "BeginDeferredActorSpawnFromClass");
    if (!fn) return nullptr;

    std::vector<PropertyInfo> params;
    int32_t buffer_size = 0;
    r.ResolveFunctionParams(fn, params, buffer_size, nullptr);
    std::vector<uint8_t> buffer(static_cast<size_t>(std::max<int32_t>(buffer_size, 64)), 0);

    FVector loc = location;
    FRotator rot = rotation;
    for (const PropertyInfo& p : params) {
        if (p.Offset < 0 || static_cast<size_t>(p.Offset) >= buffer.size()) continue;
        const size_t available = buffer.size() - static_cast<size_t>(p.Offset);
        const size_t declared = static_cast<size_t>(std::max(p.Size, 0));
        uint8_t* dst = buffer.data() + p.Offset;
        const std::string name = LowerCopy(p.Name);
        if (name == "class" || name == "actorclass" || name == "actorclassptr") {
            if (available >= sizeof(void*)) std::memcpy(dst, &actor_class, sizeof(void*));
        } else if (name == "location" || name == "spawnlocation" || name == "transformlocation") {
            if (p.Size == 8) {
                if (available >= sizeof(FVector*)) {
                    FVector* ptr = &loc;
                    std::memcpy(dst, &ptr, sizeof(void*));
                }
            } else if (p.Size >= 24) {
                if (available >= 24) std::memcpy(dst, &loc, 24);
            } else if (p.Size >= 12) {
                if (available >= 12) {
                    const float xyz[3] = {static_cast<float>(loc.X), static_cast<float>(loc.Y), static_cast<float>(loc.Z)};
                    std::memcpy(dst, xyz, 12);
                }
            }
        } else if (name == "rotation" || name == "spawnrotation" || name == "transformrotation") {
            if (p.Size == 8) {
                if (available >= sizeof(FRotator*)) {
                    FRotator* ptr = &rot;
                    std::memcpy(dst, &ptr, sizeof(void*));
                }
            } else if (p.Size >= 24) {
                if (available >= 24) std::memcpy(dst, &rot, 24);
            } else if (p.Size >= 12) {
                if (available >= 12) {
                    const float pyr[3] = {static_cast<float>(rot.Pitch), static_cast<float>(rot.Yaw),
                                          static_cast<float>(rot.Roll)};
                    std::memcpy(dst, pyr, 12);
                }
            }
        } else if (name == "transform") {
            if (declared != 8 && available > 0) {
                FTransform t;
                t.Translation = loc;
                std::memcpy(dst, &t, std::min({declared, available, sizeof(FTransform)}));
            }
        } else if (name == "ownerspawnparameters" || name == "spawnparameters") {
            // Left zeroed: defaults (no owner, always spawn, default collision).
        }
    }

    r.ProcessEvent(world, fn, buffer.data());
    UObject* result = nullptr;
    for (const PropertyInfo& p : params) {
        if (p.Name == "ReturnValue" && p.Size == 8 &&
            static_cast<size_t>(p.Offset) + 8 <= buffer.size()) {
            std::memcpy(&result, buffer.data() + p.Offset, 8);
            break;
        }
    }
    return result;
}

// Grants an item through K2_GiveItemToPlayer / GiveItemToPlayer when the
// engine exposes them; returns false when the function is absent.
inline bool GiveItemToController(UObject* controller, const std::string& item_id, int quantity = 1,
                                 int ammo = 0) {
    if (!controller || item_id.empty()) return false;
    auto& r = ReflectionResolver::Instance();
    const std::wstring wide = WidenAscii(item_id);
    FString fstr = TempFString(wide);
    for (const char* fname : {"K2_GiveItemToPlayer", "GiveItemToPlayer", "AddItemToInventory"}) {
        if (!r.HasFunction(controller, fname)) continue;
        std::vector<FunctionArg> args;
        args.push_back(FunctionArg::Raw("ItemId", &fstr, sizeof(FString)));
        args.push_back(FunctionArg::Raw("ItemDefinition", &fstr, sizeof(FString)));
        args.push_back(FunctionArg::Raw("Item", &fstr, sizeof(FString)));
        args.push_back(FunctionArg::Int("Quantity", quantity));
        args.push_back(FunctionArg::Int("Count", quantity));
        args.push_back(FunctionArg::Int("Ammo", ammo));
        args.push_back(FunctionArg::Bool("bNotifyPlayer", true));
        args.push_back(FunctionArg::Bool("bAddToQuickbar", false));
        if (r.CallFunction(controller, fname, args)) return true;
    }
    return false;
}

// Hydrates the backend-verified display name on a player controller/state.
// Sets `PlayerNamePrivate` (and `PlayerName` as a legacy fallback) and invokes
// `OnRep_PlayerName` so lobby, party/voice, elimination feed and scoreboard
// surfaces refresh immediately. Safe to call repeatedly.
inline bool HydratePlayerDisplayName(UObject* controller_or_state, const std::string& display_name) {
    if (!controller_or_state || display_name.empty() || display_name.size() > 64) return false;
    auto& r = ReflectionResolver::Instance();
    UObject* target = controller_or_state;
    // Prefer the PlayerState when called with a controller.
    for (const char* state_prop : {"PlayerState", "MyPlayerState"}) {
        UObject* player_state = nullptr;
        if (r.GetObjectProperty(controller_or_state, state_prop, player_state) && player_state) {
            target = player_state;
            break;
        }
    }
    bool wrote = false;
    for (const char* prop : {"PlayerNamePrivate", "PlayerName"}) {
        if (r.SetStringProperty(target, prop, display_name)) wrote = true;
    }
    if (!wrote) return false;
    for (const char* rep : {"OnRep_PlayerName", "OnRep_PlayerNamePrivate"}) {
        if (r.HasFunction(target, rep)) {
            r.CallFunction(target, rep);
            break;
        }
    }
    return true;
}

inline std::string ControllerAccountId(const UObject* controller) {
    if (!controller) return "";
    auto& r = ReflectionResolver::Instance();
    for (const char* prop : {"AccountId", "AccountID", "PlayerAccountId", "UniquePlayerId", "PlayerName",
                             "DisplayName"}) {
        std::string value;
        if (r.GetStringProperty(controller, prop, value) && !value.empty()) return value;
        if (r.GetNameProperty(controller, prop, value) && !value.empty()) return value;
    }
    char buf[40]{};
    std::snprintf(buf, sizeof(buf), "player_%llx",
                  static_cast<unsigned long long>(reinterpret_cast<uintptr_t>(controller) & 0xFFFFF));
    return buf;
}

inline UObject* ControllerPawn(const UObject* controller) {
    if (!controller) return nullptr;
    auto& r = ReflectionResolver::Instance();
    for (const char* prop : {"MyFortPawn", "Pawn", "AcknowledgedPawn", "Character"}) {
        UObject* pawn = nullptr;
        if (r.GetObjectProperty(controller, prop, pawn) && pawn) return pawn;
    }
    return nullptr;
}

inline bool ReadActorLocation(const UObject* actor, FVector& out) {
    if (!actor) return false;
    auto& r = ReflectionResolver::Instance();
    if (r.GetVectorProperty(actor, "K2_Location", out)) return true;
    if (r.GetVectorProperty(actor, "Location", out)) return true;
    UObject* root = nullptr;
    if (r.GetObjectProperty(actor, "RootComponent", root) && root) {
        if (r.GetVectorProperty(root, "RelativeLocation", out)) return true;
        if (r.GetVectorProperty(root, "ComponentLocation", out)) return true;
    }
    return false;
}

} // namespace ProjectR::UE
