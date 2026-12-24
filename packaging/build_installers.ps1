param([string]$Configuration = "Release")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
  cargo build --release --workspace
  node scripts/build-sprite-pack.mjs
  python scripts/sync_fortnite_sprites.py
  python scripts/sync_fortnite_sprites.py --verify
  $iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
  if ($iscc) { & $iscc.Source "packaging\windows\ProjectR-Setup.iss" } else { Write-Warning "Inno Setup iscc.exe not found; install Inno Setup 6 to emit the EXE." }
} finally { Pop-Location }
