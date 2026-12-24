#!/usr/bin/env bash
set -euo pipefail

echo "====================================================="
echo "  Project R — Linux / Steam Deck / Chromebook"
echo "====================================================="
echo ""

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/.local/share/ProjectR"
APPS_DIR="$HOME/.local/share/applications"

if [[ ! -f "$SRC/ProjectR-Launcher" ]]; then
  echo "Extract ProjectR-Linux-x64.tar.gz first, then run ./install-projectr.sh from inside that folder."
  exit 1
fi

mkdir -p "$DEST/ProjectR_Data" "$APPS_DIR"
cp -Rf "$SRC"/. "$DEST/"
rm -f "$DEST/install-projectr.sh"

chmod +x "$DEST/ProjectR-Launcher" "$DEST/ProjectR-Backend" "$DEST/ProjectR-Bot" 2>/dev/null || true

cat > "$APPS_DIR/project-r.desktop" <<EOF
[Desktop Entry]
Name=Project R
Comment=Offline Fortnite Preservation Suite (OT1 - v44.10)
Exec="$DEST/ProjectR-Launcher"
Path=$DEST
Terminal=false
Type=Application
Categories=Game;
EOF
chmod +x "$APPS_DIR/project-r.desktop"

echo "Installed Project R to $DEST"
echo "Added 'Project R' to your application menu (including Chromebook Crostini launcher)."
if ! command -v wine >/dev/null 2>&1 && ! command -v proton >/dev/null 2>&1; then
  echo "Note: To launch Win64 game clients on Linux/Chromebook, install Wine or Proton (e.g. sudo apt install wine)."
fi
echo "Starting Project R..."
cd "$DEST"
nohup "$DEST/ProjectR-Launcher" >/dev/null 2>&1 &
echo "All done!"
