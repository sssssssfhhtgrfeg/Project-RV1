#!/usr/bin/env bash
# Build separate multiplayer release bundles. Does not change offline bundles.
#   dist/ProjectR-Multiplayer-Windows.zip
#   dist/ProjectR-Multiplayer-Linux-Server.tar.gz
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DIST="$ROOT/dist"
STAGE="$DIST/.mp-stage"
mkdir -p "$DIST"
rm -rf "$STAGE"
mkdir -p "$STAGE/win" "$STAGE/linux"

# Windows bundle: start from the offline Windows bundle if present, then add multiplayer files.
WIN_SRC=""
for cand in "$DIST/ProjectR-Windows-PC-Handheld" "$DIST/ProjectR-Multiplayer-Windows"; do
  if [[ -d "$cand" && -f "$cand/ProjectR.toml" ]]; then WIN_SRC="$cand"; break; fi
done
if [[ -n "$WIN_SRC" ]]; then
  cp -a "$WIN_SRC"/. "$STAGE/win/"
else
  echo "Note: offline Windows bundle folder not found; multiplayer zip will contain scripts and docs only."
fi
cp -f "$ROOT/packaging/multiplayer/ProjectR.toml" "$STAGE/win/ProjectR.toml"
cp -f "$ROOT/packaging/multiplayer/Launch-ProjectR-Multiplayer.bat" "$STAGE/win/Launch-ProjectR-Multiplayer.bat"
cp -f "$ROOT/installers/Install-ProjectR-Multiplayer.bat" "$STAGE/win/Install-ProjectR-Multiplayer.bat"
cp -f "$ROOT/installers/Install-ProjectR-Sprites.ps1" "$STAGE/win/Install-ProjectR-Sprites.ps1"
cp -f "$ROOT/packaging/multiplayer/MULTIPLAYER.md" "$STAGE/win/MULTIPLAYER.md"
rm -f "$STAGE/win/Install-ProjectR.bat" "$STAGE/win/Launch-ProjectR.bat"
(cd "$STAGE/win" && zip -qr "$DIST/ProjectR-Multiplayer-Windows.zip" .)

# Linux server bundle: backend binary if built, else server installer + config + docs.
cp -f "$ROOT/packaging/multiplayer/ProjectR.toml" "$STAGE/linux/ProjectR.toml"
cp -f "$ROOT/packaging/multiplayer/MULTIPLAYER.md" "$STAGE/linux/MULTIPLAYER.md"
cp -f "$ROOT/installers/setup-multiplayer-server.sh" "$STAGE/linux/setup-multiplayer-server.sh"
cp -f "$ROOT/packaging/multiplayer/Launch-ProjectR-Multiplayer.sh" "$STAGE/linux/Launch-ProjectR-Multiplayer.sh"
BACKEND_ADDED=0
for cand in "${PROJECTR_BACKEND_BIN:-}" "$ROOT/dist/ProjectR-Linux-SteamDeck/ProjectR-Backend" "$ROOT/release-assets/ProjectR-Linux-SteamDeck/ProjectR-Backend" "$ROOT/target/release/ProjectR-Backend" "$ROOT/release_bin/ProjectR-Backend" "$ROOT/release_bin/linux/ProjectR-Backend"; do
  if [[ -n "$cand" && -x "$cand" ]]; then install -m 0755 "$cand" "$STAGE/linux/ProjectR-Backend"; BACKEND_ADDED=1; break; fi
done
if [[ "$BACKEND_ADDED" -eq 0 ]]; then
  echo "WARN: no Linux ProjectR-Backend binary found; multiplayer server tar will contain install scripts only."
fi
chmod +x "$STAGE/linux"/*.sh
tar -C "$STAGE/linux" -czf "$DIST/ProjectR-Multiplayer-Linux-Server.tar.gz" .
rm -rf "$STAGE"
echo "Built dist/ProjectR-Multiplayer-Windows.zip and dist/ProjectR-Multiplayer-Linux-Server.tar.gz"
