// Host-runnable test for display-name propagation helpers.
// Build: g++ -std=c++20 -I project-r-gameserver project-r-gameserver/tests/display_name_roster_test.cpp -o /tmp/display_name_roster_test

#include "display_name_roster.h"

#include <cassert>
#include <iostream>

using ProjectR::Server::RosterLine;
using ProjectR::Server::SanitizeDisplayName;

int main() {
    // Bracketed tags are removed so every player keeps a custom name.
    assert(SanitizeDisplayName("[EPIC] carmiela", "fallback") == "carmiela");
    assert(SanitizeDisplayName("  [EPIC]   carmiela  ", "fallback") == "carmiela");
    assert(SanitizeDisplayName("Player[Dev]", "fallback") == "Player");
    assert(SanitizeDisplayName("[EPIC]Carmiela", "fallback") == "Carmiela");
    assert(SanitizeDisplayName("Carmiela Custom", "fallback") == "Carmiela Custom");
    // Control characters, newlines and protocol separators are removed.
    assert(SanitizeDisplayName("Bad\nName|Injected\r", "fallback") == "Bad Name Injected");
    assert(SanitizeDisplayName("   ", "acct_1") == "acct_1");
    assert(SanitizeDisplayName(std::string("\x01\x02", 2), "acct_2") == "acct_2");
    // Roster lines carry the exact verified custom name for two clients.
    const std::string host = RosterLine(1, "discord_100", "Carmiela Custom");
    const std::string guest = RosterLine(2, "discord_200", "Normal Player");
    assert(host == "1|discord_100|Carmiela Custom");
    assert(guest == "2|discord_200|Normal Player");
    assert(RosterLine(3, "discord_300", "[EPIC] carmiela") == "3|discord_300|carmiela");
    // Overlong names are bounded.
    const std::string long_name = SanitizeDisplayName(std::string(200, 'a'), "fallback");
    assert(long_name.size() == 64);
    std::cout << "display_name_roster_test: PASS\n";
    return 0;
}
