#!/usr/bin/env bash
# Project R - optional macOS codesign + notarization for
# dist/ProjectR-Mac-AppleSilicon.zip and dist/ProjectR-Mac-Intel.zip.
#
# Called by build_release.sh on macOS when signing secrets are set. On Linux
# or without a signing identity it prints a skip message and exits 0.
#
# Environment:
#   PROJECTR_MACOS_SIGN_IDENTITY      "Developer ID Application: ..." identity
#   PROJECTR_MACOS_CERT_P12_BASE64    optional base64 .p12 imported into a temp keychain
#   PROJECTR_MACOS_CERT_PASSWORD      password for the .p12
#   PROJECTR_MACOS_NOTARY_PROFILE     keychain profile for `xcrun notarytool`
#   PROJECTR_MACOS_NOTARY_APPLE_ID    alternative to the profile:
#   PROJECTR_MACOS_NOTARY_PASSWORD      Apple ID, app-specific password and team id
#   PROJECTR_MACOS_NOTARY_TEAM_ID
set -euo pipefail

ZIP="${1:-dist/ProjectR-Mac-AppleSilicon.zip}"
IDENTITY="${PROJECTR_MACOS_SIGN_IDENTITY:-}"
if [ -z "$IDENTITY" ]; then
    echo "[sign-macos] Code signing skipped: PROJECTR_MACOS_SIGN_IDENTITY is not set."
    exit 0
fi
if [ "$(uname -s)" != "Darwin" ]; then
    echo "[sign-macos] Code signing skipped: not running on macOS."
    exit 0
fi
for tool in codesign security zip unzip file; do
    command -v "$tool" >/dev/null 2>&1 || { echo "[sign-macos] ERROR: $tool not found." >&2; exit 1; }
done
[ -f "$ZIP" ] || { echo "[sign-macos] ERROR: $ZIP not found." >&2; exit 1; }
# Resolve the zip path now: the re-zip below runs after cd into a temp dir.
ZIP="$(cd "$(dirname "$ZIP")" && pwd)/$(basename "$ZIP")"

TMP="$(mktemp -d)"
KEYCHAIN=""
cleanup() {
    if [ -n "$KEYCHAIN" ]; then
        security delete-keychain "$KEYCHAIN" >/dev/null 2>&1 || true
    fi
    rm -rf "$TMP"
}
trap cleanup EXIT

if [ -n "${PROJECTR_MACOS_CERT_P12_BASE64:-}" ]; then
    P12="$TMP/cert.p12"
    if printf '%s' "$PROJECTR_MACOS_CERT_P12_BASE64" | base64 --decode >"$P12" 2>/dev/null; then
        :
    else
        printf '%s' "$PROJECTR_MACOS_CERT_P12_BASE64" | base64 -D >"$P12"
    fi
    KEYCHAIN="$TMP/signing.keychain-db"
    KEYCHAIN_PASS="$(openssl rand -hex 16)"
    security create-keychain -p "$KEYCHAIN_PASS" "$KEYCHAIN"
    security set-keychain-settings -lut 1800 "$KEYCHAIN"
    security unlock-keychain -p "$KEYCHAIN_PASS" "$KEYCHAIN"
    security import "$P12" -k "$KEYCHAIN" -P "${PROJECTR_MACOS_CERT_PASSWORD:-}" \
        -T /usr/bin/codesign -T /usr/bin/security >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASS" "$KEYCHAIN" >/dev/null
    EXISTING_KEYCHAINS="$(security list-keychains -d user | tr -d '"')"
    # shellcheck disable=SC2086
    security list-keychains -d user -s "$KEYCHAIN" $EXISTING_KEYCHAINS
fi

unzip -q "$ZIP" -d "$TMP"
ROOT_DIR="$(find "$TMP" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
if [ -z "$ROOT_DIR" ]; then
    echo "[sign-macos] ERROR: $ZIP does not contain a top-level bundle folder." >&2
    exit 1
fi

SIGNED=0
while IFS= read -r -d '' file; do
    if file "$file" | grep -q "Mach-O"; then
        codesign --force --options runtime --timestamp --sign "$IDENTITY" "$file"
        codesign --verify --strict "$file"
        echo "[sign-macos] signed ${file#"$TMP"/}"
        SIGNED=$((SIGNED + 1))
    fi
done < <(find "$ROOT_DIR" -type f -print0)

if [ "$SIGNED" -eq 0 ]; then
    echo "[sign-macos] WARNING: no Mach-O binaries were found in $ZIP; the bundle has no macOS executables to sign."
fi

rm -f "$ZIP"
(cd "$TMP" && zip -qr "$ZIP" "$(basename "$ROOT_DIR")")
echo "[sign-macos] Rebuilt $ZIP with $SIGNED signed file(s)."

NOTARY_ARGS=()
if [ -n "${PROJECTR_MACOS_NOTARY_PROFILE:-}" ]; then
    NOTARY_ARGS=(--keychain-profile "$PROJECTR_MACOS_NOTARY_PROFILE")
elif [ -n "${PROJECTR_MACOS_NOTARY_APPLE_ID:-}" ] && [ -n "${PROJECTR_MACOS_NOTARY_PASSWORD:-}" ] && [ -n "${PROJECTR_MACOS_NOTARY_TEAM_ID:-}" ]; then
    NOTARY_ARGS=(--apple-id "$PROJECTR_MACOS_NOTARY_APPLE_ID" --password "$PROJECTR_MACOS_NOTARY_PASSWORD" --team-id "$PROJECTR_MACOS_NOTARY_TEAM_ID")
fi
if [ "${#NOTARY_ARGS[@]}" -gt 0 ]; then
    if command -v xcrun >/dev/null 2>&1; then
        echo "[sign-macos] Submitting $ZIP to the Apple notary service (this can take several minutes)..."
        xcrun notarytool submit "$ZIP" "${NOTARY_ARGS[@]}" --wait
        echo "[sign-macos] Notarization finished. Notary tickets attach to .app/.pkg/.dmg; standalone CLI binaries in a zip are checked online by Gatekeeper."
    else
        echo "[sign-macos] WARNING: xcrun not found; notarization skipped." >&2
    fi
else
    echo "[sign-macos] Notarization skipped: set PROJECTR_MACOS_NOTARY_PROFILE (or the PROJECTR_MACOS_NOTARY_APPLE_ID/PASSWORD/TEAM_ID secrets)."
fi
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "macOS bundle signing: $SIGNED file(s) signed with identity '$IDENTITY'; notarization $([ "${#NOTARY_ARGS[@]}" -gt 0 ] && echo requested || echo skipped)." >>"$GITHUB_STEP_SUMMARY"
fi
