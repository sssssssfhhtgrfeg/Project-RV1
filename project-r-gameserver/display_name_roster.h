#pragma once

// Pure helpers for verified display-name propagation over the UDP protocol and
// party roster. Kept free of Windows headers so host tests can compile them.

#include <cstdint>
#include <string>

namespace ProjectR::Server {

// Removes control characters, newlines and protocol separators ('|'), trims
// surrounding spaces and collapses repeated spaces. Bracketed dev tags such as
// "[EPIC] carmiela" are preserved intact. Falls back when the result is empty.
inline std::string SanitizeDisplayName(const std::string& raw, const std::string& fallback) {
    std::string cleaned;
    cleaned.reserve(raw.size());
    bool last_space = false;
    for (unsigned char c : raw) {
        if (c < 0x20 || c == 0x7f || c == '|') {
            if (!cleaned.empty() && !last_space) {
                cleaned.push_back(' ');
                last_space = true;
            }
            continue;
        }
        if (c == ' ') {
            if (!cleaned.empty() && !last_space) {
                cleaned.push_back(' ');
                last_space = true;
            }
            continue;
        }
        if (cleaned.size() >= 64) break;
        cleaned.push_back(static_cast<char>(c));
        last_space = false;
    }
    while (!cleaned.empty() && cleaned.back() == ' ') cleaned.pop_back();
    if (!cleaned.empty()) return cleaned;
    std::string safe_fallback = fallback;
    for (unsigned char c : fallback) {
        if (c < 0x20 || c == 0x7f || c == '|') safe_fallback.clear();
    }
    return safe_fallback;
}

// One line of the PartySync roster message: "<playerId>|<accountId>|<displayName>".
inline std::string RosterLine(uint32_t player_id, const std::string& account_id,
                              const std::string& display_name) {
    return std::to_string(player_id) + "|" + account_id + "|" +
           SanitizeDisplayName(display_name, account_id);
}

} // namespace ProjectR::Server
