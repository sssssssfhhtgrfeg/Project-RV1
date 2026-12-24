param(
    [string]$Version = "V.01.20",
    [string]$BuildNumber = "2026.01.20"
)

$ErrorActionPreference = "Stop"

Write-Host "=== Building Project Rv1 ($Version | Build $BuildNumber) ===" -ForegroundColor Cyan

# 1. Rust workspace (Release)
cargo build --release --workspace

# 2. .NET 10 Backport Studio
dotnet publish project-r-backporter/project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o dist/backporter

# 3. C++20 GameServer DLL (/MT static runtime)
msbuild project-r-gameserver/project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64

# 4. Stage release package
if (Test-Path "release_pkg") { Remove-Item -Recurse -Force "release_pkg" }
New-Item -ItemType Directory -Path "release_pkg/ProjectR_Data" -Force | Out-Null

Copy-Item "target/release/ProjectR-Launcher.exe" "release_pkg/"
Copy-Item "target/release/ProjectR-Backend.exe" "release_pkg/"
Copy-Item "target/release/ProjectR_Hook.dll" "release_pkg/"
Copy-Item "target/release/ProjectR-Bot.exe" "release_pkg/"
Copy-Item "project-r-gameserver/x64/Release/ProjectR_GS.dll" "release_pkg/"
Copy-Item -Recurse "dist/backporter/*" "release_pkg/"
Copy-Item "ProjectR.example.toml" "release_pkg/ProjectR.toml"
Copy-Item "installers/Install-ProjectR.bat" "release_pkg/"
Copy-Item "TROUBLESHOOTING.md" "release_pkg/"

# 5. Generate SHA-256 checksums for clean-machine verification
Get-ChildItem -Path "release_pkg" -File | ForEach-Object {
    $hash = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash
    "$hash  $($_.Name)"
} | Out-File -FilePath "release_pkg/SHA256SUMS.txt" -Encoding utf8

# 6. Zip final artifact
$zipName = "ProjectR-Windows-x64.zip"
if (Test-Path $zipName) { Remove-Item -Force $zipName }
Compress-Archive -Path "release_pkg/*" -DestinationPath $zipName -Force

Write-Host "[OK] Created $zipName for release $Version (Build $BuildNumber)" -ForegroundColor Green
Write-Host "[OK] SHA-256 hashes written to release_pkg/SHA256SUMS.txt" -ForegroundColor Green
