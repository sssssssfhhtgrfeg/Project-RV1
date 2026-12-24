#pragma once

// C++ mirror of the backend CosmeticLockTable. Online multiplayer enforces
// outfit-exclusive cosmetics; the offline sandbox can disable enforcement with
// PROJECTR_DISABLE_COSMETIC_LOCKS=1.

#include <cctype>
#include <cstdlib>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ProjectR::Cosmetics {

class CosmeticLockPolicy {
public:
    bool enforce = true;
    std::unordered_map<std::string, std::unordered_set<std::string>> locks;

    static std::string StripPrefix(const std::string& template_id) {
        const size_t pos = template_id.find(':');
        std::string value = pos == std::string::npos ? template_id : template_id.substr(pos + 1);
        return value;
    }

    static std::string Normalize(const std::string& template_id) {
        std::string out = StripPrefix(template_id);
        for (char& c : out) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        return out;
    }

    void AddRule(const std::string& cosmetic, const std::vector<std::string>& outfits) {
        auto& owners = locks[Normalize(cosmetic)];
        for (const auto& outfit : outfits) owners.insert(Normalize(outfit));
    }

    static CosmeticLockPolicy Default() {
        CosmeticLockPolicy p;
        p.AddRule("EID_TacticalCyclone", {"CID_842_Athena_Commando_M_HightowerSquash"});
        p.AddRule("Pickaxe_ID_461_HightowerSquash", {
            "CID_842_Athena_Commando_M_HightowerSquash",
            "CID_843_Athena_Commando_M_HightowerTapas",
        });
        p.AddRule("Glider_ID_231_HightowerSquash", {
            "CID_842_Athena_Commando_M_HightowerSquash",
            "CID_843_Athena_Commando_M_HightowerTapas",
        });
        p.AddRule("BID_604_HightowerSquashCape", {"CID_842_Athena_Commando_M_HightowerSquash"});
        p.AddRule("EID_WolverineClaws", {"CID_408_Athena_Commando_M_Wolverine"});
        p.AddRule("Pickaxe_ID_WolverineClaws", {"CID_408_Athena_Commando_M_Wolverine"});
        p.AddRule("Glider_ID_ThorMjolnir", {"CID_407_Athena_Commando_M_Thor"});
        p.AddRule("Pickaxe_ID_Mjolnir", {"CID_407_Athena_Commando_M_Thor"});
        p.AddRule("BID_SupermanCape", {"CID_Superman"});
        p.AddRule("BID_MandalorianJetpack", {"CID_Mandalorian"});
        p.AddRule("BID_KyloRenCape", {"CID_KyloRen"});
        const char* disabled = std::getenv("PROJECTR_DISABLE_COSMETIC_LOCKS");
        if (disabled && std::string(disabled) == "1") p.enforce = false;
        return p;
    }

    bool IsAllowed(const std::string& cosmetic_template_id,
                   const std::string& equipped_outfit_id) const {
        if (!enforce || cosmetic_template_id.empty()) return true;
        const auto it = locks.find(Normalize(cosmetic_template_id));
        if (it == locks.end()) return true;
        return it->second.count(Normalize(equipped_outfit_id)) > 0;
    }
};

} // namespace ProjectR::Cosmetics
