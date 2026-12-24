#!/usr/bin/env bash
# Project R - macOS installer (Intel and Apple Silicon M1-M6+).
# Run from inside the extracted ProjectR-Mac-AppleSilicon or ProjectR-Mac-Intel bundle folder.
set -euo pipefail

echo "=============================================="
echo "  Project R - macOS installer (Intel and Apple Silicon)"
echo "=============================================="
echo ""

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/Applications/Project R"

pause_close() {
  if [[ -t 0 ]]; then
    read -r -p "Press Enter to close..." _ || true
  fi
}

if [[ ! -f "$SRC/ProjectR-Launcher" && ! -f "$SRC/launch-crossover.sh" && ! -f "$SRC/ProjectR-Backend" ]]; then
  echo "Extract ProjectR-Mac-AppleSilicon.zip or ProjectR-Mac-Intel.zip first, then run Install-ProjectR.command from inside that folder."
  pause_close
  exit 1
fi

mkdir -p "$DEST/ProjectR_Data"
cp -Rf "$SRC"/. "$DEST/"
rm -f "$DEST/Install-ProjectR.command"

# Remove the macOS Gatekeeper quarantine flag and mark scripts/binaries executable.
xattr -cr "$DEST" 2>/dev/null || true
chmod +x "$DEST/ProjectR-Launcher" "$DEST/ProjectR-Backend" "$DEST/ProjectR-Bot" \
  "$DEST/ProjectR-Shield" "$DEST/launch-crossover.sh" "$DEST/patch-crossover-bottle.sh" 2>/dev/null || true

echo "Installed to $DEST"
echo ""

if [[ -f "$DEST/ProjectR-Launcher" ]]; then
  if [[ -z "${PROJECTR_NO_START:-}" ]]; then
    echo "Starting Project R..."
    cd "$DEST"
    nohup "$DEST/ProjectR-Launcher" >/dev/null 2>&1 &
  fi
  echo "All done. You can close this window."
  pause_close
  exit 0
fi

echo "Next steps:"
echo "  1. Start a backend:"
if [[ -f "$DEST/ProjectR-Backend" ]]; then
  echo "       \"$DEST/ProjectR-Backend\""
else
  echo "     Build it on this Mac (needs Rust):"
  echo "       cargo build --release -p project-r-backend && cp target/release/ProjectR-Backend \"$DEST/\""
  echo "     Or use a backend on another machine and set PROJECTR_BACKEND_URL=http://<lan-ip>:3551"
fi
echo "  2. Patch your CrossOver / GPTK bottle:"
echo "       \"$DEST/patch-crossover-bottle.sh\" --bottle \"\$HOME/Library/Application Support/CrossOver/Bottles/ProjectR\""
echo "  3. Launch the game:"
echo "       \"$DEST/launch-crossover.sh\" \"/path/to/FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe\""
echo "  Full details: \"$DEST/CROSSOVER-NOTES.md\""
pause_close
