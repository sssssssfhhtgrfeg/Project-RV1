#pragma once

#include "ue_reflection.h"
#include "gamemodes.h"
#include <string>

namespace ProjectR::Server {

// Posts match results to the Rust backend so redb grants pass XP and mission rewards.
class RewardReporter {
public:
    static RewardReporter& Instance();
    bool PostMatchReward(const MatchRewardPayload& payload);
    bool PostJson(const std::string& path, const std::string& body) const;
};

} // namespace ProjectR::Server
