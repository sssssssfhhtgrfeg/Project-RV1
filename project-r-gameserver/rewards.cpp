#include "rewards.h"

#include <winhttp.h>

#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <iomanip>
#include <random>
#include <sstream>
#include <string>
#include <vector>

namespace ProjectR::Server {

namespace {

constexpr uint32_t kSha256K[64] = {
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u, 0xab1c5ed5u,
    0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu, 0x9bdc06a7u, 0xc19bf174u,
    0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu, 0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau,
    0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u, 0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u,
    0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu, 0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u,
    0xa2bfe8a1u, 0xa81a664bu, 0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u,
    0x19a4c116u, 0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
    0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u, 0xc67178f2u};

inline uint32_t Rotr(uint32_t x, uint32_t n) {
    return (x >> n) | (x << (32u - n));
}

class Sha256 {
public:
    Sha256() { Reset(); }

    void Update(const uint8_t* data, size_t len) {
        total_bytes_ += len;
        for (size_t i = 0; i < len; ++i) {
            buffer_[buffer_len_++] = data[i];
            if (buffer_len_ == 64) {
                Transform(buffer_);
                buffer_len_ = 0;
            }
        }
    }

    std::string FinalRaw() {
        const uint64_t total_bits = total_bytes_ * 8u;
        buffer_[buffer_len_++] = 0x80u;
        if (buffer_len_ > 56) {
            while (buffer_len_ < 64) buffer_[buffer_len_++] = 0;
            Transform(buffer_);
            buffer_len_ = 0;
        }
        while (buffer_len_ < 56) buffer_[buffer_len_++] = 0;
        for (int i = 7; i >= 0; --i) {
            buffer_[buffer_len_++] = static_cast<uint8_t>((total_bits >> (i * 8)) & 0xFFu);
        }
        Transform(buffer_);
        std::string out(32, '\0');
        for (int i = 0; i < 8; ++i) {
            out[static_cast<size_t>(i * 4)] = static_cast<char>((h_[i] >> 24) & 0xFFu);
            out[static_cast<size_t>(i * 4 + 1)] = static_cast<char>((h_[i] >> 16) & 0xFFu);
            out[static_cast<size_t>(i * 4 + 2)] = static_cast<char>((h_[i] >> 8) & 0xFFu);
            out[static_cast<size_t>(i * 4 + 3)] = static_cast<char>(h_[i] & 0xFFu);
        }
        return out;
    }

private:
    void Reset() {
        h_[0] = 0x6a09e667u;
        h_[1] = 0xbb67ae85u;
        h_[2] = 0x3c6ef372u;
        h_[3] = 0xa54ff53au;
        h_[4] = 0x510e527fu;
        h_[5] = 0x9b05688cu;
        h_[6] = 0x1f83d9abu;
        h_[7] = 0x5be0cd19u;
        total_bytes_ = 0;
        buffer_len_ = 0;
    }

    void Transform(const uint8_t block[64]) {
        uint32_t w[64]{};
        for (int i = 0; i < 16; ++i) {
            w[i] = (static_cast<uint32_t>(block[i * 4]) << 24) |
                   (static_cast<uint32_t>(block[i * 4 + 1]) << 16) |
                   (static_cast<uint32_t>(block[i * 4 + 2]) << 8) |
                   static_cast<uint32_t>(block[i * 4 + 3]);
        }
        for (int i = 16; i < 64; ++i) {
            const uint32_t s0 = Rotr(w[i - 15], 7) ^ Rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
            const uint32_t s1 = Rotr(w[i - 2], 17) ^ Rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }
        uint32_t a = h_[0], b = h_[1], c = h_[2], d = h_[3];
        uint32_t e = h_[4], f = h_[5], g = h_[6], h = h_[7];
        for (int i = 0; i < 64; ++i) {
            const uint32_t s1 = Rotr(e, 6) ^ Rotr(e, 11) ^ Rotr(e, 25);
            const uint32_t ch = (e & f) ^ ((~e) & g);
            const uint32_t temp1 = h + s1 + ch + kSha256K[i] + w[i];
            const uint32_t s0 = Rotr(a, 2) ^ Rotr(a, 13) ^ Rotr(a, 22);
            const uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
            const uint32_t temp2 = s0 + maj;
            h = g;
            g = f;
            f = e;
            e = d + temp1;
            d = c;
            c = b;
            b = a;
            a = temp1 + temp2;
        }
        h_[0] += a;
        h_[1] += b;
        h_[2] += c;
        h_[3] += d;
        h_[4] += e;
        h_[5] += f;
        h_[6] += g;
        h_[7] += h;
    }

    uint32_t h_[8]{};
    uint64_t total_bytes_ = 0;
    uint8_t buffer_[64]{};
    size_t buffer_len_ = 0;
};

std::string BytesToHex(const std::string& raw) {
    static const char* kHex = "0123456789abcdef";
    std::string out;
    out.reserve(raw.size() * 2);
    for (unsigned char c : raw) {
        out.push_back(kHex[(c >> 4) & 0x0Fu]);
        out.push_back(kHex[c & 0x0Fu]);
    }
    return out;
}

std::string Sha256Raw(const std::string& input) {
    Sha256 hash;
    hash.Update(reinterpret_cast<const uint8_t*>(input.data()), input.size());
    return hash.FinalRaw();
}

std::string Sha256Hex(const std::string& input) {
    return BytesToHex(Sha256Raw(input));
}

std::string HmacSha256Hex(const std::string& key, const std::string& message) {
    std::string normalized = key;
    if (normalized.size() > 64) normalized = Sha256Raw(normalized);
    normalized.resize(64, '\0');
    std::string inner_pad(64, '\0');
    std::string outer_pad(64, '\0');
    for (size_t i = 0; i < 64; ++i) {
        inner_pad[i] = static_cast<char>(static_cast<unsigned char>(normalized[i]) ^ 0x36u);
        outer_pad[i] = static_cast<char>(static_cast<unsigned char>(normalized[i]) ^ 0x5cu);
    }
    const std::string inner = Sha256Raw(inner_pad + message);
    return Sha256Hex(outer_pad + inner);
}

std::string Trim(std::string value) {
    size_t start = 0;
    while (start < value.size() &&
           (value[start] == ' ' || value[start] == '\t' || value[start] == '\r' || value[start] == '\n')) {
        ++start;
    }
    size_t end = value.size();
    while (end > start &&
           (value[end - 1] == ' ' || value[end - 1] == '\t' || value[end - 1] == '\r' || value[end - 1] == '\n')) {
        --end;
    }
    return value.substr(start, end - start);
}

std::string RewardHmacSecret() {
    // Match the backend resolver: PROJECTR_REWARD_HMAC_SECRET, then the admin
    // token fallback, then shield/GS secrets for older .env files.
    for (const char* name : {"PROJECTR_REWARD_HMAC_SECRET", "PROJECTR_ADMIN_TOKEN",
                             "PROJECTR_ADMIN_API_KEY", "PROJECTR_SHIELD_SECRET",
                             "PROJECTR_GS_HMAC_SECRET"}) {
        const char* value = std::getenv(name);
        if (!value) continue;
        std::string trimmed = Trim(value);
        if (!trimmed.empty()) return trimmed;
    }
    return {};
}

std::string MakeNonce() {
    static std::atomic<uint64_t> counter{0};
    const auto steady = std::chrono::steady_clock::now().time_since_epoch().count();
    const auto system = std::chrono::system_clock::now().time_since_epoch().count();
    std::random_device rd;
    std::ostringstream out;
    out << "gs-" << std::hex << static_cast<unsigned long long>(steady) << "-"
        << static_cast<unsigned long long>(system) << "-" << static_cast<unsigned long long>(rd()) << "-"
        << static_cast<unsigned long long>(counter.fetch_add(1));
    std::string nonce = out.str();
    if (nonce.size() < 16) nonce.append(16 - nonce.size(), '0');
    if (nonce.size() > 128) nonce.resize(128);
    return nonce;
}

std::string JsonEscape(const std::string& value) {
    std::ostringstream out;
    for (unsigned char c : value) {
        switch (c) {
            case '"': out << "\\\""; break;
            case '\\': out << "\\\\"; break;
            case '\b': out << "\\b"; break;
            case '\f': out << "\\f"; break;
            case '\n': out << "\\n"; break;
            case '\r': out << "\\r"; break;
            case '\t': out << "\\t"; break;
            default:
                if (c < 0x20) {
                    out << "\\u" << std::hex << std::setw(4) << std::setfill('0') << static_cast<int>(c)
                        << std::dec;
                } else {
                    out << static_cast<char>(c);
                }
        }
    }
    return out.str();
}

std::wstring AsciiToWide(const std::string& value) {
    return std::wstring(value.begin(), value.end());
}

bool SendJsonPost(const std::string& path, const std::string& body, const std::wstring& extra_headers) {
    if (path.empty() || body.empty()) return false;
    const std::wstring wide_path = AsciiToWide(path);
    HINTERNET session = WinHttpOpen(L"ProjectR-GameServer/31.40",
                                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                                    WINHTTP_NO_PROXY_NAME,
                                    WINHTTP_NO_PROXY_BYPASS,
                                    0);
    if (!session) return false;

    wchar_t host_buf[128] = L"127.0.0.1";
    const DWORD host_len = GetEnvironmentVariableW(L"PROJECTR_HOST", host_buf, 128);
    const wchar_t* target_host = (host_len > 0 && host_len < 128) ? host_buf : L"127.0.0.1";

    INTERNET_PORT target_port = 3551;
    char port_buf[16]{};
    const DWORD port_len = GetEnvironmentVariableA("PROJECTR_HTTP_PORT", port_buf, 16);
    if (port_len > 0 && port_len < 16) {
        const int parsed = std::atoi(port_buf);
        if (parsed > 0 && parsed <= 65535) {
            target_port = static_cast<INTERNET_PORT>(parsed);
        }
    }

    HINTERNET connect = WinHttpConnect(session, target_host, target_port, 0);
    if (!connect) {
        WinHttpCloseHandle(session);
        return false;
    }

    HINTERNET request = WinHttpOpenRequest(connect,
                                           L"POST",
                                           wide_path.c_str(),
                                           nullptr,
                                           WINHTTP_NO_REFERER,
                                           WINHTTP_DEFAULT_ACCEPT_TYPES,
                                           0);
    if (!request) {
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        return false;
    }

    const std::wstring headers = L"Content-Type: application/json\r\n" + extra_headers;
    BOOL sent = WinHttpSendRequest(request,
                                   headers.c_str(),
                                   static_cast<DWORD>(-1L),
                                   const_cast<char*>(body.data()),
                                   static_cast<DWORD>(body.size()),
                                   static_cast<DWORD>(body.size()),
                                   0);
    DWORD status_code = 0;
    DWORD status_size = sizeof(status_code);
    BOOL ok = FALSE;
    if (sent && WinHttpReceiveResponse(request, nullptr)) {
        ok = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            WINHTTP_HEADER_NAME_BY_INDEX,
            &status_code,
            &status_size,
            WINHTTP_NO_HEADER_INDEX);
    }

    WinHttpCloseHandle(request);
    WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return ok == TRUE && status_code >= 200 && status_code < 300;
}

} // namespace

RewardReporter& RewardReporter::Instance() {
    static RewardReporter inst;
    return inst;
}

bool RewardReporter::PostJson(const std::string& path, const std::string& body) const {
    return SendJsonPost(path, body, L"");
}

bool IsBotRewardBlocked(const MatchRewardPayload& payload) {
    return payload.is_bot;
}

std::string BuildMatchRewardJson(const MatchRewardPayload& payload) {
    std::ostringstream json;
    json << "{";
    json << "\"mode\":\"" << JsonEscape(payload.mode) << "\"";
    const std::string account =
        payload.account_id.empty() ? std::string("ProjectR_OfflineUser") : payload.account_id;
    json << ",\"account_id\":\"" << JsonEscape(account) << "\"";
    json << ",\"eliminations\":" << payload.eliminations;
    json << ",\"victory_royale\":" << (payload.victory_royale ? "true" : "false");
    json << ",\"creative_minutes\":" << payload.creative_minutes;
    json << ",\"stw_mission_completed\":" << (payload.stw_mission_completed ? "true" : "false");
    json << ",\"is_bot\":" << (payload.is_bot ? "true" : "false");
    if (payload.xp_earned > 0) {
        json << ",\"xp_earned\":" << payload.xp_earned;
    }
    if (payload.hero_xp > 0) {
        json << ",\"hero_xp\":" << payload.hero_xp;
    }
    if (payload.venture_xp > 0) {
        json << ",\"venture_xp\":" << payload.venture_xp;
    }
    if (!payload.schematics.empty()) {
        json << ",\"schematics\":[";
        for (size_t i = 0; i < payload.schematics.size(); ++i) {
            if (i > 0) json << ",";
            json << "\"" << JsonEscape(payload.schematics[i]) << "\"";
        }
        json << "]";
    }
    if (!payload.stw_mission_id.empty()) {
        json << ",\"stw_mission_id\":\"" << JsonEscape(payload.stw_mission_id) << "\"";
    }
    if (!payload.reward_source.empty()) {
        json << ",\"reward_source\":\"" << JsonEscape(payload.reward_source) << "\"";
    }
    if (payload.msk_mythic_cache) {
        json << ",\"msk_mythic_cache\":true";
    }
    json << "}";
    return json.str();
}

std::string BuildCommitMatchJson(const MatchRewardPayload& payload) {
    std::ostringstream json;
    const std::string account =
        payload.account_id.empty() ? std::string("ProjectR_OfflineUser") : payload.account_id;
    const uint32_t placement =
        payload.placement > 0 ? payload.placement : (payload.victory_royale ? 1u : 100u);
    json << "{";
    json << "\"accountId\":\"" << JsonEscape(account) << "\"";
    json << ",\"placement\":" << placement;
    json << ",\"eliminations\":" << payload.eliminations;
    json << ",\"victoryRoyale\":" << (payload.victory_royale ? "true" : "false");
    json << ",\"is_bot\":" << (payload.is_bot ? "true" : "false");
    json << ",\"mode\":\"" << JsonEscape(payload.mode) << "\"";
    if (!payload.playlist_id.empty()) {
        json << ",\"playlistId\":\"" << JsonEscape(payload.playlist_id) << "\"";
    }
    if (!payload.event_id.empty()) {
        json << ",\"eventId\":\"" << JsonEscape(payload.event_id) << "\"";
    }
    if (!payload.stage.empty()) {
        json << ",\"stage\":\"" << JsonEscape(payload.stage) << "\"";
    }
    if (payload.game_index > 0) {
        json << ",\"gameIndex\":" << payload.game_index;
    }
    if (!payload.target.empty()) {
        json << ",\"target\":\"" << JsonEscape(payload.target) << "\"";
    }
    if (!payload.reward_source.empty()) {
        json << ",\"rewardSource\":\"" << JsonEscape(payload.reward_source) << "\"";
    }
    if (payload.xp_earned > 0) json << ",\"xpEarned\":" << payload.xp_earned;
    json << "}";
    return json.str();
}

CommitMatchResult EvaluateCommitMatch(const MatchRewardPayload& payload) {
    CommitMatchResult result;
    result.body = BuildCommitMatchJson(payload);
    if (IsBotRewardBlocked(payload)) {
        result.status_code = 403;
        result.accepted = false;
        result.bot_blocked = true;
        result.code = "BOT_NOT_ELIGIBLE";
        return result;
    }
    result.status_code = 200;
    result.accepted = true;
    result.bot_blocked = false;
    result.code = "OK";
    return result;
}

bool RewardReporter::PostMatchReward(const MatchRewardPayload& payload) {
    // C++ strict bot exclusion: bots never earn rewards or enter leaderboards.
    if (IsBotRewardBlocked(payload)) return false;
    const std::string body = BuildMatchRewardJson(payload);
    const std::string nonce = MakeNonce();
    const std::string signature = HmacSha256Hex(RewardHmacSecret(), nonce + "." + body);
    const std::wstring signed_headers =
        L"X-ProjectR-Nonce: " + AsciiToWide(nonce) + L"\r\nX-ProjectR-Signature: " +
        AsciiToWide(signature) + L"\r\nX-ProjectR-Source: ProjectR-GameServer\r\n";
    return SendJsonPost("/api/projectr/match/reward", body, signed_headers);
}

bool RewardReporter::CommitMatch(const MatchRewardPayload& payload) {
    const CommitMatchResult gate = EvaluateCommitMatch(payload);
    if (gate.bot_blocked || !gate.accepted || gate.status_code == 403) return false;
    const std::string nonce = MakeNonce();
    const std::string signature = HmacSha256Hex(RewardHmacSecret(), nonce + "." + gate.body);
    const std::wstring signed_headers =
        L"X-ProjectR-Nonce: " + AsciiToWide(nonce) + L"\r\nX-ProjectR-Signature: " +
        AsciiToWide(signature) + L"\r\nX-ProjectR-Source: ProjectR-GameServer\r\n";
    return SendJsonPost("/api/projectr/matches/commit", gate.body, signed_headers);
}

bool RewardReporter::PostCommitMatch(const MatchRewardPayload& payload) {
    return CommitMatch(payload);
}

} // namespace ProjectR::Server
