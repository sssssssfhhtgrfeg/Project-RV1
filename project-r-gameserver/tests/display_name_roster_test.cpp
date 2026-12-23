// Host-runnable test for display-name propagation helpers.
// Build: g++ -std=c++20 -I project-r-gameserver project-r-gameserver/tests/display_name_roster_test.cpp -o /tmp/display_name_roster_test

#include "display_name_roster.h"

#include <cassert>
#include <iostream>

using ProjectR::Server::RosterLine;
using ProjectR::Server::SanitizeDisplayName;

int main() {
    // Dev names with brackets and spaces stay intact.
    assert(SanitizeDisplayName("[EPIC] carmiela", "fallback") == "[EPIC] carmiela");
    assert(SanitizeDisplayName("  [EPIC]   carmiela  ", "fallback") == "[EPIC] carmiela");
    // Control characters, newlines and protocol separators are removed.
    assert(SanitizeDisplayName("Bad\nName|Injected\r", "fallback") == "Bad Name Injected");
    assert(SanitizeDisplayName("   ", "acct_1") == "acct_1");
    assert(SanitizeDisplayName(std::string("\x01\x02", 2), "acct_2") == "acct_2");
    // Roster lines carry the exact verified name for two simulated clients.
    const std::string host = RosterLine(1, "discord_100", "[EPIC] carmiela");
    const std::string guest = RosterLine(2, "discord_200", "Normal Player");
    assert(host == "1|discord_100|[EPIC] carmiela");
    assert(guest == "2|discord_200|Normal Player");
    // Overlong names are bounded.
    const std::string long_name = SanitizeDisplayName(std::string(200, 'a'), "fallback");
    assert(long_name.size() == 64);
    std::cout << "display_name_roster_test: PASS\n";
    return 0;
}
