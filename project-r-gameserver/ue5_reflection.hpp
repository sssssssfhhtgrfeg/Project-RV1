#pragma once

// Umbrella header kept for existing includes. The universal cross-build
// reflection layer lives in ue_reflection.h/.cpp; ProjectR::UE5 is a
// compatibility alias for code written against ProjectR::UE5.

#include "ue_reflection.h"
#include "ue_helpers.h"
#include "gamemodes.h"
#include "playlist_registry.h"
#include "anticheat.h"
#include "rewards.h"
#include "bots.h"
#include "npcs.h"
#include "stw.h"
#include "creative.h"
#include "metaverse.h"
#include "gameplay_modern.h"
#include "gameserver_net.h"

namespace ProjectR::UE5 {
using namespace ProjectR::UE;
}
