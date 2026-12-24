#include "version_pack.h"

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#endif

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace ProjectR::Server {

namespace {

// Reads an environment variable without the CRT "unsafe" getenv warning.
std::string EnvVar(const char* name) {
#ifdef _WIN32
    char buffer[1024]{};
    const DWORD length = GetEnvironmentVariableA(name, buffer, static_cast<DWORD>(sizeof(buffer)));
    if (length == 0) return std::string();
    if (length < static_cast<DWORD>(sizeof(buffer))) return std::string(buffer, length);
    std::string big(length, '\0');
    const DWORD got = GetEnvironmentVariableA(name, big.data(), length);
    if (got == 0 || got >= length) return std::string();
    big.resize(got);
    return big;
#else
    const char* value = std::getenv(name);
    return value ? std::string(value) : std::string();
#endif
}

std::string Trim(std::string s) {
    size_t start = 0;
    while (start < s.size() && std::isspace(static_cast<unsigned char>(s[start]))) ++start;
    size_t end = s.size();
    while (end > start && std::isspace(static_cast<unsigned char>(s[end - 1]))) --end;
    return s.substr(start, end - start);
}

std::string LowerCopy(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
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

// ---------------------------------------------------------------------------
// Small JSON reader (objects, arrays, strings, numbers, booleans, null).
// Enough for version pack files; depth and type checks reject bad input.
// ---------------------------------------------------------------------------

struct JsonValue {
    enum class Kind { Null, Bool, Number, String, Array, Object };
    Kind Type = Kind::Null;
    bool Bool = false;
    double Number = 0.0;
    std::string Text;
    std::vector<JsonValue> Items;
    std::vector<std::pair<std::string, JsonValue>> Fields;

    const JsonValue* Find(const std::string& key) const {
        if (Type != Kind::Object) return nullptr;
        for (const auto& field : Fields) {
            if (field.first == key) return &field.second;
        }
        return nullptr;
    }
};

class JsonReader {
public:
    explicit JsonReader(const std::string& text) : s_(text) {}

    bool Parse(JsonValue& out) {
        Skip();
        if (!Value(out, 0)) return false;
        Skip();
        return pos_ == s_.size();
    }

private:
    const std::string& s_;
    size_t pos_ = 0;

    void Skip() {
        while (pos_ < s_.size() &&
               (s_[pos_] == ' ' || s_[pos_] == '\t' || s_[pos_] == '\n' || s_[pos_] == '\r')) {
            ++pos_;
        }
    }

    bool Literal(const char* lit) {
        const size_t n = std::char_traits<char>::length(lit);
        if (s_.compare(pos_, n, lit) != 0) return false;
        pos_ += n;
        return true;
    }

    static void AppendUtf8(std::string& out, unsigned int cp) {
        if (cp <= 0x7F) {
            out.push_back(static_cast<char>(cp));
        } else if (cp <= 0x7FF) {
            out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        } else {
            out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
    }

    bool String(std::string& out) {
        if (pos_ >= s_.size() || s_[pos_] != '"') return false;
        ++pos_;
        out.clear();
        while (pos_ < s_.size()) {
            const char c = s_[pos_++];
            if (c == '"') return true;
            if (c != '\\') {
                out.push_back(c);
                continue;
            }
            if (pos_ >= s_.size()) return false;
            const char esc = s_[pos_++];
            switch (esc) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case '/': out.push_back('/'); break;
                case 'b': out.push_back('\b'); break;
                case 'f': out.push_back('\f'); break;
                case 'n': out.push_back('\n'); break;
                case 'r': out.push_back('\r'); break;
                case 't': out.push_back('\t'); break;
                case 'u': {
                    if (pos_ + 4 > s_.size()) return false;
                    unsigned int cp = 0;
                    for (int i = 0; i < 4; ++i) {
                        const char h = s_[pos_++];
                        cp <<= 4;
                        if (h >= '0' && h <= '9') cp |= static_cast<unsigned int>(h - '0');
                        else if (h >= 'a' && h <= 'f') cp |= static_cast<unsigned int>(h - 'a' + 10);
                        else if (h >= 'A' && h <= 'F') cp |= static_cast<unsigned int>(h - 'A' + 10);
                        else return false;
                    }
                    AppendUtf8(out, cp);
                    break;
                }
                default: return false;
            }
        }
        return false;
    }

    bool Number(JsonValue& out) {
        const size_t start = pos_;
        if (pos_ < s_.size() && (s_[pos_] == '-' || s_[pos_] == '+')) ++pos_;
        while (pos_ < s_.size()) {
            const char c = s_[pos_];
            if ((c >= '0' && c <= '9') || c == '.' || c == 'e' || c == 'E' || c == '-' || c == '+') {
                ++pos_;
            } else {
                break;
            }
        }
        if (pos_ == start) return false;
        out.Type = JsonValue::Kind::Number;
        out.Number = std::strtod(s_.substr(start, pos_ - start).c_str(), nullptr);
        return true;
    }

    bool Value(JsonValue& out, int depth) {
        if (depth > 32) return false;
        Skip();
        if (pos_ >= s_.size()) return false;
        const char c = s_[pos_];
        if (c == '{') {
            ++pos_;
            out.Type = JsonValue::Kind::Object;
            Skip();
            if (pos_ < s_.size() && s_[pos_] == '}') {
                ++pos_;
                return true;
            }
            while (true) {
                Skip();
                std::string key;
                if (!String(key)) return false;
                Skip();
                if (pos_ >= s_.size() || s_[pos_] != ':') return false;
                ++pos_;
                JsonValue value;
                if (!Value(value, depth + 1)) return false;
                out.Fields.emplace_back(std::move(key), std::move(value));
                Skip();
                if (pos_ >= s_.size()) return false;
                if (s_[pos_] == ',') {
                    ++pos_;
                    continue;
                }
                if (s_[pos_] == '}') {
                    ++pos_;
                    return true;
                }
                return false;
            }
        }
        if (c == '[') {
            ++pos_;
            out.Type = JsonValue::Kind::Array;
            Skip();
            if (pos_ < s_.size() && s_[pos_] == ']') {
                ++pos_;
                return true;
            }
            while (true) {
                JsonValue value;
                if (!Value(value, depth + 1)) return false;
                out.Items.push_back(std::move(value));
                Skip();
                if (pos_ >= s_.size()) return false;
                if (s_[pos_] == ',') {
                    ++pos_;
                    continue;
                }
                if (s_[pos_] == ']') {
                    ++pos_;
                    return true;
                }
                return false;
            }
        }
        if (c == '"') {
            out.Type = JsonValue::Kind::String;
            return String(out.Text);
        }
        if (Literal("true")) {
            out.Type = JsonValue::Kind::Bool;
            out.Bool = true;
            return true;
        }
        if (Literal("false")) {
            out.Type = JsonValue::Kind::Bool;
            out.Bool = false;
            return true;
        }
        if (Literal("null")) {
            out.Type = JsonValue::Kind::Null;
            return true;
        }
        return Number(out);
    }
};

std::string ReadFile(const std::filesystem::path& path) {
    std::ifstream in(path, std::ios::binary);
    if (!in) return "";
    std::ostringstream ss;
    ss << in.rdbuf();
    return ss.str();
}

std::vector<std::filesystem::path> PackDirectories(const std::string& base_dir) {
    std::vector<std::filesystem::path> dirs;
    auto add = [&dirs](const std::filesystem::path& p) {
        if (p.empty()) return;
        std::error_code ec;
        if (!std::filesystem::is_directory(p, ec)) return;
        const std::string key = LowerCopy(p.lexically_normal().string());
        for (const auto& d : dirs) {
            if (LowerCopy(d.lexically_normal().string()) == key) return;
        }
        dirs.push_back(p);
    };
    if (!base_dir.empty()) {
        add(std::filesystem::path(base_dir) / "version-packs");
        add(std::filesystem::path(base_dir) / "ProjectR_Data" / "version-packs");
    }
    const std::string packs_dir = EnvVar("PROJECTR_VERSION_PACKS_DIR");
    if (!packs_dir.empty()) {
        add(std::filesystem::path(packs_dir));
    }
    const std::string auto_dir = EnvVar("PROJECTR_AUTO_PACKS_DIR");
    if (!auto_dir.empty()) {
        add(std::filesystem::path(auto_dir));
    }
    add(std::filesystem::path("version-packs"));
    add(std::filesystem::path("ProjectR_Data") / "version-packs");
    return dirs;
}

std::string BuildSummaryJson(const VersionPackInfo& pack) {
    std::ostringstream os;
    os << "{";
    os << "\"loaded\":" << (pack.Loaded ? "true" : "false") << ",";
    os << "\"exact\":" << (pack.Exact ? "true" : "false") << ",";
    os << "\"requestedVersion\":\"" << JsonEscape(pack.RequestedVersion) << "\",";
    os << "\"version\":\"" << JsonEscape(pack.Version) << "\",";
    os << "\"source\":\"" << JsonEscape(pack.Source) << "\",";
    os << "\"seasonNum\":" << pack.SeasonNum << ",";
    os << "\"label\":\"" << JsonEscape(pack.Label) << "\",";
    os << "\"engineLabel\":\"" << JsonEscape(pack.EngineLabel) << "\",";
    os << "\"defaultPlaylist\":\"" << JsonEscape(pack.DefaultPlaylist) << "\",";
    os << "\"playlists\":[";
    for (size_t i = 0; i < pack.Playlists.size(); ++i) {
        if (i > 0) os << ",";
        os << "\"" << JsonEscape(pack.Playlists[i]) << "\"";
    }
    os << "],";
    os << "\"features\":{";
    os << "\"locker_v4\":" << (pack.LockerV4 ? "true" : "false");
    os << ",\"iostore\":" << (pack.IoStore ? "true" : "false");
    os << ",\"creative_v2\":" << (pack.CreativeV2 ? "true" : "false");
    os << ",\"mobile_bridge\":" << (pack.MobileBridge ? "true" : "false");
    os << ",\"shop_ai\":" << (pack.ShopAi ? "true" : "false");
    os << "},";
    os << "\"offlineArgs\":\"" << JsonEscape(pack.OfflineArgs) << "\",";
    os << "\"notes\":\"" << JsonEscape(pack.Notes) << "\",";
    os << "\"filePath\":\"" << JsonEscape(pack.FilePath) << "\"";
    os << "}";
    return os.str();
}

} // namespace

VersionPackStore& VersionPackStore::Instance() {
    static VersionPackStore inst;
    return inst;
}

void VersionPackStore::SetBaseDir(const std::string& dir) {
    std::lock_guard<std::mutex> lock(Mutex_);
    BaseDir_ = dir;
}

std::string VersionPackStore::NormalizeVersion(const std::string& raw) {
    std::string s = Trim(raw);
    if (s.size() >= 2 && (s[0] == 'v' || s[0] == 'V') &&
        std::isdigit(static_cast<unsigned char>(s[1]))) {
        s.erase(0, 1);
    }
    if (s.size() >= 2 && (s[0] == 'o' || s[0] == 'O') && (s[1] == 't' || s[1] == 'T')) {
        std::string digits;
        for (size_t i = 2; i < s.size(); ++i) {
            if (!std::isdigit(static_cast<unsigned char>(s[i]))) return s;
            digits.push_back(s[i]);
        }
        return digits.empty() ? s : ("OT" + digits);
    }
    return s;
}

int VersionPackStore::VersionRank(const std::string& version) {
    const std::string v = NormalizeVersion(version);
    if (v.empty()) return -1;
    const bool is_ot = v.size() >= 2 && (v[0] == 'O' || v[0] == 'o') && (v[1] == 'T' || v[1] == 't');
    const std::string rest = is_ot ? v.substr(2) : v;
    // Accept "major" or "major.minor" ("minor.patch" for numeric builds
    // such as 1.8.0); anything else is not a build version.
    int numbers[3] = {0, 0, 0};
    int count = 0;
    size_t start = 0;
    while (start <= rest.size()) {
        const size_t dot = rest.find('.', start);
        const std::string part = rest.substr(start, dot == std::string::npos ? std::string::npos : dot - start);
        if (part.empty() || count >= 3) return -1;
        for (char c : part) {
            if (!std::isdigit(static_cast<unsigned char>(c))) return -1;
        }
        numbers[count++] = std::atoi(part.c_str());
        if (dot == std::string::npos) break;
        start = dot + 1;
    }
    if (count == 0) return -1;
    if (is_ot) {
        int major = numbers[0];
        int minor = count > 1 ? numbers[1] : 0;
        if (major > 99) major = 99;
        if (minor > 99) minor = 99;
        return major * 100 + minor;
    }
    int major = numbers[0];
    int minor = count > 1 ? numbers[1] : 0;
    if (major > 900) major = 900;
    if (minor > 99) minor = 99;
    return 100000 + major * 100 + minor;
}

bool VersionPackStore::ParsePackJson(const std::string& json, VersionPackInfo& out) {
    JsonValue root;
    JsonReader reader(json);
    if (!reader.Parse(root) || root.Type != JsonValue::Kind::Object) return false;

    auto text = [&root](const char* key) -> std::string {
        const JsonValue* v = root.Find(key);
        return (v && v->Type == JsonValue::Kind::String) ? v->Text : "";
    };

    VersionPackInfo pack;
    pack.Version = Trim(text("version"));
    if (pack.Version.empty()) return false;
    if (const JsonValue* schema = root.Find("schema")) {
        if (schema->Type == JsonValue::Kind::Number && static_cast<int>(schema->Number) != 1) return false;
        if (schema->Type != JsonValue::Kind::Number) return false;
    }
    pack.Label = text("label");
    pack.EngineLabel = text("engineLabel");
    if (const JsonValue* season = root.Find("seasonNum")) {
        if (season->Type == JsonValue::Kind::Number) pack.SeasonNum = static_cast<int>(season->Number);
    }
    pack.DefaultPlaylist = Trim(text("defaultPlaylist"));
    if (pack.DefaultPlaylist.empty()) return false;
    if (const JsonValue* playlists = root.Find("playlists")) {
        if (playlists->Type == JsonValue::Kind::Array) {
            for (const auto& item : playlists->Items) {
                if (item.Type == JsonValue::Kind::String && !item.Text.empty()) {
                    if (std::find(pack.Playlists.begin(), pack.Playlists.end(), item.Text) == pack.Playlists.end()) {
                        pack.Playlists.push_back(item.Text);
                    }
                }
            }
        }
    }
    if (pack.Playlists.empty()) return false;
    if (std::find(pack.Playlists.begin(), pack.Playlists.end(), pack.DefaultPlaylist) == pack.Playlists.end()) {
        pack.Playlists.insert(pack.Playlists.begin(), pack.DefaultPlaylist);
    }
    if (const JsonValue* features = root.Find("features")) {
        if (features->Type == JsonValue::Kind::Object) {
            auto flag = [features](const char* key) {
                const JsonValue* v = features->Find(key);
                return v && v->Type == JsonValue::Kind::Bool && v->Bool;
            };
            pack.LockerV4 = flag("locker_v4");
            pack.IoStore = flag("iostore");
            pack.CreativeV2 = flag("creative_v2");
            pack.MobileBridge = flag("mobile_bridge");
            pack.ShopAi = flag("shop_ai");
        }
    }
    pack.OfflineArgs = text("offlineArgs");
    pack.Notes = text("notes");
    pack.Loaded = true;
    out = std::move(pack);
    return true;
}

VersionPackInfo VersionPackStore::LoadForBuild(const std::string& build_version,
                                               const std::string& extra_dir) {
    std::string base;
    {
        std::lock_guard<std::mutex> lock(Mutex_);
        base = BaseDir_;
    }
    if (!extra_dir.empty()) base = extra_dir;
    const std::vector<std::filesystem::path> dirs = PackDirectories(base);
    const std::string wanted = NormalizeVersion(build_version);

    auto finish = [this, &build_version](VersionPackInfo pack, bool exact) {
        pack.Loaded = true;
        pack.Exact = exact;
        pack.RequestedVersion = build_version;
        std::lock_guard<std::mutex> lock(Mutex_);
        Current_ = pack;
        return pack;
    };

    if (!wanted.empty()) {
        std::vector<std::string> names{wanted};
        // "45.1" also checks "45.01" (the two-digit minor form used by packs).
        const size_t dot = wanted.find('.');
        if (dot != std::string::npos && dot + 2 == wanted.size() &&
            std::isdigit(static_cast<unsigned char>(wanted[dot + 1]))) {
            names.push_back(wanted.substr(0, dot + 1) + "0" + wanted.substr(dot + 1));
        }
        for (const auto& dir : dirs) {
            for (const auto& name : names) {
                const std::filesystem::path file = dir / (name + ".json");
                std::error_code ec;
                if (!std::filesystem::is_regular_file(file, ec)) continue;
                VersionPackInfo pack;
                if (!ParsePackJson(ReadFile(file), pack)) continue;
                pack.Version = NormalizeVersion(pack.Version);
                pack.Source = "directory";
                pack.FilePath = file.string();
                return finish(pack, true);
            }
        }
    }

    // Nearest lower pack when there is no exact file.
    VersionPackInfo best;
    int best_rank = -1;
    const int wanted_rank = VersionRank(wanted);
    for (const auto& dir : dirs) {
        std::error_code ec;
        for (const auto& entry : std::filesystem::directory_iterator(dir, ec)) {
            if (ec) break;
            std::error_code entry_ec;
            if (!entry.is_regular_file(entry_ec)) continue;
            if (LowerCopy(entry.path().extension().string()) != ".json") continue;
            const std::string filename = LowerCopy(entry.path().filename().string());
            if (filename == "index.json" || (!filename.empty() && filename[0] == '_')) continue;
            VersionPackInfo pack;
            if (!ParsePackJson(ReadFile(entry.path()), pack)) continue;
            pack.Version = NormalizeVersion(pack.Version);
            if (wanted_rank < 0) continue;
            const int rank = VersionRank(pack.Version);
            if (rank > wanted_rank || rank <= best_rank) continue;
            pack.Source = "fallback";
            pack.FilePath = entry.path().string();
            best = std::move(pack);
            best_rank = rank;
        }
    }
    if (best_rank >= 0) return finish(best, false);

    {
        std::lock_guard<std::mutex> lock(Mutex_);
        Current_ = VersionPackInfo{};
        Current_.RequestedVersion = build_version;
    }
    VersionPackInfo none;
    none.RequestedVersion = build_version;
    return none;
}

void VersionPackStore::Clear() {
    std::lock_guard<std::mutex> lock(Mutex_);
    Current_ = VersionPackInfo{};
}

bool VersionPackStore::Loaded() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Current_.Loaded;
}

VersionPackInfo VersionPackStore::Current() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return Current_;
}

std::string VersionPackStore::CurrentJson() const {
    std::lock_guard<std::mutex> lock(Mutex_);
    return BuildSummaryJson(Current_);
}

} // namespace ProjectR::Server
