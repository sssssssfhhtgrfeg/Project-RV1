#pragma once

#include "ue_reflection.h"
#include <cstdint>
#include <string>

namespace ProjectR::Server {

// Server-side movement and fire-rate validation.
class ServerShield {
public:
    static ServerShield& Instance();
    bool AuthorizeAdminSecret(const std::string& secret);
    bool ValidatePlayerMovement(const std::string& player_id,
                                const ProjectR::UE::FVector& prev_pos,
                                const ProjectR::UE::FVector& next_pos,
                                double delta_seconds);
    bool ValidateFireRate(const std::string& player_id,
                          double seconds_since_last_shot,
                          double min_weapon_interval);
    uint64_t BlockedViolations() const;
};

} // namespace ProjectR::Server
