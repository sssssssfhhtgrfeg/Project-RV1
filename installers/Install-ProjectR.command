#!/usr/bin/env bash
set -euo pipefail

echo "=============================================="
echo "  Project R — One-Click macOS Installer"
echo "  (Apple Silicon M1–M6+ & Intel macOS)"
echo "=============================================="
echo ""

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/Applications/Project R"

if [[ ! -f "$SRC/ProjectR-Launcher" ]]; then
  echo "Extract ProjectR-macOS-Universal.tar.gz first, then double-click Install-ProjectR.command inside that folder."
  read -r -p "Press Enter to close..." _
  exit 1
fi

mkdir -p "$DEST/ProjectR_Data"
cp -Rf "$SRC"/. "$DEST/"
rm -f "$DEST/Install-ProjectR.command"

# Remove macOS Gatekeeper quarantine and mark binaries executable
xattr -cr "$DEST" 2>/dev/null || true
chmod +x "$DEST/ProjectR-Launcher" "$DEST/ProjectR-Backend" "$DEST/ProjectR-Bot" 2>/dev/null || true

echo "Installed to $DEST"
echo "Starting Project R..."
cd "$DEST"
nohup "$DEST/ProjectR-Launcher" >/dev/null 2>&1 &
echo "All done! You can close this window."
