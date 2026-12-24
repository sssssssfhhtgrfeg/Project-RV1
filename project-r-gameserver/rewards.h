#pragma once

#include "ue_reflection.h"
#include "gamemodes.h"
#include <string>

namespace ProjectR::Server {

// Result of the C++ human-only commit gate. Bot payloads always get
// 403 Forbidden (`BOT_NOT_ELIGIBLE`) and never reach the backend.
struct CommitMatchResult {
    int status_code = 0;
    bool accepted = false;
    bool bot_blocked = false;
    std::string code;
    std::string body;
};

// Returns true when the payload belongs to an AI/bot participant.
bool IsBotRewardBlocked(const MatchRewardPayload& payload);

// Pure C++ gate/candidate builder used by RewardReporter and tests.
CommitMatchResult EvaluateCommitMatch(const MatchRewardPayload& payload);
std::string BuildMatchRewardJson(const MatchRewardPayload& payload);
std::string BuildCommitMatchJson(const MatchRewardPayload& payload);

// Posts match results to the Rust backend so SQLite grants pass XP and mission
// rewards, and commits human-only competitive results.
class RewardReporter {
public:
    static RewardReporter& Instance();
    bool PostMatchReward(const MatchRewardPayload& payload);
    // Human-only commit to `/api/projectr/matches/commit`. Bot payloads return
    // false immediately (HTTP 403 equivalent) and never call the network.
    bool CommitMatch(const MatchRewardPayload& payload);
    bool PostCommitMatch(const MatchRewardPayload& payload);
    bool PostJson(const std::string& path, const std::string& body) const;
};

} // namespace ProjectR::Server
