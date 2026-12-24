#pragma once

// Canonical final-update era table for ProjectR_GS.
//
// Mirrors `project-r-backend/src/timeline/eras.rs`:
//   OT1..OT11 -> Cert-CL-3532353 -> Ch1S1 (v1.10) .. Ch7MS1 (v43.11)
//   -> InfiniteS1 (v44.10) -> FutureEra(major, minor) for v45.00+.
//
// Future client builds are parsed dynamically from
// `++Fortnite+Release-{major}.{minor}-CL-{cl}` without any code change.

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace ProjectR::Server::Eras {

enum class EraKind {
    PreCert,
    Cert,
    Seasonal,
    Infinite,
    Future,
};

struct EraVersionEntry {
    std::string Id;
    std::string Label;
    std::string FinalBuild;
    uint32_t Major = 0;
    uint32_t Minor = 0;
    uint32_t Chapter = 0;
    uint32_t Season = 0;
    uint64_t Changelist = 0;
    EraKind Kind = EraKind::PreCert;
    bool Dynamic = false;

    uint32_t VersionKey() const {
        return Major * 1000u + Minor;
    }

    bool AllowsVersion(uint32_t major, uint32_t minor) const {
        return (major * 1000u + minor) <= VersionKey();
    }

    bool IsFuture() const { return Kind == EraKind::Future; }
    bool IsPreCert() const { return Kind == EraKind::PreCert || Kind == EraKind::Cert; }

    std::optional<std::pair<uint32_t, uint32_t>> FuturePair() const {
        if (Kind == EraKind::Future) {
            return std::make_pair(Major, Minor);
        }
        return std::nullopt;
    }
};

struct ParsedClientBuild {
    uint32_t Major = 0;
    uint32_t Minor = 0;
    uint64_t Changelist = 0;
    bool Cert = false;
    bool OnlineTest = false;

    uint32_t VersionKey() const { return Major * 1000u + Minor; }
};

class EraVersionTable {
public:
    static const EraVersionTable& Canonical() {
        static const EraVersionTable table = BuildCanonical();
        return table;
    }

    const std::vector<EraVersionEntry>& Entries() const { return Entries_; }

    static std::string NormalizeId(std::string_view raw) {
        std::string out;
        for (unsigned char c : raw) {
            if (std::isalnum(c) != 0) {
                out.push_back(static_cast<char>(std::tolower(c)));
            }
        }
        return out;
    }

    std::optional<EraVersionEntry> Lookup(std::string_view id) const {
        const std::string wanted = NormalizeId(id);
        if (wanted.empty()) {
            return std::nullopt;
        }
        for (const auto& entry : Entries_) {
            if (NormalizeId(entry.Id) == wanted) {
                return entry;
            }
        }
        if (wanted == "ch1s10") {
            for (const auto& entry : Entries_) {
                if (entry.Id == "Ch1SX") {
                    return entry;
                }
            }
        }
        std::string lower;
        for (unsigned char c : id) {
            lower.push_back(static_cast<char>(std::tolower(c)));
        }
        for (const auto& entry : Entries_) {
            std::string build = entry.FinalBuild;
            std::string wantedBuild = lower;
            std::transform(build.begin(), build.end(), build.begin(), [](unsigned char c) {
                return static_cast<char>(std::tolower(c));
            });
            auto stripV = [](std::string s) {
                if (!s.empty() && s.front() == 'v') {
                    s.erase(s.begin());
                }
                return s;
            };
            if (build == wantedBuild || stripV(build) == stripV(wantedBuild)) {
                return entry;
            }
        }
        return std::nullopt;
    }

    static std::optional<ParsedClientBuild> ParseClientBuild(std::string_view raw) {
        std::string lower;
        lower.reserve(raw.size());
        for (unsigned char c : raw) {
            lower.push_back(static_cast<char>(std::tolower(c)));
        }
        ParsedClientBuild parsed;
        // Changelist `CL-<digits>`.
        for (size_t i = 0; i + 3 <= lower.size(); ++i) {
            if (lower[i] == 'c' && lower[i + 1] == 'l' && lower[i + 2] == '-') {
                size_t j = i + 3;
                while (j < lower.size() && std::isdigit(static_cast<unsigned char>(lower[j])) != 0) {
                    ++j;
                }
                if (j > i + 3) {
                    try {
                        parsed.Changelist = std::stoull(lower.substr(i + 3, j - (i + 3)));
                    } catch (...) {
                        parsed.Changelist = 0;
                    }
                    break;
                }
            }
        }
        const bool hasCert = lower.find("cert") != std::string::npos;
        const bool hasReleaseCert = lower.find("release-cert") != std::string::npos;
        if (hasCert || hasReleaseCert) {
            parsed.Cert = true;
            parsed.Major = 1;
            parsed.Minor = 0;
            return parsed;
        }
        // Online Tests `OT<digits>`.
        for (size_t i = 0; i + 2 < lower.size(); ++i) {
            if (lower[i] == 'o' && lower[i + 1] == 't' &&
                std::isdigit(static_cast<unsigned char>(lower[i + 2])) != 0) {
                const bool boundary = i == 0 ||
                    !std::isalnum(static_cast<unsigned char>(lower[i - 1])) ||
                    lower[i - 1] == '-' || lower[i - 1] == '_' || lower[i - 1] == '.' ||
                    lower[i - 1] == '+';
                if (boundary) {
                    size_t j = i + 2;
                    while (j < lower.size() &&
                           std::isdigit(static_cast<unsigned char>(lower[j])) != 0) {
                        ++j;
                    }
                    try {
                        const uint32_t ot = static_cast<uint32_t>(
                            std::stoul(lower.substr(i + 2, j - (i + 2))));
                        if (ot > 0) {
                            parsed.OnlineTest = true;
                            parsed.Major = 0;
                            parsed.Minor = ot;
                            return parsed;
                        }
                    } catch (...) {
                    }
                }
            }
        }
        // Numeric major.minor, preferring the segment after `release-`.
        std::vector<std::string> candidates;
        const auto releasePos = lower.find("release-");
        if (releasePos != std::string::npos) {
            candidates.push_back(lower.substr(releasePos + 8));
        }
        candidates.push_back(lower);
        for (const auto& candidate : candidates) {
            for (size_t i = 0; i < candidate.size(); ++i) {
                if (std::isdigit(static_cast<unsigned char>(candidate[i])) == 0) {
                    continue;
                }
                const bool boundary = i == 0 ||
                    !std::isalnum(static_cast<unsigned char>(candidate[i - 1])) ||
                    candidate[i - 1] == 'v' || candidate[i - 1] == '-' ||
                    candidate[i - 1] == '_' || candidate[i - 1] == '+' ||
                    candidate[i - 1] == '/' || candidate[i - 1] == ' ';
                if (!boundary) {
                    continue;
                }
                size_t j = i;
                while (j < candidate.size() &&
                       std::isdigit(static_cast<unsigned char>(candidate[j])) != 0) {
                    ++j;
                }
                if (j >= candidate.size() || candidate[j] != '.') {
                    continue;
                }
                const size_t minorStart = j + 1;
                size_t k = minorStart;
                while (k < candidate.size() &&
                       std::isdigit(static_cast<unsigned char>(candidate[k])) != 0) {
                    ++k;
                }
                if (k == minorStart) {
                    continue;
                }
                try {
                    parsed.Major = static_cast<uint32_t>(
                        std::stoul(candidate.substr(i, j - i)));
                    parsed.Minor = static_cast<uint32_t>(
                        std::stoul(candidate.substr(minorStart, k - minorStart)));
                    return parsed;
                } catch (...) {
                    return std::nullopt;
                }
            }
        }
        return std::nullopt;
    }

    static EraVersionEntry FutureEra(uint32_t major, uint32_t minor) {
        EraVersionEntry entry;
        entry.Id = "FutureEra(" + std::to_string(major) + ", " + std::to_string(minor) + ")";
        char label[64];
        std::snprintf(label, sizeof(label), "Future Era %u.%02u", major, minor);
        entry.Label = label;
        char build[32];
        std::snprintf(build, sizeof(build), "v%u.%02u", major, minor);
        entry.FinalBuild = build;
        entry.Major = major;
        entry.Minor = minor;
        entry.Chapter = 8u + (major > 45u ? major - 45u : 0u);
        entry.Season = 2u + (major > 45u ? major - 45u : 0u);
        entry.Kind = EraKind::Future;
        entry.Dynamic = true;
        return entry;
    }

    std::optional<EraVersionEntry> Resolve(std::string_view raw) const {
        if (auto byId = Lookup(raw)) {
            return byId;
        }
        const auto parsed = ParseClientBuild(raw);
        if (!parsed) {
            return std::nullopt;
        }
        if (parsed->Cert) {
            return Lookup("Cert");
        }
        if (parsed->OnlineTest) {
            return Lookup("OT" + std::to_string(parsed->Minor));
        }
        if (parsed->Major >= 45) {
            return FutureEra(parsed->Major, parsed->Minor);
        }
        if (parsed->Major == 44) {
            auto infinite = Lookup("InfiniteS1");
            if (!infinite) {
                return std::nullopt;
            }
            if (parsed->VersionKey() > infinite->VersionKey()) {
                char build[32];
                std::snprintf(build, sizeof(build), "v%u.%02u", parsed->Major, parsed->Minor);
                infinite->FinalBuild = build;
                infinite->Major = parsed->Major;
                infinite->Minor = parsed->Minor;
            }
            return infinite;
        }
        for (const auto& entry : Entries_) {
            if (entry.Kind == EraKind::Future || entry.Kind == EraKind::Infinite) {
                continue;
            }
            if (entry.VersionKey() >= parsed->VersionKey()) {
                return entry;
            }
        }
        return std::nullopt;
    }

    std::optional<EraVersionEntry> ResolveUserAgent(std::string_view userAgent) const {
        return Resolve(userAgent);
    }

    EraVersionEntry BucketForVersion(uint32_t major, uint32_t minor) const {
        if (major >= 45) {
            return FutureEra(major, minor);
        }
        const uint32_t key = major * 1000u + minor;
        if (major == 44) {
            auto infinite = Lookup("InfiniteS1").value();
            if (key > infinite.VersionKey()) {
                char build[32];
                std::snprintf(build, sizeof(build), "v%u.%02u", major, minor);
                infinite.FinalBuild = build;
                infinite.Major = major;
                infinite.Minor = minor;
            }
            return infinite;
        }
        for (const auto& entry : Entries_) {
            if (entry.Kind == EraKind::Future || entry.Kind == EraKind::Infinite) {
                continue;
            }
            if (entry.VersionKey() >= key) {
                return entry;
            }
        }
        return Lookup("Ch7MS1").value();
    }

    std::optional<EraVersionEntry> BucketForVersionString(std::string_view raw) const {
        const auto parsed = ParseClientBuild(raw);
        if (!parsed) {
            return std::nullopt;
        }
        if (parsed->Cert) {
            return Lookup("Cert");
        }
        if (parsed->OnlineTest) {
            return Lookup("OT" + std::to_string(parsed->Minor));
        }
        return BucketForVersion(parsed->Major, parsed->Minor);
    }

    EraVersionEntry OnlineEraForIndex(std::string_view startEra, uint64_t index) const {
        std::vector<const EraVersionEntry*> seasons;
        for (const auto& entry : Entries_) {
            if (entry.Kind == EraKind::Seasonal || entry.Kind == EraKind::Infinite) {
                seasons.push_back(&entry);
            }
        }
        const auto start = Lookup(startEra);
        size_t startPos = 0;
        if (start) {
            for (size_t i = 0; i < seasons.size(); ++i) {
                if (seasons[i]->Id == start->Id) {
                    startPos = i;
                    break;
                }
            }
        }
        const uint64_t idx = static_cast<uint64_t>(startPos) + index;
        if (idx < seasons.size()) {
            return *seasons[static_cast<size_t>(idx)];
        }
        const auto infinite = Lookup("InfiniteS1").value();
        const uint32_t overflow = static_cast<uint32_t>(idx - seasons.size()) + 1u;
        return FutureEra(infinite.Major + overflow, 0);
    }

private:
    std::vector<EraVersionEntry> Entries_;

    static EraVersionEntry MakeEntry(std::string id, std::string label, EraKind kind,
                                     uint32_t chapter, uint32_t season, uint32_t major,
                                     uint32_t minor, std::string finalBuild,
                                     uint64_t cl = 0) {
        EraVersionEntry e;
        e.Id = std::move(id);
        e.Label = std::move(label);
        e.Kind = kind;
        e.Chapter = chapter;
        e.Season = season;
        e.Major = major;
        e.Minor = minor;
        e.FinalBuild = std::move(finalBuild);
        e.Changelist = cl;
        return e;
    }

    static EraVersionEntry Season(uint32_t chapter, uint32_t season,
                                  const char* id, uint32_t major, uint32_t minor) {
        char build[32];
        std::snprintf(build, sizeof(build), "v%u.%02u", major, minor);
        std::string finalBuild = build;
        if (major == 2 && minor == 5) finalBuild = "v2.5.0";
        if (major == 3 && minor == 6) finalBuild = "v3.6";
        if (major == 4 && minor == 5) finalBuild = "v4.5";
        return MakeEntry(id, "Chapter " + std::to_string(chapter) + " Season " +
                         std::to_string(season), EraKind::Seasonal, chapter, season,
                         major, minor, finalBuild);
    }

    static EraVersionTable BuildCanonical() {
        EraVersionTable table;
        for (uint32_t ot = 1; ot <= 11; ++ot) {
            table.Entries_.push_back(MakeEntry(
                "OT" + std::to_string(ot), "Online Test " + std::to_string(ot),
                EraKind::PreCert, 0, 0, 0, ot, "OT" + std::to_string(ot)));
        }
        table.Entries_.push_back(MakeEntry(
            "Cert", "Cert (July 2017 Launch)", EraKind::Cert, 1, 0, 1, 0,
            "Cert-CL-3532353", 3532353ULL));
        table.Entries_.push_back(Season(1, 1, "Ch1S1", 1, 10));
        table.Entries_.push_back(Season(1, 2, "Ch1S2", 2, 5));
        table.Entries_.push_back(Season(1, 3, "Ch1S3", 3, 6));
        table.Entries_.push_back(Season(1, 4, "Ch1S4", 4, 5));
        table.Entries_.push_back(Season(1, 5, "Ch1S5", 5, 41));
        table.Entries_.push_back(Season(1, 6, "Ch1S6", 6, 31));
        table.Entries_.push_back(Season(1, 7, "Ch1S7", 7, 40));
        table.Entries_.push_back(Season(1, 8, "Ch1S8", 8, 51));
        table.Entries_.push_back(Season(1, 9, "Ch1S9", 9, 41));
        table.Entries_.push_back(Season(1, 10, "Ch1SX", 10, 40));
        table.Entries_.push_back(Season(2, 1, "Ch2S1", 11, 50));
        table.Entries_.push_back(Season(2, 2, "Ch2S2", 12, 61));
        table.Entries_.push_back(Season(2, 3, "Ch2S3", 13, 40));
        table.Entries_.push_back(Season(2, 4, "Ch2S4", 14, 60));
        table.Entries_.push_back(Season(2, 5, "Ch2S5", 15, 50));
        table.Entries_.push_back(Season(2, 6, "Ch2S6", 16, 50));
        table.Entries_.push_back(Season(2, 7, "Ch2S7", 17, 50));
        table.Entries_.push_back(Season(2, 8, "Ch2S8", 18, 40));
        table.Entries_.push_back(Season(3, 1, "Ch3S1", 19, 40));
        table.Entries_.push_back(Season(3, 2, "Ch3S2", 20, 40));
        table.Entries_.push_back(Season(3, 3, "Ch3S3", 21, 51));
        table.Entries_.push_back(Season(3, 4, "Ch3S4", 22, 40));
        table.Entries_.push_back(Season(4, 1, "Ch4S1", 23, 50));
        table.Entries_.push_back(Season(4, 2, "Ch4S2", 24, 40));
        table.Entries_.push_back(Season(4, 3, "Ch4S3", 25, 30));
        table.Entries_.push_back(Season(4, 4, "Ch4S4", 26, 30));
        table.Entries_.push_back(Season(4, 5, "Ch4SOG", 27, 11));
        table.Entries_.push_back(Season(5, 1, "Ch5S1", 28, 30));
        table.Entries_.push_back(Season(5, 2, "Ch5S2", 29, 40));
        table.Entries_.push_back(Season(5, 3, "Ch5S3", 30, 40));
        table.Entries_.push_back(Season(5, 4, "Ch5S4", 31, 40));
        table.Entries_.push_back(Season(5, 5, "Ch5Remix", 32, 11));
        table.Entries_.push_back(Season(6, 1, "Ch6S1", 33, 30));
        table.Entries_.push_back(Season(6, 2, "Ch6S2", 34, 40));
        table.Entries_.push_back(Season(6, 3, "Ch6MS1", 35, 20));
        table.Entries_.push_back(Season(6, 4, "Ch6S3", 36, 30));
        table.Entries_.push_back(Season(6, 5, "Ch6S4", 37, 50));
        table.Entries_.push_back(Season(6, 6, "Ch6MS2", 38, 11));
        table.Entries_.push_back(Season(7, 1, "Ch7S1", 39, 51));
        table.Entries_.push_back(Season(7, 2, "Ch7S2", 40, 41));
        table.Entries_.push_back(Season(7, 3, "Ch7S3", 41, 30));
        table.Entries_.push_back(Season(7, 4, "Ch7S4", 42, 40));
        table.Entries_.push_back(Season(7, 5, "Ch7MS1", 43, 11));
        table.Entries_.push_back(MakeEntry(
            "InfiniteS1", "Fortnite Infinite Season 1", EraKind::Infinite,
            8, 1, 44, 10, "v44.10"));
        table.Entries_.push_back(FutureEra(45, 0));
        return table;
    }
};

inline const EraVersionTable& CanonicalTable() {
    return EraVersionTable::Canonical();
}

inline std::optional<EraVersionEntry> ResolveEra(std::string_view raw) {
    return EraVersionTable::Canonical().Resolve(raw);
}

} // namespace ProjectR::Server::Eras
