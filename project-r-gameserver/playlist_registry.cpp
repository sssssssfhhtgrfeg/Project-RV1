#include "playlist_registry.h"
#include "gamemodes.h"

#include <winhttp.h>

#include <algorithm>
#include <cctype>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <unordered_set>

namespace ProjectR::Server {

namespace {

struct BuiltinPlaylist {
    const char* Id;
    const char* DisplayName;
    const char* Tags[4];
};

// Mirrors project-r-shared/src/universe.rs curated_playlist_catalog().
const BuiltinPlaylist kBuiltinPlaylists[] = {
    {"Playlist_DefaultSolo", "Battle Royale (Solo)", {"DefaultSolo"}},
    {"Playlist_DefaultDuo", "Battle Royale (Duo)", {"DefaultDuo"}},
    {"Playlist_DefaultTrio", "Battle Royale (Trio)", {"DefaultTrio"}},
    {"Playlist_DefaultTrios", "Battle Royale (Trios)", {"DefaultTrios", "DefaultTrio"}},
    {"Playlist_Trios", "Battle Royale (Trios)", {"Playlist_Trios"}},
    {"Playlist_DefaultSquad", "Battle Royale (Squad)", {"DefaultSquad"}},
    {"Playlist_ShowdownAlt_Solo", "Ranked / Arena (Solo)", {"ShowdownAlt_Solo"}},
    {"Playlist_ShowdownAlt_Duo", "Ranked / Arena (Duo)", {"ShowdownAlt_Duo"}},
    {"Playlist_ShowdownAlt_Trio", "Ranked / Arena (Trio)", {"ShowdownAlt_Trio"}},
    {"Playlist_ShowdownAlt_Squad", "Ranked / Arena (Squad)", {"ShowdownAlt_Squad"}},
    {"Playlist_LateGame", "Lategame", {"LateGame"}},
    {"Playlist_LateGame_Solo", "Lategame (Solo)", {"LateGame_Solo"}},
    {"Playlist_LateGame_Trios", "Lategame (Trios)", {"LateGame_Trios"}},
    {"Playlist_ShowdownAlt_BlueCheese_Regular_Solo", "Late Game Arena (Solo)", {"ShowdownAlt_BlueCheese_Regular_Solo"}},
    {"Playlist_ShowdownAlt_BlueCheese_Regular_Trios", "Late Game Arena (Trios)", {"ShowdownAlt_BlueCheese_Regular_Trios"}},
    {"Playlist_Figment_Default", "Fortnite OG", {"Figment_Default"}},
    {"Playlist_Figment_DefaultSolo", "Fortnite OG (Solo)", {"Figment_DefaultSolo", "Figment"}},
    {"Playlist_Figment_DefaultDuo", "Fortnite OG (Duo)", {"Figment_DefaultDuo"}},
    {"Playlist_Figment_DefaultTrio", "Fortnite OG (Trio)", {"Figment_DefaultTrio"}},
    {"Playlist_Figment_DefaultSquad", "Fortnite OG (Squad)", {"Figment_DefaultSquad"}},
    {"Playlist_FigmentSolo", "Fortnite OG (Solo)", {"FigmentSolo"}},
    {"Playlist_FigmentDuo", "Fortnite OG (Duo)", {"FigmentDuo"}},
    {"Playlist_FigmentTrio", "Fortnite OG (Trio)", {"FigmentTrio"}},
    {"Playlist_FigmentSquad", "Fortnite OG (Squad)", {"FigmentSquad"}},
    {"Playlist_FigmentNoBuildSolo", "Fortnite OG Zero Build (Solo)", {"FigmentNoBuildSolo"}},
    {"Playlist_FigmentNoBuildDuo", "Fortnite OG Zero Build (Duo)", {"FigmentNoBuildDuo"}},
    {"Playlist_FigmentNoBuildTrio", "Fortnite OG Zero Build (Trio)", {"FigmentNoBuildTrio"}},
    {"Playlist_FigmentNoBuildSquad", "Fortnite OG Zero Build (Squad)", {"FigmentNoBuildSquad"}},
    {"Playlist_NoBuildBR_Solo", "Zero Build (Solo)", {"NoBuildBR_Solo"}},
    {"Playlist_NoBuildBR_Duo", "Zero Build (Duo)", {"NoBuildBR_Duo"}},
    {"Playlist_NoBuildBR_Trio", "Zero Build (Trio)", {"NoBuildBR_Trio"}},
    {"Playlist_NoBuildBR_Squad", "Zero Build (Squad)", {"NoBuildBR_Squad"}},
    {"Playlist_NoBuildSolo", "Zero Build (Solo)", {"NoBuildSolo"}},
    {"Playlist_NoBuildDuo", "Zero Build (Duo)", {"NoBuildDuo"}},
    {"Playlist_NoBuildTrio", "Zero Build (Trio)", {"NoBuildTrio"}},
    {"Playlist_NoBuildSquad", "Zero Build (Squad)", {"NoBuildSquad"}},
    {"Playlist_BlastBerry_Solo", "Reload (Solo)", {"BlastBerry_Solo"}},
    {"Playlist_BlastBerry_Duo", "Reload (Duo)", {"BlastBerry_Duo"}},
    {"Playlist_BlastBerry_Squads", "Reload (Squads)", {"BlastBerry_Squads", "BlastBerry"}},
    {"Playlist_BlastBerry_Trio", "Reload (Trio)", {"BlastBerry_Trio"}},
    {"Playlist_BlastBerrySolo", "Reload (Solo)", {"BlastBerrySolo"}},
    {"Playlist_BlastBerryDuo", "Reload (Duo)", {"BlastBerryDuo"}},
    {"Playlist_BlastBerryTrio", "Reload (Trio)", {"BlastBerryTrio"}},
    {"Playlist_BlastBerrySquad", "Reload (Squads)", {"BlastBerrySquad"}},
    {"Playlist_BlastBerryNoBuildSolo", "Reload Zero Build (Solo)", {"BlastBerryNoBuildSolo"}},
    {"Playlist_BlastBerryNoBuildDuo", "Reload Zero Build (Duo)", {"BlastBerryNoBuildDuo"}},
    {"Playlist_BlastBerryNoBuildTrio", "Reload Zero Build (Trio)", {"BlastBerryNoBuildTrio"}},
    {"Playlist_BlastBerryNoBuildSquad", "Reload Zero Build (Squad)", {"BlastBerryNoBuildSquad"}},
    {"Playlist_Blitz_Default", "Blitz Royale", {"Blitz"}},
    {"Playlist_Blitz_Solo", "Blitz Royale (Solo)", {"Blitz_Solo"}},
    {"Playlist_Blitz_Duos", "Blitz Royale (Duos)", {"Blitz_Duos"}},
    {"Playlist_Blitz_Squad", "Blitz Royale (Squad)", {"Blitz_Squad"}},
    {"Playlist_RespawnRumble", "Respawn Rumble", {"RespawnRumble"}},
    {"Playlist_ArenasBoxfights", "Arenas Boxfights", {"ArenasBoxfights", "Boxfights"}},
    {"Playlist_Delulu", "Delulu Mode", {"Delulu"}},
    {"Playlist_Papaya", "Party Royale", {"Papaya"}},
    {"Playlist_PartyRoyale", "Party Royale", {"PartyRoyale"}},
    {"Playlist_LegendsLanding", "Legends Landing", {"LegendsLanding", "Legends_Landing"}},
    {"Playlist_PlaygroundV2", "Playground / Creative", {"PlaygroundV2", "Playground", "Creative"}},
    {"Playlist_BattleLab", "Battle Lab", {"BattleLab"}},
    {"Playlist_CreativeHub", "Creative Hub", {"CreativeHub"}},
    {"Playlist_Creative", "Creative", {"Creative"}},
    {"Playlist_Creative_PlayOnly", "Creative Hub (Play Only)", {"Creative_PlayOnly"}},
    {"Playlist_Creative_Play_V2", "Creative Matchmaking", {"Creative_Play_V2"}},
    {"Playlist_TeamRumble", "Team Rumble", {"TeamRumble"}},
    {"Playlist_50v50", "50v50", {"50v50"}},
    {"Playlist_Respawn_24", "Team Rumble", {"Respawn_24"}},
    {"Playlist_TeamsOf20", "Teams of 20", {"TeamsOf20"}},
    {"Playlist_FoodFight", "Food Fight", {"FoodFight"}},
    {"Playlist_DiscoDomination", "Disco Domination", {"DiscoDomination"}},
    {"Playlist_HordeRush", "Horde Rush", {"HordeRush"}},
    {"Playlist_StormKing", "The Storm King", {"StormKing"}},
    {"Playlist_Fortnitemares_Shadows", "Fortnitemares: Shadows", {"Fortnitemares", "Shadows"}},
    {"Playlist_Daybreak", "Daybreak", {"Daybreak"}},
    {"Playlist_AirRoyale", "Air Royale", {"AirRoyale"}},
    {"Playlist_FloorIsLava", "Floor is Lava", {"FloorIsLava"}},
    {"Playlist_Arsenal", "Arsenal", {"Arsenal"}},
    {"Playlist_OneShot", "One Shot", {"OneShot"}},
    {"Playlist_Low_Solo", "One Shot (Solo)", {"Low_Solo"}},
    {"Playlist_SolidGold", "Solid Gold", {"SolidGold"}},
    {"Playlist_SolidGold_Solo", "Solid Gold (Solo)", {"SolidGold_Solo"}},
    {"Playlist_SolidGold_Duos", "Solid Gold (Duos)", {"SolidGold_Duos"}},
    {"Playlist_SolidGold_Trios", "Solid Gold (Trios)", {"SolidGold_Trios"}},
    {"Playlist_SolidGold_Squads", "Solid Gold (Squads)", {"SolidGold_Squads"}},
    {"Playlist_SolidGold_50s", "Solid Gold 50v50", {"SolidGold_50s"}},
    {"Playlist_Unvaulted", "Unvaulted", {"Unvaulted"}},
    {"Playlist_CloseEncounters", "Close Encounters", {"CloseEncounters"}},
    {"Playlist_SniperShootout", "Sniper Shootout", {"SniperShootout"}},
    {"Playlist_Sniper_Solo", "Sniper Shootout (Solo)", {"Sniper_Solo"}},
    {"Playlist_Sniper_Duos", "Sniper Shootout (Duos)", {"Sniper_Duos"}},
    {"Playlist_Sniper_Squads", "Sniper Shootout (Squads)", {"Sniper_Squads"}},
    {"Playlist_Getaway", "The Getaway", {"Getaway"}},
    {"Playlist_Impostors", "Impostors", {"Impostors"}},
    {"Playlist_Campaign_Stonewood", "Save the World - Stonewood", {"Campaign_Stonewood"}},
    {"Playlist_Campaign_Plankerton", "Save the World - Plankerton", {"Campaign_Plankerton"}},
    {"Playlist_Campaign_CannyValley", "Save the World - Canny Valley", {"Campaign_CannyValley"}},
    {"Playlist_Campaign_TwinePeaks", "Save the World - Twine Peaks", {"Campaign_TwinePeaks", "Campaign_Twine"}},
    {"Playlist_Campaign_StormKing", "Save the World - Mythic Storm King", {"Campaign_StormKing"}},
    {"Playlist_Campaign_Dungeons", "Save the World - Dungeons", {"Campaign_Dungeons", "Dungeons"}},
    {"Playlist_Campaign_Frostnite", "Save the World - Frostnite", {"Campaign_Frostnite", "Frostnite"}},
    {"Playlist_Campaign_Ventures", "Save the World - Ventures", {"Campaign_Ventures", "Ventures"}},
    {"Playlist_Feral_Default", "Ballistic (5v5)", {"Feral", "Ballistic"}},
    {"Playlist_Juno_Odyssey", "LEGO Fortnite Odyssey", {"Juno_Odyssey", "JunoOdyssey", "Juno"}},
    {"Playlist_Juno_BrickLife", "LEGO Fortnite Brick Life", {"BrickLife", "Brick_Life"}},
    {"Playlist_PilgrimQuickplay", "Fortnite Festival - Main Stage", {"PilgrimQuickplay", "Pilgrim"}},
    {"Playlist_FMClubIsland", "Fortnite Festival - Jam Stage", {"FMClubIsland", "FMClub"}},
    {"Playlist_DelMar_Default", "Rocket Racing", {"DelMar"}},
};

std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string TrimCopy(const std::string& s) {
    size_t start = 0;
    size_t end = s.size();
    while (start < end && std::isspace(static_cast<unsigned char>(s[start]))) ++start;
    while (end > start && std::isspace(static_cast<unsigned char>(s[end - 1]))) --end;
    return s.substr(start, end - start);
}

std::string StripDefaultPrefix(std::string s) {
    if (s.rfind("Default__", 0) == 0) s.erase(0, 9);
    return s;
}

std::string NormalizePlaylistId(const std::string& raw) {
    std::string s = TrimCopy(raw);
    const size_t slash = s.find_last_of("/.");
    if (slash != std::string::npos && s.find('/') != std::string::npos) s = s.substr(slash + 1);
    s = StripDefaultPrefix(s);
    if (s.size() > 7 && s.compare(s.size() - 2, 2, "_C") == 0 && s.find("Playlist_") != 0) {
        s.erase(s.size() - 2);
    }
    return s;
}

std::string HumanizePlaylistName(const std::string& id) {
    std::string s = id;
    if (s.rfind("Playlist_", 0) == 0) s.erase(0, 9);
    if (s.rfind("Default__", 0) == 0) s.erase(0, 9);
    std::string out;
    for (size_t i = 0; i < s.size(); ++i) {
        const char c = s[i];
        if (c == '_') {
            out.push_back(' ');
            continue;
        }
        if (i > 0 && std::isupper(static_cast<unsigned char>(c)) &&
            (std::islower(static_cast<unsigned char>(s[i - 1])) ||
             (i + 1 < s.size() && std::islower(static_cast<unsigned char>(s[i + 1]))))) {
            out.push_back(' ');
        }
        out.push_back(c);
    }
    return out.empty() ? id : out;
}

std::string JsonEscape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (unsigned char c : s) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) {
                    out += ' ';
                } else {
                    out.push_back(static_cast<char>(c));
                }
        }
    }
    return out;
}

std::string JsonAssetArray(const std::vector<DiscoveredAsset>& assets, const std::string& kind_filter) {
    std::ostringstream os;
    os << "[";
    bool first = true;
    for (const auto& a : assets) {
        if (!kind_filter.empty() && a.ClassName != kind_filter) continue;
        if (!first) os << ",";
        first = false;
        os << "{\"id\":\"" << JsonEscape(a.Name) << "\",\"className\":\"" << JsonEscape(a.ClassName)
           << "\",\"path\":\"" << JsonEscape(a.Path) << "\"}";
    }
    os << "]";
    return os.str();
}

bool IsIdentifierChar(unsigned char c) {
    return std::isalnum(c) || c == '_';
}

void ExtractIdentifiers(const std::vector<char>& buffer, std::vector<std::string>& out, size_t max_tokens) {
    const size_t n = buffer.size();
    size_t i = 0;
    while (i < n && out.size() < max_tokens) {
        if (!IsIdentifierChar(static_cast<unsigned char>(buffer[i]))) {
            ++i;
            continue;
        }
        const size_t start = i;
        while (i < n && IsIdentifierChar(static_cast<unsigned char>(buffer[i])) && i - start < 128) ++i;
        const size_t len = i - start;
        if (len >= 7 && std::isalpha(static_cast<unsigned char>(buffer[start]))) {
            std::string token(buffer.data() + start, len);
            const bool interesting =
                token.rfind("Playlist_", 0) == 0 || token.rfind("PID_Playset_", 0) == 0 ||
                token.rfind("WID_", 0) == 0 || token.rfind("ZoneTheme", 0) == 0 ||
                token.find("AIBotCustomization") != std::string::npos ||
                token.find("TandemCharacter") != std::string::npos;
            if (interesting) out.push_back(std::move(token));
        }
        if (i == start) ++i;
    }
}

} // namespace

PlaylistRegistry& PlaylistRegistry::Instance() {
    static PlaylistRegistry inst;
    return inst;
}

void PlaylistRegistry::SeedBuiltinCatalogLocked() {
    if (Seeded_) return;
    Seeded_ = true;
    for (const auto& entry : kBuiltinPlaylists) {
        DiscoveredPlaylist p;
        p.Id = entry.Id;
        p.DisplayName = entry.DisplayName;
        p.ClassName = "FortPlaylistAthena";
        p.Path = std::string("/Game/ProjectR/Catalog/") + entry.Id + "." + entry.Id;
        p.Family = FamilyName(ClassifyPlaylistFamily(entry.Id));
        for (int i = 0; i < 4 && entry.Tags[i] != nullptr; ++i) p.Tags.emplace_back(entry.Tags[i]);
        p.FromBuild = false;
        Playlists_.push_back(std::move(p));
    }
}

void PlaylistRegistry::AddPlaylistCandidate(const std::string& raw_name, const std::string& class_name,
                                            const std::string& path, bool from_build,
                                            const std::vector<std::string>& extra_tags) {
    const std::string id = NormalizePlaylistId(raw_name);
    if (id.empty() || id.size() > 200) return;
    // Ignore engine default objects and generic component names.
    if (id == "Playlist" || id.rfind("Default__", 0) == 0) return;
    if (id.find("Playlist_") == std::string::npos && id.rfind("Playlist", 0) != 0) return;

    std::lock_guard<std::mutex> lock(Mutex_);
    SeedBuiltinCatalogLocked();
    const std::string key = LowerCopy(id);
    for (auto& existing : Playlists_) {
        if (LowerCopy(existing.Id) == key) {
            if (from_build) {
                existing.FromBuild = true;
                if (!path.empty()) existing.Path = path;
                if (existing.ClassName.empty() || existing.ClassName == "FortPlaylistAthena") {
                    existing.ClassName = class_name.empty() ? "FortPlaylistAthena" : class_name;
                }
            }
            for (const auto& tag : extra_tags) {
                if (std::find(existing.Tags.begin(), existing.Tags.end(), tag) == existing.Tags.end()) {
                    existing.Tags.push_back(tag);
                }
            }
            return;
        }
    }
    if (Playlists_.size() >= 6000) return;

    DiscoveredPlaylist p;
    p.Id = id;
    p.DisplayName = HumanizePlaylistName(id);
    p.ClassName = class_name.empty() ? "FortPlaylistAthena" : class_name;
    p.Path = path.empty() ? ("/Game/ProjectR/Discovered/" + id + "." + id) : path;
    p.Family = FamilyName(ClassifyPlaylistFamily(id));
    p.FromBuild = from_build;
    p.Tags = extra_tags;
    Playlists_.push_back(std::move(p));
}

void PlaylistRegistry::AddAsset(const DiscoveredAsset& asset, bool /*from_build*/) {
    if (asset.Name.empty() || asset.Name.size() > 240) return;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& existing : Assets_) {
        if (existing.Name == asset.Name && existing.ClassName == asset.ClassName) return;
    }
    if (Assets_.size() >= 30000) return;
    Assets_.push_back(asset);
}

void PlaylistRegistry::Scan(ProjectR::UE::ReflectionResolver& resolver) {
    if (!resolver.IsInitialized() && !resolver.InitializeRuntime()) return;

    size_t weapon_count = 0;
    size_t ai_count = 0;
    size_t tandem_count = 0;
    size_t zone_count = 0;
    size_t playset_count = 0;

    resolver.ForEachObject([&](ProjectR::UE::UObject* obj, const std::string& class_name) {
        const std::string raw_name = resolver.GetObjectName(obj);
        if (raw_name.empty()) return;
        const std::string name = StripDefaultPrefix(raw_name);
        const std::string path = resolver.GetObjectPath(obj);

        // ---- Playlists (UFortPlaylistAthena and subclasses) ----
        if (class_name.find("Playlist") != std::string::npos ||
            name.rfind("Playlist_", 0) == 0) {
            if (name.rfind("Playlist_", 0) == 0) {
                AddPlaylistCandidate(name, class_name, path, true);
            }
        }

        // ---- Playsets (UFortPlaysetItemDefinition) ----
        if (playset_count < 1000 &&
            (class_name.find("PlaysetItemDefinition") != std::string::npos ||
             name.rfind("PID_Playset_", 0) == 0)) {
            DiscoveredAsset a{name, "FortPlaysetItemDefinition", path};
            AddAsset(a, true);
            ++playset_count;
        }

        // ---- Weapons (UFortWeaponItemDefinition) ----
        if (weapon_count < 6000 &&
            (class_name.find("WeaponItemDefinition") != std::string::npos ||
             name.rfind("WID_", 0) == 0)) {
            DiscoveredAsset a{name, "FortWeaponItemDefinition", path};
            AddAsset(a, true);
            ++weapon_count;
        }

        // ---- AI definitions (bosses, henchmen, combat bots, husks) ----
        if (ai_count < 3000 &&
            (class_name.find("AIBotCustomization") != std::string::npos ||
             name.find("AIBotCustomization") != std::string::npos)) {
            DiscoveredAsset a{name, "FortAthenaAIBotCustomizationData", path};
            AddAsset(a, true);
            ++ai_count;
        }

        // ---- Talking NPC / service definitions ----
        if (tandem_count < 2000 &&
            (class_name.find("TandemCharacter") != std::string::npos ||
             name.find("TandemCharacter") != std::string::npos)) {
            DiscoveredAsset a{name, "FortTandemCharacter", path};
            AddAsset(a, true);
            ++tandem_count;
        }

        // ---- Save the World zone themes ----
        if (zone_count < 800 &&
            (class_name.find("ZoneTheme") != std::string::npos || name.rfind("ZoneTheme", 0) == 0 ||
             name.find("ZoneTheme") != std::string::npos)) {
            DiscoveredAsset a{name, "FortZoneTheme", path};
            AddAsset(a, true);
            ++zone_count;
        }
    });
}

void PlaylistRegistry::ScanMountedBuildDirectory(const std::string& directory, int max_files,
                                                 size_t max_bytes_per_file) {
    namespace fs = std::filesystem;
    if (directory.empty()) return;
    std::error_code ec;
    if (!fs::exists(directory, ec) || !fs::is_directory(directory, ec)) return;

    int scanned_files = 0;
    std::vector<std::string> tokens;
    tokens.reserve(4096);

    fs::recursive_directory_iterator it(directory, fs::directory_options::skip_permission_denied, ec);
    const fs::recursive_directory_iterator end;
    for (; !ec && it != end && scanned_files < max_files; it.increment(ec)) {
        const fs::directory_entry& entry = *it;
        if (!entry.is_regular_file(ec)) continue;
        std::string ext = LowerCopy(entry.path().extension().string());
        if (ext != ".pak" && ext != ".utoc" && ext != ".ucas" && ext != ".ini" && ext != ".json" &&
            ext != ".manifest") {
            continue;
        }
        std::ifstream file(entry.path(), std::ios::binary);
        if (!file) continue;
        ++scanned_files;

        file.seekg(0, std::ios::end);
        const std::streamoff file_size = file.tellg();
        file.seekg(0, std::ios::beg);
        if (file_size <= 0) continue;

        std::vector<char> buffer;
        const size_t to_read = static_cast<size_t>(
            std::min<std::streamoff>(file_size, static_cast<std::streamoff>(max_bytes_per_file)));
        buffer.resize(to_read);
        file.read(buffer.data(), static_cast<std::streamsize>(to_read));
        ExtractIdentifiers(buffer, tokens, 20000);

        // Mounted pak/utoc indices live at the tail of the file; scan the tail too.
        if (file_size > static_cast<std::streamoff>(to_read) && to_read >= 4096) {
            const size_t tail_size = to_read / 2;
            file.clear();
            file.seekg(static_cast<std::streamoff>(file_size) - static_cast<std::streamoff>(tail_size),
                       std::ios::beg);
            buffer.assign(tail_size, 0);
            file.read(buffer.data(), static_cast<std::streamsize>(tail_size));
            ExtractIdentifiers(buffer, tokens, 40000);
        }
    }

    std::unordered_set<std::string> seen;
    for (const std::string& token : tokens) {
        if (!seen.insert(token).second) continue;
        const std::string path = directory + "/" + token;
        if (token.rfind("Playlist_", 0) == 0) {
            AddPlaylistCandidate(token, "FortPlaylistAthena", path, true);
        } else if (token.rfind("PID_Playset_", 0) == 0) {
            AddAsset({token, "FortPlaysetItemDefinition", path}, true);
        } else if (token.rfind("WID_", 0) == 0) {
            AddAsset({token, "FortWeaponItemDefinition", path}, true);
        } else if (token.find("AIBotCustomization") != std::string::npos) {
            AddAsset({token, "FortAthenaAIBotCustomizationData", path}, true);
        } else if (token.find("TandemCharacter") != std::string::npos) {
            AddAsset({token, "FortTandemCharacter", path}, true);
        } else if (token.rfind("ZoneTheme", 0) == 0) {
            AddAsset({token, "FortZoneTheme", path}, true);
        }
    }
    (void)max_files;
}

void PlaylistRegistry::ScanConfiguredBuildDirectory() {
    char dir[1024]{};
    const DWORD len = GetEnvironmentVariableA("PROJECTR_FORTNITE_DIR", dir, static_cast<DWORD>(sizeof(dir)));
    if (len > 0 && len < static_cast<DWORD>(sizeof(dir))) {
        ScanMountedBuildDirectory(dir);
    }
}

void PlaylistRegistry::ApplyVersionPack(const VersionPackInfo& pack) {
    if (!pack.Loaded) return;
    const std::string version = pack.Version.empty() ? "unknown" : pack.Version;
    std::vector<std::string> ids = pack.Playlists;
    if (!pack.DefaultPlaylist.empty() &&
        std::find(ids.begin(), ids.end(), pack.DefaultPlaylist) == ids.end()) {
        ids.insert(ids.begin(), pack.DefaultPlaylist);
    }
    for (const auto& id : ids) {
        const std::string path = "/Game/ProjectR/VersionPacks/" + version + "/" + id + "." + id;
        AddPlaylistCandidate(id, "FortPlaylistAthena", path, false, {"pack:" + version});
    }
}

const std::vector<DiscoveredPlaylist>& PlaylistRegistry::Playlists() const {
    return Playlists_;
}

const DiscoveredPlaylist* PlaylistRegistry::Find(const std::string& id) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    const std::string key = LowerCopy(StripDefaultPrefix(id));
    for (const auto& p : Playlists_) {
        if (LowerCopy(p.Id) == key) return &p;
    }
    return nullptr;
}

const std::vector<DiscoveredAsset>& PlaylistRegistry::Assets() const {
    return Assets_;
}

std::vector<std::string> PlaylistRegistry::AssetsByKind(const std::string& kind) const {
    std::vector<std::string> out;
    std::lock_guard<std::mutex> lock(Mutex_);
    for (const auto& a : Assets_) {
        if (a.ClassName == kind) out.push_back(a.Name);
    }
    return out;
}

std::vector<std::string> PlaylistRegistry::PlaylistTagsFor(const std::string& id) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    const std::string key = LowerCopy(StripDefaultPrefix(id));
    for (const auto& p : Playlists_) {
        if (LowerCopy(p.Id) == key) return p.Tags;
    }
    return {};
}

size_t PlaylistRegistry::PlaylistCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Playlists_.size();
}

size_t PlaylistRegistry::AssetCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Assets_.size();
}

size_t PlaylistRegistry::BuildPlaylistCount() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    size_t n = 0;
    for (const auto& p : Playlists_) {
        if (p.FromBuild) ++n;
    }
    return n;
}

bool PlaylistRegistry::HasBuildAssets() const {
    return BuildPlaylistCount() > 0 || AssetCount() > 0;
}

std::string PlaylistRegistry::BuildDiscoveryJson(const std::string& build_version) const {
    std::lock_guard<std::mutex> lock(Mutex_);
    bool has_build_assets = !Assets_.empty();
    for (const auto& p : Playlists_) {
        if (p.FromBuild) has_build_assets = true;
    }
    std::ostringstream os;
    os << "{";
    os << "\"buildVersion\":\"" << JsonEscape(build_version) << "\",";
    os << "\"scannedAt\":\"" << (has_build_assets ? "live" : "catalog") << "\",";
    os << "\"source\":\"project-r-gameserver\",";
    os << "\"playlists\":[";
    bool first = true;
    for (const auto& p : Playlists_) {
        if (!p.FromBuild) continue;
        if (!first) os << ",";
        first = false;
        os << "{\"id\":\"" << JsonEscape(p.Id) << "\",\"className\":\"" << JsonEscape(p.ClassName)
           << "\",\"path\":\"" << JsonEscape(p.Path) << "\",\"displayName\":\"" << JsonEscape(p.DisplayName)
           << "\"}";
    }
    os << "],";
    os << "\"playsets\":" << JsonAssetArray(Assets_, "FortPlaysetItemDefinition") << ",";
    os << "\"weapons\":" << JsonAssetArray(Assets_, "FortWeaponItemDefinition") << ",";
    os << "\"aiDefinitions\":" << JsonAssetArray(Assets_, "FortAthenaAIBotCustomizationData") << ",";
    os << "\"tandemNpcs\":" << JsonAssetArray(Assets_, "FortTandemCharacter") << ",";
    os << "\"zoneThemes\":" << JsonAssetArray(Assets_, "FortZoneTheme") << ",";
    os << "\"aiClasses\":[],";
    os << "\"hooks\":[\"ProcessEvent\",\"GObjects\",\"GNames\",\"UField\",\"FField\",\"K2_GiveItemToPlayer\","
          "\"ServerAttemptInteract\",\"ServerCraftSchematic\",\"ServerSelfRevive\",\"ServerSendPing\","
          "\"UIpNetDriver::TickFlush\",\"ServerAcknowledgePossession\",\"HandleStartingNewPlayer\","
          "\"UWorld::NotifyControlMessage\"]";
    os << ",\"versionPack\":" << VersionPackStore::Instance().CurrentJson();
    os << "}";
    return os.str();
}

bool PlaylistRegistry::PushDiscoveryToBackend(const std::string& build_version, int port) const {
    const std::string body = BuildDiscoveryJson(build_version);
    if (body.size() < 64) return false;
    HINTERNET session = WinHttpOpen(L"ProjectR-GameServer-Reflection/31.40", WINHTTP_ACCESS_TYPE_NO_PROXY,
                                    WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) return false;
    HINTERNET connect = WinHttpConnect(session, L"127.0.0.1", static_cast<uint16_t>(port), 0);
    if (!connect) {
        WinHttpCloseHandle(session);
        return false;
    }
    HINTERNET request = WinHttpOpenRequest(connect, L"POST", L"/api/projectr/registry/discovered", nullptr,
                                           WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, 0);
    if (!request) {
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        return false;
    }
    const wchar_t* headers = L"Content-Type: application/json\r\n";
    BOOL sent = WinHttpSendRequest(request, headers, static_cast<DWORD>(-1L), const_cast<char*>(body.data()),
                                   static_cast<DWORD>(body.size()), static_cast<DWORD>(body.size()), 0);
    BOOL ok = FALSE;
    if (sent) ok = WinHttpReceiveResponse(request, nullptr);
    WinHttpCloseHandle(request);
    WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return ok == TRUE;
}

void PlaylistRegistry::Clear() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Playlists_.clear();
    Assets_.clear();
    Seeded_ = false;
}

} // namespace ProjectR::Server
