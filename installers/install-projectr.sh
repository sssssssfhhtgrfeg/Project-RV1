#!/usr/bin/env bash
# Project R - Linux / Steam Deck installer.
# Run from inside the extracted ProjectR-Linux-SteamDeck bundle folder.
set -euo pipefail

echo "=============================================="
echo "  Project R - Linux / Steam Deck installer"
echo "=============================================="
echo ""

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/.local/share/ProjectR"
APPS_DIR="$HOME/.local/share/applications"

if [[ ! -f "$SRC/ProjectR-Launcher" && ! -f "$SRC/ProjectR-Backend" && ! -f "$SRC/launch-steamdeck.sh" ]]; then
  echo "Extract ProjectR-Linux-SteamDeck.tar.gz first, then run ./install-projectr.sh from inside that folder."
  exit 1
fi

mkdir -p "$DEST/ProjectR_Data" "$APPS_DIR"
cp -Rf "$SRC"/. "$DEST/"
rm -f "$DEST/install-projectr.sh"
chmod +x "$DEST/ProjectR-Launcher" "$DEST/ProjectR-Backend" "$DEST/ProjectR-Bot" \
  "$DEST/ProjectR-Shield" "$DEST/launch-steamdeck.sh" 2>/dev/null || true

# Ship released cosmetic sprites on install (optional; portal Sync can fetch later).
SPRITE_URL="${PROJECTR_SPRITE_PACK_URL:-https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Released-Sprites.zip}"
if [[ -z "${PROJECTR_SKIP_SPRITES:-}" ]] && command -v curl >/dev/null 2>&1 && command -v unzip >/dev/null 2>&1; then
  SPRITE_TMP="$(mktemp -d)"
  if curl -fsSL --retry 2 --connect-timeout 15 -o "$SPRITE_TMP/sprites.zip" "$SPRITE_URL" 2>/dev/null; then
    if unzip -q -o "$SPRITE_TMP/sprites.zip" -d "$SPRITE_TMP/pack" 2>/dev/null && [[ -d "$SPRITE_TMP/pack/icons" ]]; then
      mkdir -p "$DEST/cache/cosmetics/icons"
      cp -f "$SPRITE_TMP"/pack/icons/*.png "$DEST/cache/cosmetics/icons/" 2>/dev/null || true
      echo "Installed released sprites: $(find "$DEST/cache/cosmetics/icons" -name '*.png' | wc -l) PNGs"
    fi
  else
    echo "Sprite pack not downloaded. Use Sync Metadata + Sprites in the portal later."
  fi
  rm -rf "$SPRITE_TMP"
fi

if [[ -f "$DEST/ProjectR-Launcher" ]]; then
  cat > "$APPS_DIR/project-r.desktop" <<EOF
[Desktop Entry]
Name=Project R
Comment=Offline Fortnite preservation suite (OT1 - v44.10)
Exec="$DEST/ProjectR-Launcher"
Path=$DEST
Terminal=false
Type=Application
Categories=Game;
EOF
else
  cat > "$APPS_DIR/project-r.desktop" <<EOF
[Desktop Entry]
Name=Project R
Comment=Offline Fortnite preservation suite (OT1 - v44.10)
Exec=$DEST/launch-steamdeck.sh
Path=$DEST
Terminal=true
Type=Application
Categories=Game;
EOF
fi
chmod +x "$APPS_DIR/project-r.desktop"

echo "Installed Project R to $DEST"
echo "Added 'Project R' to your application menu."
echo ""

if [[ -f "$DEST/ProjectR-Launcher" ]]; then
  if [[ -z "${PROJECTR_NO_START:-}" ]]; then
    echo "Starting Project R..."
    cd "$DEST"
    nohup "$DEST/ProjectR-Launcher" >/dev/null 2>&1 &
  fi
  echo "All done. Start Project R again from your application menu or with: $DEST/ProjectR-Launcher"
else
  echo "Next steps:"
  echo "  1. cd \"$DEST\""
  echo "  2. ./launch-steamdeck.sh   # starts the backend and prints the Steam launch options"
  echo "  3. Add FortniteClient-Win64-Shipping.exe to Steam with Proton, then paste the printed launch options."
  if [[ ! -f "$DEST/ProjectR-Backend" ]]; then
    echo "  Note: ProjectR-Backend is not in this bundle. Run the backend on another machine and set PROJECTR_BACKEND_URL."
  fi
fi
