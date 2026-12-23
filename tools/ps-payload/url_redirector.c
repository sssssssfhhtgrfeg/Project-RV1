/*
 * Project R - Orbis / Prospero URL redirector (reference payload source).
 *
 * This file is a small, self-contained C program. It rewrites Epic service
 * URLs so they point at the Project R LAN backend:
 *
 *   https://fortnite-public-service-prod11.ol.epicgames.com/fortnite/api/...
 *     ->  http://192.168.1.50:3551/fortnite/api/...
 *
 * Hosts handled: *.ol.epicgames.com, *.epicgames.dev, *.epicgames.com,
 * *.fortnite.com (and the bare domains).
 *
 * Honest limits:
 *  - The host build produced by build_payload.sh is a *reference* ELF for
 *    testing the rewrite logic on a PC. It is not a PS4/PS5 executable.
 *  - A real console payload needs the matching Orbis/Prospero homebrew
 *    toolchain and firmware-specific hooks for DNS/TLS. This source contains
 *    no firmware offsets and no exploit code.
 *
 * Build (host reference):  gcc -O2 -Wall -Wextra -o url_redirector.elf url_redirector.c
 * Selftest:                ./url_redirector.elf --selftest
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PR_MAX_URL 2048
#define PR_MAX_BACKEND 256

static int pr_tolower(int c) {
    return (c >= 'A' && c <= 'Z') ? (c - 'A' + 'a') : c;
}

static int pr_ieq_n(const char* a, const char* b, size_t n) {
    size_t i;
    for (i = 0; i < n; ++i) {
        if (pr_tolower((unsigned char)a[i]) != pr_tolower((unsigned char)b[i])) {
            return 0;
        }
    }
    return 1;
}

static int pr_iends_with(const char* host, const char* suffix) {
    size_t hl = strlen(host);
    size_t sl = strlen(suffix);
    if (sl > hl) {
        return 0;
    }
    return pr_ieq_n(host + (hl - sl), suffix, sl);
}

/* Returns 1 when host is an Epic service hostname. */
int is_epic_host(const char* host) {
    static const char* const suffixes[] = {
        ".ol.epicgames.com", "ol.epicgames.com",
        ".epicgames.dev", "epicgames.dev",
        ".epicgames.com", "epicgames.com",
        ".fortnite.com", "fortnite.com"
    };
    char tmp[256];
    size_t len;
    size_t i;
    if (!host || !*host) {
        return 0;
    }
    len = strlen(host);
    if (len >= sizeof(tmp)) {
        return 0;
    }
    memcpy(tmp, host, len + 1);
    /* Strip a single trailing dot (fully qualified form). */
    if (len > 0 && tmp[len - 1] == '.') {
        tmp[len - 1] = '\0';
        len--;
    }
    for (i = 0; i < sizeof(suffixes) / sizeof(suffixes[0]); ++i) {
        const char* suffix = suffixes[i];
        size_t sl = strlen(suffix);
        if (suffix[0] == '.') {
            /* Dot-suffix form: host must be longer than the suffix. */
            if (len > sl && pr_iends_with(tmp, suffix)) {
                return 1;
            }
        } else if (len == sl && pr_ieq_n(tmp, suffix, sl)) {
            return 1;
        }
    }
    return 0;
}

/*
 * Rewrite one URL to the LAN backend.
 *
 * backend: "ip:port" (for example "192.168.1.50:3551"). When no port is
 *          given, ":80" is appended.
 * out:     destination buffer.
 * out_sz:  size of out in bytes.
 *
 * Returns:
 *   1  URL rewritten to the backend
 *   0  URL left unchanged (not an Epic host, no scheme, or opaque URL)
 *  -1  error (invalid arguments or output buffer too small)
 */
int redirect_url(const char* in, const char* backend, char* out, unsigned long out_sz) {
    const char* scheme_end;
    const char* auth_start;
    const char* auth_end;
    const char* p;
    char host[256];
    char backend_buf[PR_MAX_BACKEND];
    size_t host_len;
    size_t backend_len;
    size_t rest_len;
    size_t total;

    if (!in || !backend || !out || out_sz == 0) {
        return -1;
    }
    out[0] = '\0';

    /* Locate "://" (accept http, https, ws, wss and anything scheme-like). */
    scheme_end = strstr(in, "://");
    if (!scheme_end) {
        if (strlen(in) + 1 > out_sz) {
            return -1;
        }
        strcpy(out, in);
        return 0;
    }
    auth_start = scheme_end + 3;
    auth_end = auth_start;
    while (*auth_end && *auth_end != '/' && *auth_end != '?' && *auth_end != '#') {
        auth_end++;
    }

    /* Drop optional userinfo ("user:pass@host"). */
    {
        const char* cursor;
        const char* at = NULL;
        for (cursor = auth_start; cursor < auth_end; ++cursor) {
            if (*cursor == '@') {
                at = cursor;
            }
        }
        if (at) {
            auth_start = at + 1;
        }
    }

    /* Extract host (without :port). IPv6 literals are not Epic hosts: skip. */
    if (auth_start >= auth_end) {
        if (strlen(in) + 1 > out_sz) {
            return -1;
        }
        strcpy(out, in);
        return 0;
    }
    if (*auth_start == '[') {
        if (strlen(in) + 1 > out_sz) {
            return -1;
        }
        strcpy(out, in);
        return 0;
    }
    host_len = 0;
    for (p = auth_start; p < auth_end && *p != ':'; ++p) {
        if (host_len + 1 >= sizeof(host)) {
            host_len = sizeof(host); /* too long to be an Epic host */
            break;
        }
        host[host_len++] = *p;
    }
    if (host_len >= sizeof(host)) {
        if (strlen(in) + 1 > out_sz) {
            return -1;
        }
        strcpy(out, in);
        return 0;
    }
    host[host_len] = '\0';

    if (!is_epic_host(host)) {
        if (strlen(in) + 1 > out_sz) {
            return -1;
        }
        strcpy(out, in);
        return 0;
    }

    /* Normalise backend to "host:port". */
    backend_len = strlen(backend);
    if (backend_len == 0 || backend_len + 4 >= sizeof(backend_buf)) {
        return -1;
    }
    memcpy(backend_buf, backend, backend_len + 1);
    if (!strchr(backend_buf, ':')) {
        memcpy(backend_buf + backend_len, ":80", 4);
        backend_len += 3;
    }
    /* Strip a trailing slash from the backend if present. */
    while (backend_len > 0 && backend_buf[backend_len - 1] == '/') {
        backend_buf[--backend_len] = '\0';
    }

    /* Everything after the authority is kept verbatim (path, query, fragment). */
    p = auth_end;
    rest_len = strlen(p);
    total = 7 /* "http://" */ + backend_len + rest_len;
    if (total + 1 > out_sz) {
        return -1;
    }
    memcpy(out, "http://", 7);
    memcpy(out + 7, backend_buf, backend_len);
    memcpy(out + 7 + backend_len, p, rest_len);
    out[total] = '\0';
    return 1;
}

/* Read "backend=ip:port" from a config file. Returns 0 on success. */
int read_config(const char* path, char* backend, size_t backend_sz) {
    FILE* f;
    char line[512];
    int found = 0;
    if (!path || !backend || backend_sz == 0) {
        return -1;
    }
    backend[0] = '\0';
    f = fopen(path, "r");
    if (!f) {
        return -1;
    }
    while (fgets(line, sizeof(line), f)) {
        char* nl;
        char* eq;
        size_t len;
        nl = strpbrk(line, "\r\n");
        if (nl) {
            *nl = '\0';
        }
        /* Trim leading whitespace. */
        {
            char* s = line;
            while (*s == ' ' || *s == '\t') {
                s++;
            }
            if (*s == '#' || *s == '\0') {
                continue;
            }
            eq = strchr(s, '=');
            if (!eq) {
                continue;
            }
            *eq = '\0';
            if (strcmp(s, "backend") == 0) {
                char* v = eq + 1;
                while (*v == ' ' || *v == '\t') {
                    v++;
                }
                len = strlen(v);
                while (len > 0 && (v[len - 1] == ' ' || v[len - 1] == '\t')) {
                    v[--len] = '\0';
                }
                if (len > 0 && len < backend_sz) {
                    memcpy(backend, v, len + 1);
                    found = 1;
                }
            }
        }
    }
    fclose(f);
    return found ? 0 : -1;
}

/* Returns 0 when every rewrite check passes. */
int host_selftest(void) {
    char out[PR_MAX_URL];
    int rc;
    int failures = 0;

    /* 1. Epic production host -> LAN backend, path and query preserved. */
    rc = redirect_url("https://fortnite-public-service-prod11.ol.epicgames.com/fortnite/api/versioncheck?x=1",
                      "192.168.1.50:3551", out, sizeof(out));
    if (rc != 1 || strcmp(out, "http://192.168.1.50:3551/fortnite/api/versioncheck?x=1") != 0) {
        fprintf(stderr, "selftest 1 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 2. epicgames.dev host with uppercase letters. */
    rc = redirect_url("https://API.EpicGames.dev/datarouter/api/v1/public/data", "10.0.0.5:8080", out, sizeof(out));
    if (rc != 1 || strcmp(out, "http://10.0.0.5:8080/datarouter/api/v1/public/data") != 0) {
        fprintf(stderr, "selftest 2 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 3. fortnite.com bare host, backend without port gets :80. */
    rc = redirect_url("https://fortnite.com/health", "192.168.1.50", out, sizeof(out));
    if (rc != 1 || strcmp(out, "http://192.168.1.50:80/health") != 0) {
        fprintf(stderr, "selftest 3 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 4. Non-Epic host must stay unchanged. */
    rc = redirect_url("https://example.com/keep", "192.168.1.50:3551", out, sizeof(out));
    if (rc != 0 || strcmp(out, "https://example.com/keep") != 0) {
        fprintf(stderr, "selftest 4 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 5. Look-alike host must NOT match (no dot before epicgames.com). */
    rc = redirect_url("https://evil-epicgames.com/x", "192.168.1.50:3551", out, sizeof(out));
    if (rc != 0 || strcmp(out, "https://evil-epicgames.com/x") != 0) {
        fprintf(stderr, "selftest 5 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 6. Port in the original authority is replaced by the backend. */
    rc = redirect_url("https://ol.epicgames.com:443/lightswitch/api/service/Fortnite/status",
                      "192.168.1.50:3551", out, sizeof(out));
    if (rc != 1 || strcmp(out, "http://192.168.1.50:3551/lightswitch/api/service/Fortnite/status") != 0) {
        fprintf(stderr, "selftest 6 failed (rc=%d out=%s)\n", rc, out);
        failures++;
    }
    /* 7. Undersized output buffer is rejected. */
    rc = redirect_url("https://fortnite.com/health", "192.168.1.50:3551", out, 8);
    if (rc != -1) {
        fprintf(stderr, "selftest 7 failed (rc=%d)\n", rc);
        failures++;
    }
    /* 8. is_epic_host boundaries. */
    if (!is_epic_host("ol.epicgames.com") || !is_epic_host("sub.epicgames.dev") ||
        !is_epic_host("www.fortnite.com.") || is_epic_host("notepicgames.com") ||
        is_epic_host("example.com")) {
        fprintf(stderr, "selftest 8 failed\n");
        failures++;
    }
    return failures == 0 ? 0 : 1;
}

int main(int argc, char** argv) {
    char backend[PR_MAX_BACKEND];
    char out[PR_MAX_URL];
    const char* cfg = "url_redirector.cfg";

    if (argc >= 2 && strcmp(argv[1], "--selftest") == 0) {
        if (host_selftest() == 0) {
            printf("url_redirector selftest: PASS\n");
            return 0;
        }
        printf("url_redirector selftest: FAIL\n");
        return 1;
    }

    if (argc >= 4 && strcmp(argv[1], "--rewrite") == 0) {
        int rc = redirect_url(argv[2], argv[3], out, sizeof(out));
        if (rc < 0) {
            fprintf(stderr, "rewrite failed (buffer too small or invalid input)\n");
            return 1;
        }
        printf("%s\n", out);
        return rc == 1 ? 0 : 2;
    }

    if (argc >= 2 && argv[1][0] != '-') {
        cfg = argv[1];
    }

    printf("ProjectR URL redirector - host/reference build\n");
    printf("This binary is compiled for the host CPU and is used to verify config and\n");
    printf("rewrite logic. A real PS4 (Orbis) or PS5 (Prospero) payload must be built\n");
    printf("with the matching homebrew toolchain (see payload/build_payload.sh).\n\n");
    if (read_config(cfg, backend, sizeof(backend)) == 0) {
        printf("Config:  %s\n", cfg);
        printf("Backend: %s\n", backend);
        printf("Example: https://fortnite-public-service-prod11.ol.epicgames.com/fortnite/api/versioncheck\n");
        if (redirect_url("https://fortnite-public-service-prod11.ol.epicgames.com/fortnite/api/versioncheck",
                         backend, out, sizeof(out)) == 1) {
            printf("      -> %s\n", out);
        }
    } else {
        printf("Config:  %s not found (create it with a line: backend=<lan-ip>:3551)\n", cfg);
        printf("Default backend for reference: 127.0.0.1:3551\n");
    }
    printf("\nConsole DNS / proxy: point DNS at the Project R LAN host and trust\n");
    printf("ProjectR_RootCA.crt, or route HTTP through the host bridge on port 80/443.\n");
    return 0;
}
