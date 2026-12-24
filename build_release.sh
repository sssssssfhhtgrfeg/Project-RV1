#!/usr/bin/env bash
# Project R - cross-platform release bundle builder.
#
# Produces seven connection bundles in dist/:
#   ProjectR-Windows-PC-Handheld.zip
#   ProjectR-Linux-SteamDeck.tar.gz
#   ProjectR-Mac-AppleSilicon.zip   (Apple Silicon M1-M6+)
#   ProjectR-Mac-Intel.zip          (Intel Macs)
#   ProjectR-Xbox-DevMode.zip
#   ProjectR-PS4-PS5-JB.zip
#   ProjectR-iOS-iPhone-iPad.zip
#   ProjectR-Android-APK.zip
#
# Environment:
#   PROJECTR_LAN_IP=192.168.1.50   LAN IP written into plans, hosts, proxy config
#   PROJECTR_SKIP_RUST=1           skip cargo build, reuse target/release or target/debug
#   PROJECTR_BUILD_LAUNCHER=1      also build the eframe/egui launcher (slow)
#   PROJECTR_BUNDLES_ONLY=all|windows|linux|macos
#                                  build only one platform set (linux includes utility bundles)
#   PROJECTR_MAC_ARCH=arm64|intel  macOS bundle target (default: host arch on macOS, arm64 elsewhere)
#
# Optional code signing (see installers/sign-macos-bundle.sh and
# installers/sign-windows.ps1):
#   PROJECTR_MACOS_SIGN_IDENTITY, PROJECTR_MACOS_CERT_P12_BASE64,
#   PROJECTR_MACOS_CERT_PASSWORD, PROJECTR_MACOS_NOTARY_PROFILE
#
# Honest limits: Windows .exe/.dll files and macOS Mach-O binaries are only
# bundled when they already exist (release_bin/ or target/). On a Linux host the
# Windows bundle contains scripts, config, and notes instead of fake binaries.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

export PATH="$HOME/.cargo/bin:$PATH"

LAN_IP="${PROJECTR_LAN_IP:-127.0.0.1}"
DIST="$ROOT/dist"
STAGING="$DIST/.staging"
SKIP_RUST="${PROJECTR_SKIP_RUST:-0}"
BUILD_LAUNCHER="${PROJECTR_BUILD_LAUNCHER:-0}"
HOST_OS="$(uname -s)"
# Optional platform filter so CI jobs build only their own bundles (no duplicates):
# all (default), windows, linux (Linux + utility), macos.
BUNDLES_ONLY="${PROJECTR_BUNDLES_ONLY:-all}"

want_bundle() {
    case "$BUNDLES_ONLY" in
        all) return 0 ;;
        linux) [ "$1" = "linux" ] || [ "$1" = "utilities" ] ;;
        *) [ "$BUNDLES_ONLY" = "$1" ] ;;
    esac
}

log() { printf '[build_release] %s\n' "$*"; }
die() { printf '[build_release] ERROR: %s\n' "$*" >&2; exit 1; }

cleanup() {
    rm -rf "$STAGING"
}
trap cleanup EXIT

for tool in zip tar python3; do
    command -v "$tool" >/dev/null 2>&1 || die "Required tool '$tool' is not installed."
done
[ -f "$ROOT/ProjectR.toml" ] || die "ProjectR.toml not found in $ROOT."
[ -f "$ROOT/projectr_anticheat.toml" ] || die "projectr_anticheat.toml not found in $ROOT."

# ---------------------------------------------------------------------------
# Binary lookup helpers
# ---------------------------------------------------------------------------

find_bin() { # Linux ELF binaries (release first, then debug)
    local name="$1" cand
    local cands=("$ROOT/release_bin/linux/$name" "$ROOT/release_bin/$name")
    # On macOS, target/ holds Mach-O files, not Linux ELF files.
    if [ "$HOST_OS" != "Darwin" ]; then
        cands+=("$ROOT/target/release/$name" "$ROOT/target/debug/$name")
    fi
    for cand in "${cands[@]}"; do
        if [ -f "$cand" ] && [ -x "$cand" ]; then
            printf '%s\n' "$cand"
            return 0
        fi
    done
    return 1
}

find_exe() { # Windows executables
    local name="$1" cand
    for cand in "$ROOT/release_bin/$name.exe" "$ROOT/target/release/$name.exe" \
                "$ROOT/target/debug/$name.exe" "$ROOT/release_bin/windows/$name.exe"; do
        if [ -f "$cand" ]; then
            printf '%s\n' "$cand"
            return 0
        fi
    done
    return 1
}

find_dll() { # Windows DLLs built with MSVC
    local name="$1" cand
    for cand in "$ROOT/release_bin/$name" "$ROOT/project-r-gameserver/x64/Release/$name" \
                "$ROOT/project-r-hook/x64/Release/$name" "$ROOT/target/release/$name"; do
        if [ -f "$cand" ]; then
            printf '%s\n' "$cand"
            return 0
        fi
    done
    return 1
}

find_mac_bin() { # macOS Mach-O binaries (must be built on macOS)
    local name="$1" cand
    local cands=("$ROOT/release_bin/mac/$name" "$ROOT/release_bin/macos/$name")
    if [ "$HOST_OS" = "Darwin" ]; then
        cands+=("$ROOT/target/release/$name" "$ROOT/target/debug/$name")
    fi
    for cand in "${cands[@]}"; do
        if [ -f "$cand" ] && [ -x "$cand" ]; then
            printf '%s\n' "$cand"
            return 0
        fi
    done
    return 1
}

rel() { # path relative to repo root for notes
    local p="$1"
    printf '%s\n' "${p#"$ROOT"/}"
}

# ---------------------------------------------------------------------------
# 1. Build Rust binaries
# ---------------------------------------------------------------------------

if [ "$SKIP_RUST" != "1" ]; then
    command -v cargo >/dev/null 2>&1 || die "cargo not found (set PROJECTR_SKIP_RUST=1 to reuse existing binaries)."
    log "Building Rust binaries (release): ProjectR-Backend, ProjectR-Bot, ProjectR-Shield"
    cargo build --release --locked -p project-r-backend -p project-r-discord -p project-r-shield
    if [ "$BUILD_LAUNCHER" = "1" ]; then
        log "Building ProjectR-Launcher (release, GUI)..."
        cargo build --release --locked -p project-r-launcher
    fi
else
    log "PROJECTR_SKIP_RUST=1: reusing existing binaries in target/release or target/debug"
fi

# Resolve the ProjectR-Shield CLI (built binary first, then cargo run).
SHIELD_CMD=()
SHIELD_BIN="$(find_bin ProjectR-Shield || true)"
if [ -n "$SHIELD_BIN" ]; then
    SHIELD_CMD=("$SHIELD_BIN")
elif command -v cargo >/dev/null 2>&1; then
    SHIELD_CMD=(cargo run -q --locked -p project-r-shield --)
fi

shield_run() {
    if [ "${#SHIELD_CMD[@]}" -eq 0 ]; then
        return 1
    fi
    "${SHIELD_CMD[@]}" "$@"
}

if [ "${#SHIELD_CMD[@]}" -gt 0 ]; then
    log "ProjectR-Shield: ${SHIELD_CMD[*]}"
    shield_run verify-config || die "ProjectR-Shield verify-config failed."
else
    log "WARNING: ProjectR-Shield CLI and cargo are unavailable; plans and Root CA use fallback generation."
fi

# ---------------------------------------------------------------------------
# 2. Root CA + plan/hosts helpers
# ---------------------------------------------------------------------------

rm -rf "$STAGING"
mkdir -p "$STAGING/ca" "$DIST"

if ! shield_run gen-ca "$STAGING/ca" >/dev/null 2>&1 || [ ! -f "$STAGING/ca/ProjectR_RootCA.crt" ]; then
    log "Falling back to openssl for Root CA generation"
    openssl req -x509 -newkey rsa:2048 -nodes \
        -keyout "$STAGING/ca/ProjectR_RootCA.key" \
        -out "$STAGING/ca/ProjectR_RootCA.crt" \
        -days 825 -subj "/CN=ProjectR Local Root CA/O=Project R" >/dev/null 2>&1 \
        || die "Root CA generation failed (ProjectR-Shield gen-ca and openssl)."
fi
ROOT_CA="$STAGING/ca/ProjectR_RootCA.crt"
[ -s "$ROOT_CA" ] || die "Root CA file is empty: $ROOT_CA"
log "Root CA generated (public certificate is bundled; private key stays in staging and is removed)"

emit_plan() { # target outfile
    local target="$1" out="$2"
    mkdir -p "$(dirname "$out")"
    if [ "${#SHIELD_CMD[@]}" -gt 0 ] && shield_run plan "$target" --lan-ip "$LAN_IP" >"$out" 2>/dev/null && [ -s "$out" ]; then
        return 0
    fi
    log "WARNING: ProjectR-Shield plan failed for $target; writing minimal fallback plan"
    python3 - "$target" "$out" "$LAN_IP" <<'PY'
import json, sys
target, out, ip = sys.argv[1], sys.argv[2], sys.argv[3]
hosts = [".ol.epicgames.com", ".epicgames.dev", ".epicgames.com", ".fortnite.com", ".unrealengine.com"]
out_ip = ["ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com",
          "lightswitch.ol.epicgames.com", "fortnite-public-service-prod11.ol.epicgames.com",
          "friends-public-service-prod06.ol.epicgames.com", "party-public-service-prod02.ol.epicgames.com"]
plan = {
    "target": target, "platform": target, "lanIp": ip,
    "backendBase": f"http://{ip}:3551", "xmppWs": f"ws://{ip}:3552",
    "adminUrl": f"http://{ip}:3553", "gameServerUdp": f"{ip}:7777",
    "dnsOverrides": [{"host": h, "ip": ip} for h in out_ip],
    "rootCaFile": "ProjectR_RootCA.crt",
    "fallback": True,
}
with open(out, "w") as f:
    json.dump(plan, f, indent=2)
    f.write("\n")
PY
}

emit_hosts() { # outfile
    local out="$1"
    if [ "${#SHIELD_CMD[@]}" -gt 0 ] && shield_run hosts --lan-ip "$LAN_IP" >"$out" 2>/dev/null && [ -s "$out" ]; then
        return 0
    fi
    log "WARNING: ProjectR-Shield hosts failed; writing fallback hosts list"
    python3 - "$out" "$LAN_IP" <<'PY'
import sys
out, ip = sys.argv[1], sys.argv[2]
hosts = ["ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com",
         "lightswitch.ol.epicgames.com", "account-public-service-prod03.ol.epicgames.com",
         "fortnite-public-service-prod11.ol.epicgames.com", "friends-public-service-prod06.ol.epicgames.com",
         "party-public-service-prod02.ol.epicgames.com", "matchmaking-public-service-prod19.ol.epicgames.com",
         "dataservice-public-service-live.ol.epicgames.com", "content-service-live.ol.epicgames.com",
         "launcher-public-service-prod06.ol.epicgames.com", "presence-public-service-prod06.ol.epicgames.com",
         "stats-public-service-prod03.ol.epicgames.com", "xmpp-service-prod.ol.epicgames.com"]
with open(out, "w") as f:
    for h in hosts:
        f.write(f"{ip}\t{h}\n")
PY
}

# ---------------------------------------------------------------------------
# 3. Shared bundle pieces
# ---------------------------------------------------------------------------

bundle_common() { # dir target
    local dir="$1" target="$2"
    mkdir -p "$dir"
    cp -f "$ROOT/ProjectR.toml" "$dir/ProjectR.toml"
    cp -f "$ROOT/projectr_anticheat.toml" "$dir/projectr_anticheat.toml"
    if [ -f "$ROOT/scripts/start_host.ps1" ]; then
        mkdir -p "$dir/scripts"
        cp -f "$ROOT/scripts/start_host.ps1" "$dir/start_host.ps1"
        cp -f "$ROOT/scripts/start_host.ps1" "$dir/scripts/start_host.ps1"
    fi
    cp -f "$ROOT_CA" "$dir/ProjectR_RootCA.crt"
    emit_plan "$target" "$dir/connection-plan.json"
    if [ -d "$ROOT/version-packs" ]; then
        mkdir -p "$dir/version-packs"
        cp -f "$ROOT"/version-packs/*.json "$dir/version-packs/" 2>/dev/null || true
        [ -f "$ROOT/version-packs/README.md" ] && cp -f "$ROOT/version-packs/README.md" "$dir/version-packs/README.md"
    fi
}

write_readme() { # dir title target binaries_block extras_block
    local dir="$1" title="$2" target="$3" binaries="$4" extras="$5"
    {
        printf 'Project R - %s\n' "$title"
        printf '============================================================\n'
        printf 'Target platform: %s\n' "$target"
        printf 'LAN IP used in plans: %s\n\n' "$LAN_IP"
        printf 'INCLUDED IN EVERY BUNDLE\n'
        printf -- '- ProjectR.toml              (backend, performance, orchestrator, bridge, anticheat settings)\n'
        printf -- '- projectr_anticheat.toml    (cross-platform anti-cheat lists and thresholds; never blocks platforms or hardware)\n'
        printf -- '- ProjectR_RootCA.crt        (local Root CA for the DNS/HTTPS bridge; private key is not bundled)\n'
        printf -- '- connection-plan.json       (per-platform connection plan generated by ProjectR-Shield)\n'
        printf -- '- version-packs/             (one JSON data pack per supported build; add <version>.json for a new season)\n\n'
        printf 'BINARIES AND RUNTIME FILES\n'
        printf '%s' "$binaries"
        printf '\nEXTRA NOTES\n'
        printf '%s' "$extras"
        printf '\nPORTS AND ENDPOINTS (defaults)\n'
        printf -- '- HTTP/EOS API:      http://%s:3551   (change http_eos_port in ProjectR.toml)\n' "$LAN_IP"
        printf -- '- XMPP WebSocket:    ws://%s:3552     (party, friends, presence)\n' "$LAN_IP"
        printf -- '- Admin API:         http://127.0.0.1:3553 (loopback only; web dashboard at /admin)\n'
        printf -- '- Game server UDP:   %s:7777 and up  (one dynamic port per custom match)\n' "$LAN_IP"
        printf -- '- Console bridge:    UDP 53, TCP 80, TCP 443 (only when [bridge] enabled = true)\n\n'
        printf 'ADMIN DASHBOARD\n'
        printf -- '- URL:   http://127.0.0.1:3553/admin\n'
        printf -- '- Token: set PROJECTR_ADMIN_TOKEN before starting the backend. When unset, the\n'
        printf -- '         backend generates a token on first start and prints it in the log.\n'
        printf -- '- Shows: active servers, online players, .prdemo replay viewer, manual bans,\n'
        printf -- '         V-Bucks/cosmetic grants, live events, shop and quests. Cross-platform anti-cheat checks cheat signals only.\n\n'
        printf 'BRIDGE NOTE\n'
        printf -- '- [bridge] in ProjectR.toml is disabled by default for loopback-only PCs.\n'
        printf -- '- For Xbox Dev Mode, PS4/PS5, iOS and Android, enable [bridge] with lan_ip set to the host LAN IP.\n'
        printf -- '  The bridge answers Epic DNS names locally and terminates HTTPS with a leaf\n'
        printf -- '  certificate signed by ProjectR_RootCA.crt. Ports 53/80/443 need elevated rights.\n\n'
        printf 'VERIFICATION\n'
        printf -- '- Bundles were assembled by build_release.sh. Windows DLLs are never fabricated.\n'
        printf -- '- Real console, Mac, and Steam Deck hardware were not available in the build\n'
        printf -- '  environment. Check files and notes above for what this bundle contains.\n'
    } >"$dir/README-BUNDLE.txt"
}

# ---------------------------------------------------------------------------
# 4. Windows PC & Handheld bundle
# ---------------------------------------------------------------------------

if want_bundle windows; then

WIN="$STAGING/ProjectR-Windows-PC-Handheld"
bundle_common "$WIN" "windows_pc_handheld"
win_bins=""
for name in ProjectR-Launcher ProjectR-Backend ProjectR-Bot ProjectR-Shield; do
    src="$(find_exe "$name" || true)"
    if [ -n "$src" ]; then
        cp -f "$src" "$WIN/$name.exe"
        win_bins+="- $name.exe (copied from $(rel "$src"))"$'\n'
    else
        win_bins+="- $name.exe: NOT INCLUDED (no Windows .exe on this host; build with cargo on Windows or place it in release_bin/)"$'\n'
    fi
done
for dll in ProjectR_Hook.dll ProjectR_GS.dll; do
    src="$(find_dll "$dll" || true)"
    if [ -n "$src" ]; then
        cp -f "$src" "$WIN/$dll"
        win_bins+="- $dll (copied from $(rel "$src"))"$'\n'
    else
        win_bins+="- $dll: NOT INCLUDED (MSVC build from project-r-hook / project-r-gameserver, or place it in release_bin/)"$'\n'
    fi
done
bp="$(find_exe project-r-backporter || true)"
if [ -n "$bp" ]; then
    cp -f "$bp" "$WIN/project-r-backporter.exe"
    win_bins+="- project-r-backporter.exe (copied from $(rel "$bp")); optional Backport Studio helper"$'\n'
fi
e2e="$(find_exe ProjectR-E2E || true)"
if [ -n "$e2e" ]; then
    cp -f "$e2e" "$WIN/ProjectR-E2E.exe"
    win_bins+="- ProjectR-E2E.exe (copied from $(rel "$e2e")); optional offline self-test runner"$'\n'
fi
{
    printf '%s\r\n' '@echo off'
    printf '%s\r\n' 'setlocal'
    printf '%s\r\n' 'cd /d "%~dp0"'
    printf '%s\r\n' 'set "PROJECTR_PERF_PROFILE=auto"'
    printf '%s\r\n' 'if not exist "ProjectR-Backend.exe" ('
    printf '%s\r\n' '  echo ProjectR-Backend.exe is missing from this folder.'
    printf '%s\r\n' '  echo This bundle was built without Windows binaries. On Windows, run build_release.ps1'
    printf '%s\r\n' '  echo from the repository, or copy the .exe and .dll files into this folder.'
    printf '%s\r\n' '  echo See README-BUNDLE.txt and WINDOWS-NOTES.md.'
    printf '%s\r\n' '  pause'
    printf '%s\r\n' '  exit /b 1'
    printf '%s\r\n' ')'
    printf '%s\r\n' 'start "" /B "ProjectR-Backend.exe"'
    printf '%s\r\n' 'ping -n 2 127.0.0.1 >nul'
    printf '%s\r\n' 'if exist "ProjectR-Launcher.exe" ('
    printf '%s\r\n' '  start "" "ProjectR-Launcher.exe"'
    printf '%s\r\n' ') else ('
    printf '%s\r\n' '  echo ProjectR-Launcher.exe is missing. Start the game manually.'
    printf '%s\r\n' '  pause'
    printf '%s\r\n' ')'
    printf '%s\r\n' 'endlocal'
} >"$WIN/Launch-ProjectR.bat"
python3 - "$ROOT/installers/Install-ProjectR.bat" "$WIN/Install-ProjectR.bat" <<'PY'
import sys
data = open(sys.argv[1], "rb").read().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
open(sys.argv[2], "wb").write(data)
PY
cp -f "$ROOT/installers/install-root-ca.ps1" "$WIN/install-root-ca.ps1"
cp -f "$ROOT/installers/Install-ProjectR-Prereqs.ps1" "$WIN/Install-ProjectR-Prereqs.ps1"
cp -f "$ROOT/installers/Install-ProjectR-Sprites.ps1" "$WIN/Install-ProjectR-Sprites.ps1"
python3 - "$ROOT/installers/Install-ProjectR-Cert.bat" "$WIN/Install-ProjectR-Cert.bat" <<'PY'
import sys
data = open(sys.argv[1], "rb").read().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
open(sys.argv[2], "wb").write(data)
PY
cp -f "$ROOT/packaging/windows/WINDOWS-NOTES.md" "$WIN/WINDOWS-NOTES.md"
cp -f "$ROOT/packaging/cloud/CLOUD-GAMING-PCS.md" "$WIN/CLOUD-GAMING-PCS.md"
write_readme "$WIN" "Windows PC & Handheld (x86_64)" "windows_pc_handheld" "$win_bins" \
"$(printf -- '- Easiest setup: extract this zip, then double-click Install-ProjectR.bat (installs to %%LOCALAPPDATA%%\\Programs\\Project R and creates Desktop + Start Menu shortcuts) or Launch-ProjectR.bat (runs in place).\n- Launch-ProjectR.bat checks for ProjectR-Backend.exe, starts it in the background, waits, then starts ProjectR-Launcher.exe with PROJECTR_PERF_PROFILE=auto.\n- Install-ProjectR-Cert.bat (optional) trusts ProjectR_RootCA.crt for the LAN HTTPS bridge. Local loopback play does not need it.\n- Install-ProjectR-Prereqs.ps1 checks or installs the Microsoft VC++ runtime, .NET Desktop Runtime 10 and DirectX when present in the bundle.\n- Covers desktops, gaming laptops, ROG Ally, Legion Go, and MSI Claw (x86_64).\n- A bundle built on Linux has no .exe or .dll files. On Windows run build_release.ps1 -LanIp <LAN IP> to produce ProjectR-Launcher.exe, ProjectR-Backend.exe, ProjectR-Bot.exe, ProjectR-Shield.exe, ProjectR_Hook.dll, ProjectR_GS.dll and ProjectR-E2E.exe, or copy those files from release_bin\\ into this bundle.\n- See WINDOWS-NOTES.md.\n')"
(cd "$STAGING" && zip -qr "$DIST/ProjectR-Windows-PC-Handheld.zip" "ProjectR-Windows-PC-Handheld")
log "Built dist/ProjectR-Windows-PC-Handheld.zip"

fi # windows

# ---------------------------------------------------------------------------
# 5. Linux & Steam Deck bundle
# ---------------------------------------------------------------------------

if want_bundle linux; then

LINUX="$STAGING/ProjectR-Linux-SteamDeck"
bundle_common "$LINUX" "linux_steam_deck"
linux_bins=""
for name in ProjectR-Backend ProjectR-Bot ProjectR-Launcher ProjectR-Shield; do
    src="$(find_bin "$name" || true)"
    if [ -n "$src" ]; then
        cp -f "$src" "$LINUX/$name"
        chmod +x "$LINUX/$name"
        if [ "${src#*/debug/}" != "$src" ]; then
            linux_bins+="- $name (debug build copied from $(rel "$src"); run build_release.sh without PROJECTR_SKIP_RUST for release binaries)"$'\n'
        else
            linux_bins+="- $name (release build copied from $(rel "$src"))"$'\n'
        fi
    else
        case "$name" in
            ProjectR-Launcher) linux_bins+="- $name: not included (optional GUI launcher; build with PROJECTR_BUILD_LAUNCHER=1)"$'\n' ;;
            *) linux_bins+="- $name: NOT INCLUDED (not found in target/release or target/debug)"$'\n' ;;
        esac
    fi
done
cat >"$LINUX/launch-steamdeck.sh" <<'EOF'
#!/usr/bin/env bash
# Project R - Linux / Steam Deck launcher helper.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"

export WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b"
export PROJECTR_PLATFORM=linux_steam_deck
export PROJECTR_PERF_PROFILE="${PROJECTR_PERF_PROFILE:-auto}"

echo "Steam launch options (Fortnite > Properties > Launch Options):"
echo 'WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b" PROJECTR_PLATFORM=linux_steam_deck PROJECTR_PERF_PROFILE=auto %command% -saveddirsuffix=ProjectR -epicportal -skippatchcheck'
echo
echo "Environment for this session:"
echo "  WINEDLLOVERRIDES=$WINEDLLOVERRIDES"
echo "  PROJECTR_PLATFORM=$PROJECTR_PLATFORM"
echo "  PROJECTR_PERF_PROFILE=$PROJECTR_PERF_PROFILE"

if [ -x "./ProjectR-Backend" ]; then
    if [ -z "${PROJECTR_BACKEND_URL:-}" ]; then
        nohup ./ProjectR-Backend >"${PROJECTR_BACKEND_LOG:-/tmp/projectr-backend.log}" 2>&1 &
        echo "ProjectR-Backend started (log: ${PROJECTR_BACKEND_LOG:-/tmp/projectr-backend.log})"
    else
        echo "PROJECTR_BACKEND_URL is set; using the remote backend at $PROJECTR_BACKEND_URL"
    fi
else
    echo "ProjectR-Backend is not included in this bundle; run the backend on another LAN machine."
fi

if [ -x "./ProjectR-Launcher" ] && [ -z "${PROJECTR_NO_LAUNCHER:-}" ]; then
    exec ./ProjectR-Launcher
fi
echo "Start the game through Proton with the launch options shown above."
EOF
chmod +x "$LINUX/launch-steamdeck.sh"
cp -f "$ROOT/installers/install-projectr.sh" "$LINUX/install-projectr.sh"
chmod +x "$LINUX/install-projectr.sh"
cp -f "$ROOT/packaging/linux/STEAM-DECK-NOTES.md" "$LINUX/STEAM-DECK-NOTES.md"
write_readme "$LINUX" "Linux & Steam Deck (x86_64, Proton/Wine)" "linux_steam_deck" "$linux_bins" \
"$(printf -- '- Easiest setup: extract, then run bash install-projectr.sh (installs to ~/.local/share/ProjectR, adds a menu entry, starts the launcher when present) or run ./launch-steamdeck.sh directly.\n- launch-steamdeck.sh sets WINEDLLOVERRIDES, PROJECTR_PLATFORM=linux_steam_deck, and PROJECTR_PERF_PROFILE=auto, then starts the backend and optional launcher.\n- Steam launch option line is printed by the script and listed in STEAM-DECK-NOTES.md.\n- Anti-cheat is cross-platform and never blocks Linux, Steam Deck, Wine/Proton, DXVK, VKD3D-Proton or gamescope; it only flags injected cheat modules or impossible gameplay.\n- Windows DLLs (ProjectR_Hook.dll, ProjectR_GS.dll) are copied into the game prefix by the user; they are not part of this Linux archive unless placed in the Windows bundle.\n')"
tar -czf "$DIST/ProjectR-Linux-SteamDeck.tar.gz" -C "$STAGING" "ProjectR-Linux-SteamDeck"
log "Built dist/ProjectR-Linux-SteamDeck.tar.gz"

fi # linux

# ---------------------------------------------------------------------------
# 6. macOS bundle (Apple Silicon M1-M6+ or Intel)
# ---------------------------------------------------------------------------

MAC_SLUG="ProjectR-Mac-AppleSilicon"
MAC_PLATFORM="mac_apple_silicon"
MAC_TARGET_LABEL="mac_apple_silicon (Apple Silicon arm64, M1-M6+)"
MAC_ARCH="${PROJECTR_MAC_ARCH:-}"
if [ -z "$MAC_ARCH" ]; then
    if [ "$HOST_OS" = "Darwin" ]; then
        case "$(uname -m)" in
            x86_64|amd64) MAC_ARCH="intel" ;;
            *) MAC_ARCH="arm64" ;;
        esac
    else
        MAC_ARCH="arm64"
    fi
fi
case "$MAC_ARCH" in
    intel|x86_64|amd64)
        MAC_ARCH="intel"
        MAC_SLUG="ProjectR-Mac-Intel"
        MAC_TITLE="Intel Mac (x86_64, CrossOver / Wine)"
        MAC_PLATFORM="mac_intel"
        MAC_TARGET_LABEL="mac_intel (Intel x86_64, CrossOver / Wine)"
        ;;
    *)
        MAC_ARCH="arm64"
        MAC_SLUG="ProjectR-Mac-AppleSilicon"
        MAC_TITLE="Apple Silicon Mac (M1-M6+, CrossOver / GPTK / Rosetta 2)"
        ;;
esac

if want_bundle macos; then

MAC="$STAGING/$MAC_SLUG"
bundle_common "$MAC" "$MAC_PLATFORM"
mac_bins=""
for name in ProjectR-Backend ProjectR-Bot ProjectR-Launcher ProjectR-Shield; do
    src="$(find_mac_bin "$name" || true)"
    if [ -n "$src" ]; then
        cp -f "$src" "$MAC/$name"
        chmod +x "$MAC/$name"
        mac_bins+="- $name (macOS binary from $(rel "$src"))"$'\n'
    else
        mac_bins+="- $name: NOT INCLUDED (no macOS Mach-O binary in release_bin/mac; build the Rust workspace on macOS or run the backend on a LAN machine)"$'\n'
    fi
done
cat >"$MAC/launch-crossover.sh" <<'EOF'
#!/usr/bin/env bash
# Project R - macOS launcher helper for CrossOver / GPTK / Rosetta 2 (Apple Silicon and Intel).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

GAME="${1:-${PROJECTR_GAME_EXE:-}}"
if [ -z "$GAME" ] || [ ! -x "$GAME" ]; then
    echo "ProjectR launch helper - CrossOver / GPTK / Rosetta 2"
    echo
    echo "Usage: ./launch-crossover.sh <path-to-ProjectRClient-Win64-Shipping.exe>"
    echo "   or: PROJECTR_GAME_EXE=/path/to/exe ./launch-crossover.sh"
    echo
    echo "Steps:"
    echo "  1. Install CrossOver (or the Game Porting Toolkit on Apple Silicon Macs, M1-M6+)."
    echo "  2. Patch your bottle: ./patch-crossover-bottle.sh --bottle \"\$HOME/Library/Application Support/CrossOver/Bottles/ProjectR\""
    echo "  3. Start a backend on 127.0.0.1:3551 or set PROJECTR_BACKEND_URL=http://<lan-ip>:3551."
    echo "  4. Run this script with the path to your Fortnite Windows executable inside the bottle."
    if [ -n "$GAME" ]; then
        echo
        echo "The given game path is not executable: $GAME"
    fi
    exit 1
fi

export WINEDLLOVERRIDES="${WINEDLLOVERRIDES:-ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b}"
export PROJECTR_PLATFORM=__PROJECTR_MAC_PLATFORM__
export PROJECTR_PERF_PROFILE="${PROJECTR_PERF_PROFILE:-auto}"
export CX_BOTTLE="${CX_BOTTLE:-ProjectR}"
BACKEND_URL="${PROJECTR_BACKEND_URL:-http://127.0.0.1:3551}"
ARGS=(-epicportal -skippatchcheck -saveddirsuffix=ProjectR "-projectr-backend=${BACKEND_URL}")

if [ -n "${PROJECTR_CROSSOVER_BIN:-}" ] && [ -x "${PROJECTR_CROSSOVER_BIN}" ]; then
    exec "${PROJECTR_CROSSOVER_BIN}" "$GAME" "${ARGS[@]}"
fi

CANDIDATES=(
    "/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wine"
    "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/bin/wine64"
    "/usr/local/bin/wine64"
    "/opt/homebrew/bin/wine64"
)
if command -v wine64 >/dev/null 2>&1; then
    CANDIDATES+=("$(command -v wine64)")
fi
for WINE in "${CANDIDATES[@]}"; do
    if [ -n "$WINE" ] && [ -x "$WINE" ]; then
        echo "Launching through: $WINE"
        exec "$WINE" "$GAME" "${ARGS[@]}"
    fi
done

echo "No CrossOver / GPTK wine loader was found."
echo "Install CrossOver or GPTK, or set PROJECTR_CROSSOVER_BIN to your wine loader."
exit 1
EOF
cat >"$MAC/patch-crossover-bottle.sh" <<'EOF'
#!/usr/bin/env bash
# Project R - CrossOver bottle patcher (Apple Silicon and Intel).
# Usage: ./patch-crossover-bottle.sh [--bottle <bottle-path>]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

BOTTLE=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --bottle)
            [ "$#" -ge 2 ] || { echo "Missing value for --bottle" >&2; exit 2; }
            BOTTLE="$2"
            shift 2
            ;;
        -h|--help)
            echo "Usage: ./patch-crossover-bottle.sh --bottle <path-to-CrossOver-bottle>"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

if [ -z "$BOTTLE" ]; then
    echo "Usage: ./patch-crossover-bottle.sh --bottle <path-to-CrossOver-bottle>"
    echo "Typical default: \"$HOME/Library/Application Support/CrossOver/Bottles/ProjectR\""
    exit 2
fi
if [ ! -d "$BOTTLE" ]; then
    echo "Bottle directory not found: $BOTTLE" >&2
    exit 1
fi

mkdir -p "$BOTTLE/etc/ssl/certs"
cp -f "$HERE/ProjectR_RootCA.crt" "$BOTTLE/etc/ssl/certs/ProjectR_RootCA.crt"

ENV_FILE="$BOTTLE/projectr-bottle-env.sh"
cat >"$ENV_FILE" <<ENVEOF
# Generated by Project R patch-crossover-bottle.sh
export WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b"
export PROJECTR_PLATFORM=__PROJECTR_MAC_PLATFORM__
export PROJECTR_PERF_PROFILE=auto
export CX_BOTTLE="ProjectR"
ENVEOF

echo "Bottle patched: $BOTTLE"
echo "  - Root CA copied to: $BOTTLE/etc/ssl/certs/ProjectR_RootCA.crt"
echo "  - Environment file written to: $ENV_FILE"
echo "Source it before launching:  source \"$ENV_FILE\""
echo "Note: CrossOver keeps bottle settings in its own UI. The env file and the"
echo "certificate copy are managed files; launch-crossover.sh also sets these env vars."
EOF
for mac_script in "$MAC/launch-crossover.sh" "$MAC/patch-crossover-bottle.sh"; do
    sed "s/__PROJECTR_MAC_PLATFORM__/$MAC_PLATFORM/g" "$mac_script" >"$mac_script.tmp"
    mv -f "$mac_script.tmp" "$mac_script"
    chmod +x "$mac_script"
done
cp -f "$ROOT/installers/Install-ProjectR.command" "$MAC/Install-ProjectR.command"
chmod +x "$MAC/Install-ProjectR.command"
cp -f "$ROOT/packaging/mac/CROSSOVER-NOTES.md" "$MAC/CROSSOVER-NOTES.md"
write_readme "$MAC" "$MAC_TITLE" "$MAC_TARGET_LABEL" "$mac_bins" \
"$(printf -- '- Easiest setup: extract, then run ./Install-ProjectR.command (copies files to ~/Applications/Project R, clears quarantine and prints the next steps) or use the files in this folder directly.\n- launch-crossover.sh runs the game through CrossOver/GPTK wine64 with -saveddirsuffix=ProjectR, or prints setup steps when the game path or loader is missing.\n- patch-crossover-bottle.sh --bottle <path> writes projectr-bottle-env.sh and copies ProjectR_RootCA.crt into the bottle etc/ssl/certs/.\n- Build the Rust workspace on macOS (cargo build --release --workspace) to get native ProjectR-Backend, ProjectR-Bot, ProjectR-Launcher and ProjectR-Shield binaries; a zip built on Linux/Windows has scripts only.\n- Anti-cheat is cross-platform: it only flags injected cheat modules or impossible gameplay and never blocks Linux, Wine/Proton, macOS/CrossOver/GPTK/Rosetta, virtual machines or any hardware.\n- See CROSSOVER-NOTES.md.\n')"
(cd "$STAGING" && zip -qr "$DIST/$MAC_SLUG.zip" "$MAC_SLUG")
log "Built dist/$MAC_SLUG.zip ($MAC_ARCH)"
if [ "$HOST_OS" = "Darwin" ]; then
    bash "$ROOT/installers/sign-macos-bundle.sh" "$DIST/$MAC_SLUG.zip" || die "macOS signing/notarization failed."
fi

fi # macos

if want_bundle utilities; then

# ---------------------------------------------------------------------------
# 7. Xbox Dev Mode bundle
# ---------------------------------------------------------------------------

XBOX="$STAGING/ProjectR-Xbox-DevMode"
bundle_common "$XBOX" "xbox_dev_mode"
emit_hosts "$XBOX/hosts.txt"
cat >"$XBOX/bridge-config.toml" <<EOF
# Project R LAN DNS + HTTPS bridge settings for Xbox Dev Mode.
# Merge this [bridge] section into ProjectR.toml on the host PC, then start
# ProjectR-Backend with Administrator rights (ports 53/80/443 are privileged).
[bridge]
enabled = true
bind_address = "0.0.0.0"
lan_ip = "$LAN_IP"
dns_port = 53
http_port = 80
https_port = 443
upstream_dns = "1.1.1.1:53"
cert_dir = "./ProjectR_Data/bridge"
EOF
cp -f "$ROOT/packaging/xbox/DEV-MODE-GUIDE.md" "$XBOX/DEV-MODE-GUIDE.md"
xbox_extras="$(printf -- '- bridge-config.toml enables the LAN DNS + HTTPS bridge with lan_ip = %s.\n- hosts.txt lists the Epic domains redirected to the host (DNS matches the full suffix list).\n- DEV-MODE-GUIDE.md covers Dev Mode certificate trust, console DNS settings, bridge ports and verification commands.\n- Anti-cheat heartbeat checks run server-side for Xbox/UWP/GDK; no module list is needed and the console is never blocked for its platform.\n' "$LAN_IP")"
write_readme "$XBOX" "Xbox One / Series X|S (Dev Mode UWP/GDK)" "xbox_dev_mode" \
"$(printf -- '- No executable is included in this bundle. It contains network configuration, the Root CA, and documentation for the console client.\n- The backend runs on the host PC (ProjectR-Backend.exe, built on Windows).\n')" \
"$xbox_extras"
(cd "$STAGING" && zip -qr "$DIST/ProjectR-Xbox-DevMode.zip" "ProjectR-Xbox-DevMode")
log "Built dist/ProjectR-Xbox-DevMode.zip"

# ---------------------------------------------------------------------------
# 8. PS4 / PS5 jailbroken bundle
# ---------------------------------------------------------------------------

PS="$STAGING/ProjectR-PS4-PS5-JB"
bundle_common "$PS" "ps4_ps5_jb"
emit_hosts "$PS/hosts.txt"
mkdir -p "$PS/payload"
cp -f "$ROOT/tools/ps-payload/url_redirector.c" "$PS/payload/url_redirector.c"
cp -f "$ROOT/tools/ps-payload/build_payload.sh" "$PS/payload/build_payload.sh"
chmod +x "$PS/payload/build_payload.sh"
log "Building URL redirector payload into PS bundle staging"
bash "$ROOT/tools/ps-payload/build_payload.sh" "$PS/payload" || die "Payload build failed."
[ -f "$PS/payload/url_redirector.elf" ] || die "Payload ELF was not produced."
chmod +x "$PS/payload/url_redirector.elf"
python3 - "$PS/connection-plan.json" "$PS/ps-proxy.json" "$LAN_IP" <<'PY'
import json, sys
plan_path, out_path, ip = sys.argv[1], sys.argv[2], sys.argv[3]
try:
    plan = json.load(open(plan_path))
except Exception:
    plan = {}
overrides = plan.get("dnsOverrides") or [{"host": h, "ip": ip} for h in [
    "ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com",
    "lightswitch.ol.epicgames.com", "fortnite-public-service-prod11.ol.epicgames.com"]]
out = {
    "lanIp": ip,
    "dnsPort": 53,
    "httpPort": 80,
    "httpsPort": 443,
    "backendBase": plan.get("backendBase", f"http://{ip}:3551"),
    "dnsOverrides": overrides,
    "rootCaFile": "ProjectR_RootCA.crt",
    "payload": "payload/url_redirector.elf",
    "payloadConfig": f"backend={ip}:3551",
    "notes": f"Set console DNS to {ip} or HTTP proxy to {ip}:80. Trust ProjectR_RootCA.crt. payload/url_redirector.elf is the host/reference ELF unless rebuilt with an Orbis/Prospero toolchain; see INSTALL-PS4-PS5-JB.md."
}
with open(out_path, "w") as f:
    json.dump(out, f, indent=2)
    f.write("\n")
PY
cp -f "$ROOT/packaging/ps/INSTALL-PS4-PS5-JB.md" "$PS/INSTALL-PS4-PS5-JB.md"
ps_extras="$(printf -- '- ps-proxy.json: lanIp = %s, DNS 53, HTTP 80, HTTPS 443, Epic DNS overrides, and setup notes.\n- hosts.txt: Epic hostnames redirected to %s.\n- payload/: url_redirector.c, build_payload.sh, and url_redirector.elf.\n- INSTALL-PS4-PS5-JB.md: DNS/proxy steps, Root CA trust-store note, payload usage, and honest limits.\n- The bundled url_redirector.elf is a host/reference ELF when no Orbis/Prospero toolchain is installed. It is NOT a PS4/PS5 executable and contains no firmware offsets; rebuild with a matching homebrew SDK for real hardware.\n- Anti-cheat heartbeat checks run server-side for PlayStation; no module list is needed and the console is never blocked for its platform.\n' "$LAN_IP" "$LAN_IP")"
write_readme "$PS" "PS4 (Orbis) / PS5 (Prospero) Jailbroken" "ps4_ps5_jb" \
"$(printf -- '- No console executable is included other than payload/url_redirector.elf (see notes).\n- The backend runs on the host PC or Mac on the same LAN.\n')" \
"$ps_extras"
(cd "$STAGING" && zip -qr "$DIST/ProjectR-PS4-PS5-JB.zip" "ProjectR-PS4-PS5-JB")
log "Built dist/ProjectR-PS4-PS5-JB.zip"

# ---------------------------------------------------------------------------
# 9. iOS (iPhone / iPad) bundle
# ---------------------------------------------------------------------------

IOS="$STAGING/ProjectR-iOS-iPhone-iPad"
bundle_common "$IOS" "ios"
emit_hosts "$IOS/hosts.txt"
cp -f "$ROOT/installers/patch_ios_ipa.py" "$IOS/patch_ios_ipa.py"
python3 - "$IOS" "$LAN_IP" <<'PY'
import json, os, sys
out_dir, ip = sys.argv[1], sys.argv[2]
os.makedirs(out_dir, exist_ok=True)
with open(os.path.join(out_dir, "ue4commandline.txt"), "w") as f:
    f.write("../../../FortniteGame/FortniteGame.uproject -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version=3.5\n")
try:
    plan = json.load(open(os.path.join(out_dir, "connection-plan.json")))
except Exception:
    plan = {}
overrides = plan.get("dnsOverrides") or [{"host": h, "ip": ip} for h in ["ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com"]]
out = {
    "platform": "ios",
    "lanIp": ip,
    "dnsPort": 53,
    "httpPort": 80,
    "httpsPort": 443,
    "backendBase": plan.get("backendBase", f"http://{ip}:3551"),
    "xmppWs": plan.get("xmppWs", f"ws://{ip}:3552"),
    "gameServerUdp": plan.get("gameServerUdp", f"{ip}:7777"),
    "dnsOverrides": overrides,
    "rootCaFile": "ProjectR_RootCA.crt",
    "bundleIdentifier": "com.epicgames.FortniteGame",
    "builds": "OT1 - 44.10 (any supported build; v3.5 is the common example)",
    "notes": f"Patch a decrypted .ipa with patch_ios_ipa.py <in.ipa> <out.ipa> <version>, sign it with your own certificate, install ProjectR_RootCA.crt on the device, and point Wi-Fi proxy/DNS at {ip}. See INSTALL-IOS.md."
}
with open(os.path.join(out_dir, "ios-proxy.json"), "w") as f:
    json.dump(out, f, indent=2)
    f.write("\n")
PY
cp -f "$ROOT/packaging/ios/INSTALL-IOS.md" "$IOS/INSTALL-IOS.md"
ios_extras="$(printf -- '- ios-proxy.json: lanIp = %s, backend %s:3551, XMPP %s:3552, game server UDP %s:7777, Epic DNS overrides, bundle id, and setup notes.\n- hosts.txt: Epic hostnames redirected to %s.\n- patch_ios_ipa.py: adds the offline launch flags to ue4commandline.txt inside a decrypted .ipa for any supported build (OT1 - 44.10).\n- ue4commandline.txt: example offline launch flags for a v3.5 payload; pass your own build version to patch_ios_ipa.py.\n- INSTALL-IOS.md: patch, sign, Root CA trust, Wi-Fi proxy, OTA/USB sideload, and honest limits.\n- No Apple-signed app or .ipa is included. You supply and sign your own legally obtained build.\n- Anti-cheat heartbeat checks run server-side for iOS; no module list is needed and the device is never blocked for its platform or hardware.\n' "$LAN_IP" "$LAN_IP" "$LAN_IP" "$LAN_IP" "$LAN_IP")"
write_readme "$IOS" "iOS (iPhone / iPad — all supported builds via LAN Bridge)" "ios" \
"$(printf -- '- No executable is included in this bundle. It contains device configuration, the Root CA, the IPA patch script, and documentation.\n- The backend runs on the host PC, Mac, Linux machine, or Chromebook on the same Wi-Fi or private Tailscale network.\n')" \
"$ios_extras"
(cd "$STAGING" && zip -qr "$DIST/ProjectR-iOS-iPhone-iPad.zip" "ProjectR-iOS-iPhone-iPad")
log "Built dist/ProjectR-iOS-iPhone-iPad.zip"

# ---------------------------------------------------------------------------
# 10. Android bundle
# ---------------------------------------------------------------------------

ANDROID="$STAGING/ProjectR-Android-APK"
bundle_common "$ANDROID" "android"
emit_hosts "$ANDROID/hosts.txt"
cp -f "$ROOT/installers/patch_android_apk.py" "$ANDROID/patch_android_apk.py"
python3 - "$ANDROID" "$LAN_IP" <<'PY'
import json, os, sys
out_dir, ip = sys.argv[1], sys.argv[2]
os.makedirs(out_dir, exist_ok=True)
with open(os.path.join(out_dir, "UE4CommandLine.txt"), "w") as f:
    f.write("../../../FortniteGame/FortniteGame.uproject -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version=5.41\n")
try:
    plan = json.load(open(os.path.join(out_dir, "connection-plan.json")))
except Exception:
    plan = {}
overrides = plan.get("dnsOverrides") or [{"host": h, "ip": ip} for h in ["ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com"]]
out = {
    "platform": "android",
    "lanIp": ip,
    "dnsPort": 53,
    "httpPort": 80,
    "httpsPort": 443,
    "backendBase": plan.get("backendBase", f"http://{ip}:3551"),
    "xmppWs": plan.get("xmppWs", f"ws://{ip}:3552"),
    "gameServerUdp": plan.get("gameServerUdp", f"{ip}:7777"),
    "dnsOverrides": overrides,
    "rootCaFile": "ProjectR_RootCA.crt",
    "builds": "OT1 - 44.10 (any supported build; v5.41, v7.40, v8.51, v10.40, v12.61, v14.60 and v17.50 are common examples)",
    "notes": f"Patch a Fortnite Android .apk with patch_android_apk.py <in.apk> <out.apk> <version>, align and sign it with your own key, install ProjectR_RootCA.crt as a user CA, and point Wi-Fi proxy/DNS (or private Tailscale) at {ip}. See INSTALL-ANDROID.md."
}
with open(os.path.join(out_dir, "android-proxy.json"), "w") as f:
    json.dump(out, f, indent=2)
    f.write("\n")
PY
cp -f "$ROOT/packaging/android/INSTALL-ANDROID.md" "$ANDROID/INSTALL-ANDROID.md"
android_extras="$(printf -- '- android-proxy.json: lanIp = %s, backend %s:3551, XMPP %s:3552, game server UDP %s:7777, Epic DNS overrides, and setup notes.\n- hosts.txt: Epic hostnames redirected to %s.\n- patch_android_apk.py: adds assets/UE4CommandLine.txt with the offline launch flags for any supported build (OT1 - 44.10) and removes old signatures.\n- UE4CommandLine.txt: example launch flags for a v5.41 build; pass your own build version to patch_android_apk.py.\n- INSTALL-ANDROID.md: patch, zipalign/apksigner, Root CA trust, Wi-Fi/Tailscale bridge, and honest limits.\n- No signed APK or game files are included. You supply, patch, and sign your own legally obtained build.\n- Anti-cheat heartbeat checks run server-side for Android; no module list is needed and the device is never blocked for its platform or hardware.\n' "$LAN_IP" "$LAN_IP" "$LAN_IP" "$LAN_IP" "$LAN_IP")"
write_readme "$ANDROID" "Android (Phone / Tablet / Chromebook — all supported builds via LAN Bridge)" "android" \
"$(printf -- '- No executable is included in this bundle. It contains device configuration, the Root CA, the APK patch script, and documentation.\n- The backend runs on the host PC, Mac, Linux machine, or Chromebook on the same Wi-Fi or private Tailscale network.\n')" \
"$android_extras"
(cd "$STAGING" && zip -qr "$DIST/ProjectR-Android-APK.zip" "ProjectR-Android-APK")
log "Built dist/ProjectR-Android-APK.zip"

fi # utilities

# ---------------------------------------------------------------------------
# 11. Summary
# ---------------------------------------------------------------------------

ARCHIVES=()
if want_bundle windows; then ARCHIVES+=("$DIST/ProjectR-Windows-PC-Handheld.zip"); fi
if want_bundle linux; then ARCHIVES+=("$DIST/ProjectR-Linux-SteamDeck.tar.gz"); fi
if want_bundle macos; then ARCHIVES+=("$DIST/$MAC_SLUG.zip"); fi
if want_bundle utilities; then
    ARCHIVES+=(
        "$DIST/ProjectR-Xbox-DevMode.zip"
        "$DIST/ProjectR-PS4-PS5-JB.zip"
        "$DIST/ProjectR-iOS-iPhone-iPad.zip"
        "$DIST/ProjectR-Android-APK.zip"
    )
fi
log "Release bundles written to $DIST:"
for f in "${ARCHIVES[@]}"; do
    [ -f "$f" ] || die "Expected archive missing: $f"
    bytes="$(wc -c <"$f" | tr -d ' ')"
    printf '  %-46s %10s bytes\n' "$(basename "$f")" "$bytes"
done
log "Done."
