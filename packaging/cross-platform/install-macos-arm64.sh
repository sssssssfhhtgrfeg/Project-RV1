#!/usr/bin/env bash
set -euo pipefail
ROOT="${PROJECTR_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
APP="${HOME}/Applications/Project Rv1 Launcher.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/sprites"
cp -r "$ROOT/assets/sprites/"* "$APP/Contents/Resources/sprites/"
cp "$ROOT/target/release/bundle/osx/ProjectR-Launcher" "$APP/Contents/MacOS/ProjectR-Launcher" 2>/dev/null || true
cp "$ROOT/ProjectR_RootCA.crt" "$APP/Contents/Resources/" 2>/dev/null || true
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleName</key><string>Project Rv1</string><key>CFBundleIdentifier</key><string>local.projectr.launcher</string><key>CFBundleExecutable</key><string>ProjectR-Launcher</string><key>CFBundleIconFile</key><string>ESD_ZeroPoint</string></dict></plist>
PLIST
security add-certificates -k "$HOME/Library/Keychains/login.keychain-db" "$ROOT/ProjectR_RootCA.crt" 2>/dev/null || true
for bottle in "$HOME/.wine/drive_c" "$HOME/Library/Application Support/CrossOver/Bottles"; do
  [ -d "$bottle" ] && printf 'project-r-hook=n,b\n' >> "$bottle/dll_overrides.txt" 2>/dev/null || true
done
echo "[ok] Installed $APP. Configure CrossOver/Whisky bottle DLL override: project-r-hook=n,b"
