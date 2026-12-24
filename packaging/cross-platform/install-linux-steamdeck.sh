#!/usr/bin/env bash
set -euo pipefail
ROOT="${PROJECTR_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
DEST="${HOME}/.local/share/ProjectR"
mkdir -p "$DEST/assets" "$HOME/.local/share/applications"
cp -r "$ROOT/assets/sprites" "$DEST/assets/"
export WINEDLLOVERRIDES="project-r-hook=n,b"
if command -v certutil >/dev/null 2>&1 && [ -f "$ROOT/ProjectR_RootCA.crt" ]; then
  certutil -d sql:"$HOME/.pki/nssdb" -A -t "C,," -n "Project Rv1 Root CA" -i "$ROOT/ProjectR_RootCA.crt" || true
fi
cat > "$HOME/.local/share/applications/project-rv1.desktop" <<DESKTOP
[Desktop Entry]
Name=Project Rv1
Exec=env WINEDLLOVERRIDES="project-r-hook=n,b" "$DEST/ProjectR-Launcher.exe"
Icon=$DEST/assets/sprites/icons/ESD_ZeroPoint.svg
Type=Application
Categories=Game;
DESKTOP
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
echo "[ok] Installed Project Rv1 launcher, CA trust, Wine override, and sprite assets into $DEST"
