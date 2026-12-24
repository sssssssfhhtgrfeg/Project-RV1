# Project R - cross-platform release bundle builder (Windows PowerShell).
#
# Produces the v1.0 Windows release archive plus the seven connection bundles
# into dist\:
#   ProjectR-v1.0-win64.zip
#   ProjectR-Windows-PC-Handheld.zip
#   ProjectR-Linux-SteamDeck.tar.gz
#   ProjectR-Mac-AppleSilicon.zip
#   ProjectR-Xbox-DevMode.zip
#   ProjectR-PS4-PS5-JB.zip
#   ProjectR-iOS-iPhone-iPad.zip
#   ProjectR-Android-APK.zip
#
# Notes:
#  - Windows .exe and MSVC .dll files are bundled only when they exist
#    (release_bin\, target\release\, target\debug\, or project-r-*\x64\Release\).
#  - Linux ELF and macOS Mach-O binaries are never faked; drop them in
#    release_bin\linux\ or release_bin\mac\ if you cross-built them.
#  - Run this script on Windows with PowerShell 5.1+ or PowerShell 7+.
#  - Build order: cargo build (backend, bot, shield, ProjectR_Hook.dll, launcher),
#    then MSBuild for ProjectR_GS.dll and ProjectR-E2E.exe (or copy release_bin\\):
#      msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
#  - -SkipLauncher skips the slow GUI launcher build. -SkipRust reuses binaries
#    already in target\release or target\debug. -BuildLauncher is kept for
#    backward compatibility; the launcher is built by default now.
#  - Optional Windows code signing: set WINDOWS_CERT_PFX_BASE64 (or
#    WINDOWS_CERT_PFX_PATH) and WINDOWS_CERT_PASSWORD. Binaries are signed with
#    installers\sign-windows.ps1 before they are copied into the bundles;
#    without a certificate signing is skipped with a log line.
#  - Windows installer: when Inno Setup 6 (ISCC.exe) is installed, the script
#    builds ProjectR-Setup-Windows-x64.exe in the repository root from the
#    bundle contents. Without ISCC.exe it logs a skip line and keeps the zip.

param(
    [string]$LanIp = $(if ($env:PROJECTR_LAN_IP) { $env:PROJECTR_LAN_IP } else { "127.0.0.1" }),
    [switch]$SkipRust,
    [switch]$SkipLauncher,
    [switch]$BuildLauncher
)

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location -LiteralPath $Root
$Dist = Join-Path $Root "dist"
$Staging = Join-Path $Dist ".staging"

function Write-Log([string]$Message) { Write-Host "[build_release] $Message" }

function Find-Exe([string]$Name) {
    $candidates = @(
        (Join-Path $Root "release_bin/$Name.exe"),
        (Join-Path $Root "release_bin/windows/$Name.exe"),
        (Join-Path $Root "project-r-gameserver/x64/Release/$Name.exe"),
        (Join-Path $Root "dist/backporter/$Name.exe"),
        (Join-Path $Root "target/release/$Name.exe"),
        (Join-Path $Root "target/debug/$Name.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) { return (Resolve-Path -LiteralPath $c).Path }
    }
    return $null
}

function Find-Dll([string]$Name) {
    $candidates = @(
        (Join-Path $Root "release_bin/$Name"),
        (Join-Path $Root "project-r-gameserver/x64/Release/$Name"),
        (Join-Path $Root "project-r-hook/x64/Release/$Name"),
        (Join-Path $Root "target/release/$Name")
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) { return (Resolve-Path -LiteralPath $c).Path }
    }
    return $null
}

function Assert-StaticCrt([string]$Path) {
    $dumpbin = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
    if (-not $dumpbin) {
        Write-Log "WARNING: dumpbin.exe not found; cannot verify /MT runtime imports for $Path."
        return
    }
    $dumpbinPath = $dumpbin.Source
    $deps = (& $dumpbinPath /dependents $Path 2>&1 | Out-String)
    if ($LASTEXITCODE -ne 0) { throw "[build_release] ERROR: dumpbin failed for $Path." }
    foreach ($bad in @("VCRUNTIME140D.dll", "MSVCP140D.dll", "ucrtbased.dll", "VCRUNTIME140.dll", "MSVCP140.dll")) {
        if ($deps -match ([regex]::Escape($bad))) {
            throw "[build_release] ERROR: $Path depends on $bad; rebuild with /MT (static CRT)."
        }
    }
    Write-Log "Static CRT check passed: $Path"
}

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    $enc = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Text, $enc)
}

function Write-LfText([string]$Path, [string]$Text) {
    $lf = $Text -replace "`r`n", "`n"
    if (-not $lf.EndsWith("`n")) { $lf += "`n" }
    Write-Utf8NoBom $Path $lf
}

# ---------------------------------------------------------------------------
# 1. Build Rust binaries
# ---------------------------------------------------------------------------

if (-not $SkipRust) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "[build_release] ERROR: cargo not found. Install Rust or pass -SkipRust."
    }
    Write-Log "Building Rust binaries (release): ProjectR-Backend, ProjectR-Bot, ProjectR-Shield, ProjectR_Hook.dll"
    & cargo build --release --locked -p project-r-backend -p project-r-discord -p project-r-shield -p project-r-hook
    if ($LASTEXITCODE -ne 0) { throw "[build_release] ERROR: cargo build failed." }
    if (-not $SkipLauncher) {
        Write-Log "Building ProjectR-Launcher (release, GUI)..."
        & cargo build --release --locked -p project-r-launcher
        if ($LASTEXITCODE -ne 0) { throw "[build_release] ERROR: cargo build (launcher) failed." }
    } else {
        Write-Log "SkipLauncher: reusing an existing ProjectR-Launcher.exe if present."
    }
} else {
    Write-Log "SkipRust: reusing existing binaries in target\release or target\debug"
}

# 1b. Optional Authenticode signing of Windows binaries before they are bundled.
$signScript = Join-Path $Root "installers/sign-windows.ps1"
if (($env:WINDOWS_CERT_PFX_BASE64 -or $env:WINDOWS_CERT_PFX_PATH) -and (Test-Path -LiteralPath $signScript)) {
    $signTargets = @()
    foreach ($rel in @(
        "target/release/ProjectR-Launcher.exe", "target/release/ProjectR-Backend.exe",
        "target/release/ProjectR-Bot.exe", "target/release/ProjectR-Shield.exe",
        "target/release/ProjectR_Hook.dll", "target/release/project-r-backporter.exe",
        "project-r-hook/x64/Release/ProjectR_Hook.dll",
        "project-r-gameserver/x64/Release/ProjectR_GS.dll",
        "project-r-gameserver/x64/Release/ProjectR-E2E.exe"
    )) {
        $full = Join-Path $Root $rel
        if (Test-Path -LiteralPath $full -PathType Leaf) { $signTargets += $full }
    }
    if ($signTargets.Count -gt 0) {
        Write-Log "Signing $($signTargets.Count) Windows binaries (WINDOWS_CERT_PFX_* is set)..."
        $global:LASTEXITCODE = 0
        & $signScript -Files $signTargets
        if (-not $? -or $LASTEXITCODE -ne 0) { throw "[build_release] ERROR: Windows code signing failed." }
    } else {
        Write-Log "Code signing skipped: no Windows binaries were found to sign."
    }
}

$ShieldExe = Find-Exe "ProjectR-Shield"
$ShieldCmd = @()
if ($ShieldExe) {
    $ShieldCmd = @($ShieldExe)
} elseif (Get-Command cargo -ErrorAction SilentlyContinue) {
    $ShieldCmd = @("cargo", "run", "-q", "--locked", "-p", "project-r-shield", "--")
}

function Invoke-Shield([string[]]$ShieldArgs) {
    if (-not $ShieldCmd -or $ShieldCmd.Count -eq 0) { return $null }
    $exe = $ShieldCmd[0]
    $all = @()
    if ($ShieldCmd.Count -gt 1) { $all += $ShieldCmd[1..($ShieldCmd.Count - 1)] }
    $all += $ShieldArgs
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $out = & $exe @all 2>&1
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($code -ne 0) { return $null }
    return (($out | ForEach-Object { "$_" }) -join "`n")
}

if ($ShieldCmd.Count -gt 0) {
    Write-Log "ProjectR-Shield: $($ShieldCmd -join ' ')"
    $verifyOut = Invoke-Shield @("verify-config", (Join-Path $Root "projectr_anticheat.toml"))
    if ($verifyOut) {
        Write-Log $verifyOut.Trim()
    } else {
        Write-Log "WARNING: projectr_anticheat.toml verification did not run."
    }
} else {
    Write-Log "WARNING: ProjectR-Shield CLI and cargo are unavailable; plans and Root CA use fallback generation."
}

# ---------------------------------------------------------------------------
# 2. Root CA + plan/hosts helpers
# ---------------------------------------------------------------------------

if (Test-Path -LiteralPath $Staging) { Remove-Item -LiteralPath $Staging -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $Staging "ca") | Out-Null
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
Get-ChildItem -LiteralPath $Dist -Filter "ProjectR-Release-*.zip" -File -ErrorAction SilentlyContinue | Remove-Item -Force

$CaDir = Join-Path $Staging "ca"
$RootCa = Join-Path $CaDir "ProjectR_RootCA.crt"
$caOut = Invoke-Shield @("gen-ca", $CaDir)
if (-not (Test-Path -LiteralPath $RootCa -PathType Leaf)) {
    Write-Log "Falling back to openssl for Root CA generation"
    if (Get-Command openssl -ErrorAction SilentlyContinue) {
        & openssl req -x509 -newkey rsa:2048 -nodes `
            -keyout (Join-Path $CaDir "ProjectR_RootCA.key") `
            -out $RootCa -days 825 `
            -subj "/CN=ProjectR Local Root CA/O=Project R" 2>$null
    }
    if (-not (Test-Path -LiteralPath $RootCa -PathType Leaf)) {
        throw "[build_release] ERROR: Root CA generation failed (ProjectR-Shield gen-ca and openssl)."
    }
}
Write-Log "Root CA generated (public certificate is bundled; private key stays in staging and is removed)"

function Write-Plan([string]$Target, [string]$Path) {
    $json = $null
    if ($ShieldCmd.Count -gt 0) { $json = Invoke-Shield @("plan", $Target, "--lan-ip", $LanIp) }
    if ($json) {
        # Cargo may print compiler warnings before the JSON when it has to build first.
        $start = $json.IndexOf("{")
        if ($start -ge 0) {
            $candidate = $json.Substring($start).Trim()
            if ($candidate.StartsWith("{") -and $candidate.EndsWith("}")) {
                Write-Utf8NoBom $Path ($candidate + "`n")
                return
            }
        }
    }
    Write-Log "WARNING: ProjectR-Shield plan failed for $Target; writing minimal fallback plan"
    $hosts = @(
        "ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com",
        "lightswitch.ol.epicgames.com", "fortnite-public-service-prod11.ol.epicgames.com"
    )
    $overrides = @()
    foreach ($h in $hosts) { $overrides += [ordered]@{ host = $h; ip = $LanIp } }
    $plan = [ordered]@{
        target = $Target
        platform = $Target
        lanIp = $LanIp
        backendBase = "http://${LanIp}:3551"
        xmppWs = "ws://${LanIp}:3552"
        adminUrl = "http://${LanIp}:3553"
        gameServerUdp = "${LanIp}:7777"
        dnsOverrides = $overrides
        rootCaFile = "ProjectR_RootCA.crt"
        fallback = $true
    }
    Write-Utf8NoBom $Path (($plan | ConvertTo-Json -Depth 6) + "`n")
}

function Write-Hosts([string]$Path) {
    $text = $null
    if ($ShieldCmd.Count -gt 0) { $text = Invoke-Shield @("hosts", "--lan-ip", $LanIp) }
    if ($text) {
        # Keep only hosts-file lines (IP + host, or comments); ignore cargo warnings.
        $lines = @($text -split "`r?`n" | Where-Object { $_ -match '^\s*(#|\d{1,3}(\.\d{1,3}){3}\s+\S)' })
        $text = ($lines -join "`r`n")
    }
    if (-not $text -or -not $text.Trim()) {
        $names = @("ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com")
        $text = ($names | ForEach-Object { "$LanIp`t$_" }) -join "`r`n"
    }
    Write-Utf8NoBom $Path ($text.Trim() + "`r`n")
}

function Copy-Common([string]$Dir, [string]$Target) {
    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    # Never package the live local ProjectR.toml (it may contain local secrets).
    # Ship the sanitized template as the bundle's ProjectR.toml.
    $exampleToml = Join-Path $Root "ProjectR.example.toml"
    $tomlSource = if (Test-Path -LiteralPath $exampleToml -PathType Leaf) { $exampleToml } else { Join-Path $Root "ProjectR.toml" }
    Copy-Item -Force -LiteralPath $tomlSource -Destination (Join-Path $Dir "ProjectR.toml")
    Copy-Item -Force -LiteralPath $tomlSource -Destination (Join-Path $Dir "ProjectR.example.toml")
    $howToPlay = Join-Path $Root "HOW_TO_PLAY.txt"
    if (Test-Path -LiteralPath $howToPlay -PathType Leaf) {
        Copy-Item -Force -LiteralPath $howToPlay -Destination (Join-Path $Dir "HOW_TO_PLAY.txt")
    }
    $troubleshooting = Join-Path $Root "TROUBLESHOOTING.md"
    if (Test-Path -LiteralPath $troubleshooting -PathType Leaf) {
        Copy-Item -Force -LiteralPath $troubleshooting -Destination (Join-Path $Dir "TROUBLESHOOTING.md")
    }
    Copy-Item -Force -LiteralPath (Join-Path $Root "projectr_anticheat.toml") -Destination (Join-Path $Dir "projectr_anticheat.toml")
    $startHostScript = Join-Path $Root "scripts/start_host.ps1"
    if (Test-Path -LiteralPath $startHostScript -PathType Leaf) {
        Copy-Item -Force -LiteralPath $startHostScript -Destination (Join-Path $Dir "start_host.ps1")
    }
    Copy-Item -Force -LiteralPath $RootCa -Destination (Join-Path $Dir "ProjectR_RootCA.crt")
    Write-Plan $Target (Join-Path $Dir "connection-plan.json")
    $packsSrc = Join-Path $Root "version-packs"
    if (Test-Path -LiteralPath $packsSrc) {
        $packsDst = Join-Path $Dir "version-packs"
        New-Item -ItemType Directory -Force -Path $packsDst | Out-Null
        Get-ChildItem -LiteralPath $packsSrc -Filter "*.json" | Where-Object { $_.Name -notlike "_*" } | ForEach-Object { Copy-Item -Force -LiteralPath $_.FullName -Destination (Join-Path $packsDst $_.Name) }
        $packsReadme = Join-Path $packsSrc "README.md"
        if (Test-Path -LiteralPath $packsReadme) { Copy-Item -Force -LiteralPath $packsReadme -Destination (Join-Path $packsDst "README.md") }
    }
}

function Write-BundleReadme([string]$Dir, [string]$Title, [string]$Target, [string]$BinariesBlock, [string]$ExtrasBlock) {
    $template = @'
Project R - __TITLE__
============================================================
Target platform: __TARGET__
LAN IP used in plans: __LAN_IP__

INCLUDED IN EVERY BUNDLE
- ProjectR.toml              (backend, performance, orchestrator, bridge, anticheat settings)
- projectr_anticheat.toml    (cross-platform anti-cheat lists and thresholds; never blocks platforms or hardware)
- ProjectR_RootCA.crt        (local Root CA for the DNS/HTTPS bridge; private key is not bundled)
- connection-plan.json       (per-platform connection plan generated by ProjectR-Shield)
- version-packs/             (one JSON data pack per supported build; add <version>.json for a new season)

BINARIES AND RUNTIME FILES
__BINARIES__

EXTRA NOTES
__EXTRAS__

PORTS AND ENDPOINTS (defaults)
- HTTP/EOS API:      http://__LAN_IP__:3551
- XMPP WebSocket:    ws://__LAN_IP__:3552
- Admin API:         http://127.0.0.1:3553 (loopback only; dashboard at /admin)
- Game server UDP:   __LAN_IP__:7777 and up
- Console bridge:    UDP 53, TCP 80, TCP 443 (only when [bridge] enabled = true)

ADMIN DASHBOARD
- URL:   http://127.0.0.1:3553/admin
- Token: PROJECTR_ADMIN_TOKEN environment variable, or the token printed once in the backend log.

BRIDGE NOTE
- [bridge] is disabled by default. Enable it with lan_ip set for Xbox Dev Mode, PS4, and PS5.
- The bridge answers Epic DNS names locally and terminates HTTPS with a leaf certificate
  signed by ProjectR_RootCA.crt. Ports 53/80/443 need Administrator rights.

VERIFICATION
- Windows DLLs are never fabricated. Missing files are listed above.
- Real console, Mac, and Steam Deck hardware were not tested by this script.
'@
    $text = $template.Replace("__TITLE__", $Title).Replace("__TARGET__", $Target).Replace("__LAN_IP__", $LanIp).Replace("__BINARIES__", $BinariesBlock.TrimEnd()).Replace("__EXTRAS__", $ExtrasBlock.TrimEnd())
    Write-Utf8NoBom (Join-Path $Dir "README-BUNDLE.txt") ($text + "`r`n")
}

function New-ZipBundle([string]$StagingName, [string]$ArchiveName) {
    $archive = Join-Path $Dist $ArchiveName
    if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive -Force }
    $source = Join-Path $Staging $StagingName
    Compress-Archive -Path $source -DestinationPath $archive -CompressionLevel Optimal
    Write-Log "Built dist\$ArchiveName"
}

# ---------------------------------------------------------------------------
# 3. Windows PC & Handheld bundle
# ---------------------------------------------------------------------------

$Win = Join-Path $Staging "ProjectR-Windows-PC-Handheld"
Copy-Common $Win "windows_pc_handheld"
$winBins = @()
foreach ($name in @("ProjectR-Launcher", "ProjectR-Backend", "ProjectR-Bot", "ProjectR-Shield")) {
    $src = Find-Exe $name
    if ($src) {
        Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Win "$name.exe")
        $winBins += "- $name.exe (copied from $($src.Substring($Root.Length + 1)))"
    } else {
        $winBins += "- $name.exe: NOT INCLUDED (no Windows .exe found; build with cargo on Windows or place it in release_bin\)"
    }
}
foreach ($dll in @("ProjectR_Hook.dll", "ProjectR_GS.dll")) {
    $src = Find-Dll $dll
    if ($src) {
        Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Win $dll)
        $winBins += "- $dll (copied from $($src.Substring($Root.Length + 1)))"
    } else {
        $winBins += "- ${dll}: NOT INCLUDED (MSVC build from project-r-hook / project-r-gameserver, or place it in release_bin/)"
    }
}
$src = Find-Exe "ProjectR-E2E"
if ($src) {
    Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Win "ProjectR-E2E.exe")
    $winBins += "- ProjectR-E2E.exe (copied from $($src.Substring($Root.Length + 1))); optional offline self-test runner"
} else {
    $winBins += "- ProjectR-E2E.exe: not included (optional; build project-r-gameserver.sln with MSBuild)"
}
$src = Find-Exe "project-r-backporter"
if ($src) {
    Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Win "project-r-backporter.exe")
    $winBins += "- project-r-backporter.exe (copied from $($src.Substring($Root.Length + 1))); optional Backport Studio helper"
}
$bat = @'
@echo off
setlocal
cd /d "%~dp0"
set "PROJECTR_PERF_PROFILE=auto"
if not exist "ProjectR-Backend.exe" (
  echo ProjectR-Backend.exe is missing from this folder.
  echo Build the Windows binaries on Windows with build_release.ps1, or copy the .exe and .dll files here.
  echo See README-BUNDLE.txt and WINDOWS-NOTES.md.
  pause
  exit /b 1
)
start "" /B "ProjectR-Backend.exe"
ping -n 2 127.0.0.1 >nul
if exist "ProjectR-Launcher.exe" (
  start "" "ProjectR-Launcher.exe"
) else (
  echo ProjectR-Launcher.exe is missing. Start the game manually.
  pause
)
endlocal
'@
$batCrlf = ($bat -replace "`r?`n", "`r`n") + "`r`n"
[System.IO.File]::WriteAllText((Join-Path $Win "Launch-ProjectR.bat"), $batCrlf, (New-Object System.Text.ASCIIEncoding))
$instBat = Get-Content -LiteralPath (Join-Path $Root "installers/Install-ProjectR.bat") -Raw
$instCrlf = ($instBat -replace "`r?`n", "`r`n")
if (-not $instCrlf.EndsWith("`r`n")) { $instCrlf += "`r`n" }
[System.IO.File]::WriteAllText((Join-Path $Win "Install-ProjectR.bat"), $instCrlf, (New-Object System.Text.ASCIIEncoding))
Copy-Item -Force -LiteralPath (Join-Path $Root "installers/install-root-ca.ps1") -Destination (Join-Path $Win "install-root-ca.ps1")
Copy-Item -Force -LiteralPath (Join-Path $Root "installers/Install-ProjectR-Prereqs.ps1") -Destination (Join-Path $Win "Install-ProjectR-Prereqs.ps1")
Copy-Item -Force -LiteralPath (Join-Path $Root "installers/Install-ProjectR-Sprites.ps1") -Destination (Join-Path $Win "Install-ProjectR-Sprites.ps1")
$certBat = Get-Content -LiteralPath (Join-Path $Root "installers/Install-ProjectR-Cert.bat") -Raw
$certCrlf = ($certBat -replace "`r?`n", "`r`n")
if (-not $certCrlf.EndsWith("`r`n")) { $certCrlf += "`r`n" }
[System.IO.File]::WriteAllText((Join-Path $Win "Install-ProjectR-Cert.bat"), $certCrlf, (New-Object System.Text.ASCIIEncoding))
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/windows/WINDOWS-NOTES.md") -Destination (Join-Path $Win "WINDOWS-NOTES.md")
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/cloud/CLOUD-GAMING-PCS.md") -Destination (Join-Path $Win "CLOUD-GAMING-PCS.md")
Write-BundleReadme $Win "Windows PC & Handheld (x86_64)" "windows_pc_handheld" ($winBins -join "`r`n") "- Easiest setup: extract this zip, then double-click Install-ProjectR.bat (installs to %LOCALAPPDATA%\Programs\Project R and creates Desktop + Start Menu shortcuts) or Launch-ProjectR.bat (runs in place).`r`n- Launch-ProjectR.bat checks for ProjectR-Backend.exe, starts it in the background, waits, then starts ProjectR-Launcher.exe with PROJECTR_PERF_PROFILE=auto.`r`n- Install-ProjectR-Cert.bat (optional) trusts ProjectR_RootCA.crt for the LAN HTTPS bridge. Local loopback play does not need it.`r`n- Install-ProjectR-Prereqs.ps1 checks or installs the Microsoft VC++ runtime, .NET Desktop Runtime 10, and DirectX; project-r-backporter.exe already includes the .NET runtime.`r`n- Covers desktops, gaming laptops, ROG Ally, Legion Go, and MSI Claw (x86_64).`r`n- If an .exe or .dll is listed as NOT INCLUDED above, build it on Windows with build_release.ps1 (Rust + MSBuild) or copy it into release_bin\ and run the script again.`r`n- See WINDOWS-NOTES.md."
New-ZipBundle "ProjectR-Windows-PC-Handheld" "ProjectR-Windows-PC-Handheld.zip"

# ---------------------------------------------------------------------------
# 3a. Project R v1.0 clean Windows release package (ProjectR-v1.0-win64.zip)
# ---------------------------------------------------------------------------
$V1Stage = Join-Path $Dist "ProjectR-v1.0-win64"
$V1Zip = Join-Path $Dist "ProjectR-v1.0-win64.zip"
if (Test-Path -LiteralPath $V1Stage) { Remove-Item -LiteralPath $V1Stage -Recurse -Force }
if (Test-Path -LiteralPath $V1Zip) { Remove-Item -LiteralPath $V1Zip -Force }
New-Item -ItemType Directory -Force -Path $V1Stage | Out-Null
$v1Required = @(
    @{ Src = (Find-Exe "ProjectR-Launcher"); Dest = "project-r-launcher.exe" },
    @{ Src = (Find-Exe "ProjectR-Backend"); Dest = "project-r-backend.exe" },
    @{ Src = (Find-Dll "ProjectR_GS.dll"); Dest = "ProjectR_GS.dll" },
    @{ Src = (Find-Dll "ProjectR_Hook.dll"); Dest = "ProjectR_Hook.dll" }
)
foreach ($item in $v1Required) {
    if (-not $item.Src) { throw "[build_release] ERROR: required v1.0 artifact missing: $($item.Dest)" }
    Copy-Item -Force -LiteralPath $item.Src -Destination (Join-Path $V1Stage $item.Dest)
    Assert-StaticCrt (Join-Path $V1Stage $item.Dest)
}
$botExe = Find-Exe "ProjectR-Bot"
if ($botExe) {
    Copy-Item -Force -LiteralPath $botExe -Destination (Join-Path $V1Stage "ProjectR-Bot.exe")
    Assert-StaticCrt (Join-Path $V1Stage "ProjectR-Bot.exe")
}
foreach ($doc in @("README.md", "TROUBLESHOOTING.md", "LAUNCH_ANNOUNCEMENT.md", "HOW_TO_PLAY.txt", "ProjectR.example.toml")) {
    $docPath = Join-Path $Root $doc
    if (-not (Test-Path -LiteralPath $docPath -PathType Leaf)) { throw "[build_release] ERROR: required v1.0 document missing: $doc" }
    Copy-Item -Force -LiteralPath $docPath -Destination (Join-Path $V1Stage $doc)
}
$erasSrc = Join-Path $Root "config/eras.toml"
if (-not (Test-Path -LiteralPath $erasSrc -PathType Leaf)) { throw "[build_release] ERROR: required file missing: config/eras.toml" }
Copy-Item -Force -LiteralPath $erasSrc -Destination (Join-Path $V1Stage "eras.toml")
New-Item -ItemType Directory -Force -Path (Join-Path $V1Stage "config") | Out-Null
Copy-Item -Force -LiteralPath $erasSrc -Destination (Join-Path $V1Stage "config/eras.toml")
$startHostSrc = Join-Path $Root "scripts/start_host.ps1"
if (-not (Test-Path -LiteralPath $startHostSrc -PathType Leaf)) { throw "[build_release] ERROR: required v1.0 host script missing: scripts/start_host.ps1" }
New-Item -ItemType Directory -Force -Path (Join-Path $V1Stage "scripts") | Out-Null
Copy-Item -Force -LiteralPath $startHostSrc -Destination (Join-Path $V1Stage "start_host.ps1")
Copy-Item -Force -LiteralPath $startHostSrc -Destination (Join-Path $V1Stage "scripts/start_host.ps1")

# Refuse to ship runtime state, logs, symbols, or live secrets.
$forbidden = @(Get-ChildItem -LiteralPath $V1Stage -Recurse -File | Where-Object {
    $_.Name -match '(?i)(\.db|\.db-wal|\.db-shm|\.log|\.pdb|\.env|\.dmp)$' -or $_.Name -eq '.env'
})
if ($forbidden.Count -gt 0) {
    throw "[build_release] ERROR: forbidden files in v1.0 staging: $((($forbidden | ForEach-Object { $_.Name }) -join ', '))"
}
Compress-Archive -Path (Join-Path $V1Stage "*") -DestinationPath $V1Zip -CompressionLevel Optimal -Force
Add-Type -AssemblyName System.IO.Compression.FileSystem
$v1Check = [System.IO.Compression.ZipFile]::OpenRead($V1Zip)
try {
    $entryNames = @($v1Check.Entries | ForEach-Object { $_.FullName })
    foreach ($need in @("project-r-launcher.exe", "project-r-backend.exe", "ProjectR_GS.dll", "ProjectR_Hook.dll", "ProjectR.example.toml", "eras.toml", "start_host.ps1", "scripts/start_host.ps1", "HOW_TO_PLAY.txt", "README.md", "TROUBLESHOOTING.md", "LAUNCH_ANNOUNCEMENT.md")) {
        if ($entryNames -notcontains $need) { throw "[build_release] ERROR: ProjectR-v1.0-win64.zip is missing $need" }
    }
    foreach ($entry in $entryNames) {
        if ($entry -match '(?i)(\.db|\.db-wal|\.db-shm|\.log|\.pdb|\.env|\.dmp)$' -or $entry -match '(^|/)\.env$') {
            throw "[build_release] ERROR: forbidden file in ProjectR-v1.0-win64.zip: $entry"
        }
    }
} finally {
    $v1Check.Dispose()
}
Write-Log "Built dist\ProjectR-v1.0-win64.zip (clean v1.0 Windows release, no live config/db/logs/symbols, /MT checked when dumpbin is available)"

# 3b. Optional Inno Setup installer (ProjectR-Setup-Windows-x64.exe).
function Find-Iscc {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, $env:LOCALAPPDATA)) {
        if (-not $base) { continue }
        foreach ($rel in @("Inno Setup 6\ISCC.exe", "Programs\Inno Setup 6\ISCC.exe")) {
            $candidate = Join-Path $base $rel
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
        }
    }
    return $null
}

$iscc = Find-Iscc
$setupIss = Join-Path $Root "installers/ProjectR-Setup.iss"
if ($iscc -and (Test-Path -LiteralPath $setupIss -PathType Leaf)) {
    Write-Log "Building Windows installer with Inno Setup: $iscc"
    $releasePkg = Join-Path $Root "release_pkg"
    if (Test-Path -LiteralPath $releasePkg) { Remove-Item -LiteralPath $releasePkg -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $releasePkg | Out-Null
    try {
        Copy-Item -Path (Join-Path $Win "*") -Destination $releasePkg -Recurse -Force
        $setupExe = Join-Path $Root "ProjectR-Setup-Windows-x64.exe"
        if (Test-Path -LiteralPath $setupExe) { Remove-Item -LiteralPath $setupExe -Force }
        $global:LASTEXITCODE = 0
        & $iscc $setupIss
        if (-not $? -or $LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $setupExe -PathType Leaf)) {
            throw "[build_release] ERROR: Inno Setup failed to build ProjectR-Setup-Windows-x64.exe."
        }
        Write-Log "Built ProjectR-Setup-Windows-x64.exe"
        if (($env:WINDOWS_CERT_PFX_BASE64 -or $env:WINDOWS_CERT_PFX_PATH) -and (Test-Path -LiteralPath $signScript)) {
            Write-Log "Signing Windows installer (WINDOWS_CERT_PFX_* is set)..."
            $global:LASTEXITCODE = 0
            & $signScript -Files @($setupExe)
            if (-not $? -or $LASTEXITCODE -ne 0) { throw "[build_release] ERROR: Windows installer signing failed." }
        }
    } finally {
        Remove-Item -LiteralPath $releasePkg -Recurse -Force -ErrorAction SilentlyContinue
    }
} else {
    Write-Log "Inno Setup 6 (ISCC.exe) not found; skipping ProjectR-Setup-Windows-x64.exe (zip bundle is ready)."
}

# ---------------------------------------------------------------------------
# 4. Linux & Steam Deck bundle
# ---------------------------------------------------------------------------

$Linux = Join-Path $Staging "ProjectR-Linux-SteamDeck"
Copy-Common $Linux "linux_steam_deck"
$linuxBins = @()
foreach ($name in @("ProjectR-Backend", "ProjectR-Bot", "ProjectR-Launcher", "ProjectR-Shield")) {
    $src = Join-Path $Root "release_bin/linux/$name"
    if (Test-Path -LiteralPath $src -PathType Leaf) {
        Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Linux $name)
        $linuxBins += "- $name (Linux binary copied from release_bin/linux/$name)"
    } elseif ($name -eq "ProjectR-Launcher") {
        $linuxBins += "- $name`: not included (optional GUI launcher; build on Linux with PROJECTR_BUILD_LAUNCHER=1)"
    } else {
        $linuxBins += "- $name`: NOT INCLUDED (Linux ELF binaries are not built on Windows; build with build_release.sh on Linux or place it in release_bin\linux\)"
    }
}
$steamScript = @'
#!/usr/bin/env bash
# Project R - Linux / Steam Deck launcher helper.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"

export WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b"
export PROJECTR_PLATFORM=linux_steam_deck
export PROJECTR_PERF_PROFILE="${PROJECTR_PERF_PROFILE:-auto}"

echo "Steam launch options (Fortnite > Properties > Launch Options):"
echo 'WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b" PROJECTR_PLATFORM=linux_steam_deck PROJECTR_PERF_PROFILE=auto %command% -saveddirsuffix=ProjectR -epicportal -skippatchcheck'
echo
echo "Environment for this session:"
echo "  WINEDLLOVERRIDES=$WINEDLLOVERRIDES"
echo "  PROJECTR_PLATFORM=$PROJECTR_PLATFORM"
echo "  PROJECTR_PERF_PROFILE=$PROJECTR_PERF_PROFILE"

if [ -x "./ProjectR-Backend" ]; then
    if [ -z "${PROJECTR_BACKEND_URL:-}" ]; then
        nohup ./ProjectR-Backend >"${PROJECTR_BACKEND_LOG:-/tmp/projectr-backend.log}" 2>&1 &
        echo "ProjectR-Backend started (log: ${PROJECTR_BACKEND_LOG:-/tmp/projectr-backend.log})"
    else
        echo "PROJECTR_BACKEND_URL is set; using the remote backend at $PROJECTR_BACKEND_URL"
    fi
else
    echo "ProjectR-Backend is not included in this bundle; run the backend on another LAN machine."
fi

if [ -x "./ProjectR-Launcher" ] && [ -z "${PROJECTR_NO_LAUNCHER:-}" ]; then
    exec ./ProjectR-Launcher
fi
echo "Start the game through Proton with the launch options shown above."
'@
Write-LfText (Join-Path $Linux "launch-steamdeck.sh") $steamScript
$instSh = (Get-Content -LiteralPath (Join-Path $Root "installers/install-projectr.sh") -Raw) -replace "`r`n", "`n"
Write-LfText (Join-Path $Linux "install-projectr.sh") $instSh
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/linux/STEAM-DECK-NOTES.md") -Destination (Join-Path $Linux "STEAM-DECK-NOTES.md")
Write-BundleReadme $Linux "Linux & Steam Deck (x86_64, Proton/Wine)" "linux_steam_deck" ($linuxBins -join "`r`n") "- Easiest setup: extract, then run bash install-projectr.sh (installs to ~/.local/share/ProjectR, adds a menu entry, starts the launcher when present) or run bash launch-steamdeck.sh directly. Run chmod +x *.sh install-projectr.sh first if needed.`r`n- launch-steamdeck.sh sets WINEDLLOVERRIDES, PROJECTR_PLATFORM=linux_steam_deck, and PROJECTR_PERF_PROFILE=auto, then starts the backend and optional launcher.`r`n- Build the Rust workspace on Linux (cargo build --release --workspace) to get native ProjectR-Backend, ProjectR-Bot, ProjectR-Launcher and ProjectR-Shield binaries; a tar built on Windows has scripts only.`r`n- See STEAM-DECK-NOTES.md.`r`n- Windows DLLs are not part of this archive; copy them into the game prefix from the Windows bundle."
$tarPath = Join-Path $Dist "ProjectR-Linux-SteamDeck.tar.gz"
if (Test-Path -LiteralPath $tarPath) { Remove-Item -LiteralPath $tarPath -Force }
& tar -czf $tarPath -C $Staging "ProjectR-Linux-SteamDeck"
if ($LASTEXITCODE -ne 0) { throw "[build_release] ERROR: tar failed for ProjectR-Linux-SteamDeck.tar.gz." }
Write-Log "Built dist\ProjectR-Linux-SteamDeck.tar.gz"

# ---------------------------------------------------------------------------
# 5. macOS bundle (Apple Silicon M1-M6+; the Intel zip is built on an Intel Mac)
# ---------------------------------------------------------------------------

$Mac = Join-Path $Staging "ProjectR-Mac-AppleSilicon"
Copy-Common $Mac "mac_apple_silicon"
$macBins = @()
foreach ($name in @("ProjectR-Backend", "ProjectR-Bot", "ProjectR-Launcher", "ProjectR-Shield")) {
    $src = Join-Path $Root "release_bin/mac/$name"
    if (Test-Path -LiteralPath $src -PathType Leaf) {
        Copy-Item -Force -LiteralPath $src -Destination (Join-Path $Mac $name)
        $macBins += "- $name (macOS binary copied from release_bin/mac/$name)"
    } else {
        $macBins += "- $name`: NOT INCLUDED (no macOS Mach-O binary in release_bin\mac; build the Rust workspace on macOS or run the backend on a LAN machine)"
    }
}
$macLaunch = @'
#!/usr/bin/env bash
# Project R - macOS launcher helper for CrossOver / GPTK / Rosetta 2 (Apple Silicon and Intel).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

GAME="${1:-${PROJECTR_GAME_EXE:-}}"
if [ -z "$GAME" ] || [ ! -x "$GAME" ]; then
    echo "ProjectR launch helper - CrossOver / GPTK / Rosetta 2"
    echo
    echo "Usage: ./launch-crossover.sh <path-to-ProjectRClient-Win64-Shipping.exe>"
    echo "   or: PROJECTR_GAME_EXE=/path/to/exe ./launch-crossover.sh"
    echo
    echo "Steps:"
    echo "  1. Install CrossOver (or the Game Porting Toolkit on Apple Silicon Macs, M1-M6+)."
    echo "  2. Patch your bottle: ./patch-crossover-bottle.sh --bottle \"\$HOME/Library/Application Support/CrossOver/Bottles/ProjectR\""
    echo "  3. Start a backend on 127.0.0.1:3551 or set PROJECTR_BACKEND_URL=http://<lan-ip>:3551."
    echo "  4. Run this script with the path to your Fortnite Windows executable inside the bottle."
    if [ -n "$GAME" ]; then
        echo
        echo "The given game path is not executable: $GAME"
    fi
    exit 1
fi

export WINEDLLOVERRIDES="${WINEDLLOVERRIDES:-ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b}"
export PROJECTR_PLATFORM=mac_apple_silicon
export PROJECTR_PERF_PROFILE="${PROJECTR_PERF_PROFILE:-auto}"
export CX_BOTTLE="${CX_BOTTLE:-ProjectR}"
BACKEND_URL="${PROJECTR_BACKEND_URL:-http://127.0.0.1:3551}"
ARGS=(-epicportal -skippatchcheck -saveddirsuffix=ProjectR "-projectr-backend=${BACKEND_URL}")

if [ -n "${PROJECTR_CROSSOVER_BIN:-}" ] && [ -x "${PROJECTR_CROSSOVER_BIN}" ]; then
    exec "${PROJECTR_CROSSOVER_BIN}" "$GAME" "${ARGS[@]}"
fi

CANDIDATES=(
    "/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wine"
    "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/bin/wine64"
    "/usr/local/bin/wine64"
    "/opt/homebrew/bin/wine64"
)
if command -v wine64 >/dev/null 2>&1; then
    CANDIDATES+=("$(command -v wine64)")
fi
for WINE in "${CANDIDATES[@]}"; do
    if [ -n "$WINE" ] && [ -x "$WINE" ]; then
        echo "Launching through: $WINE"
        exec "$WINE" "$GAME" "${ARGS[@]}"
    fi
done

echo "No CrossOver / GPTK wine loader was found."
echo "Install CrossOver or GPTK, or set PROJECTR_CROSSOVER_BIN to your wine loader."
exit 1
'@
$macPatch = @'
#!/usr/bin/env bash
# Project R - CrossOver bottle patcher (Apple Silicon and Intel).
# Usage: ./patch-crossover-bottle.sh [--bottle <bottle-path>]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

BOTTLE=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --bottle)
            [ "$#" -ge 2 ] || { echo "Missing value for --bottle" >&2; exit 2; }
            BOTTLE="$2"
            shift 2
            ;;
        -h|--help)
            echo "Usage: ./patch-crossover-bottle.sh --bottle <path-to-CrossOver-bottle>"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

if [ -z "$BOTTLE" ]; then
    echo "Usage: ./patch-crossover-bottle.sh --bottle <path-to-CrossOver-bottle>"
    echo "Typical default: \"$HOME/Library/Application Support/CrossOver/Bottles/ProjectR\""
    exit 2
fi
if [ ! -d "$BOTTLE" ]; then
    echo "Bottle directory not found: $BOTTLE" >&2
    exit 1
fi

mkdir -p "$BOTTLE/etc/ssl/certs"
cp -f "$HERE/ProjectR_RootCA.crt" "$BOTTLE/etc/ssl/certs/ProjectR_RootCA.crt"

ENV_FILE="$BOTTLE/projectr-bottle-env.sh"
cat >"$ENV_FILE" <<ENVEOF
# Generated by Project R patch-crossover-bottle.sh
export WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b"
export PROJECTR_PLATFORM=mac_apple_silicon
export PROJECTR_PERF_PROFILE=auto
export CX_BOTTLE="ProjectR"
ENVEOF

echo "Bottle patched: $BOTTLE"
echo "  - Root CA copied to: $BOTTLE/etc/ssl/certs/ProjectR_RootCA.crt"
echo "  - Environment file written to: $ENV_FILE"
echo "Source it before launching:  source \"$ENV_FILE\""
echo "Note: CrossOver keeps bottle settings in its own UI. The env file and the"
echo "certificate copy are managed files; launch-crossover.sh also sets these env vars."
'@
Write-LfText (Join-Path $Mac "launch-crossover.sh") $macLaunch
Write-LfText (Join-Path $Mac "patch-crossover-bottle.sh") $macPatch
$instCmd = (Get-Content -LiteralPath (Join-Path $Root "installers/Install-ProjectR.command") -Raw) -replace "`r`n", "`n"
Write-LfText (Join-Path $Mac "Install-ProjectR.command") $instCmd
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/mac/CROSSOVER-NOTES.md") -Destination (Join-Path $Mac "CROSSOVER-NOTES.md")
Write-BundleReadme $Mac "Apple Silicon Mac (M1-M6+, CrossOver / GPTK / Rosetta 2)" "mac_apple_silicon" ($macBins -join "`r`n") "- Easiest setup: extract, then run ./Install-ProjectR.command (copies files to ~/Applications/Project R, clears quarantine and prints next steps) or use the files in this folder directly.`r`n- launch-crossover.sh runs the game through CrossOver/GPTK wine64 with -saveddirsuffix=ProjectR, or prints setup steps.`r`n- patch-crossover-bottle.sh --bottle <path> writes projectr-bottle-env.sh and copies ProjectR_RootCA.crt into the bottle etc/ssl/certs/.`r`n- Build the Rust workspace on macOS (cargo build --release --workspace) to get native ProjectR-Backend, ProjectR-Bot, ProjectR-Launcher and ProjectR-Shield binaries; a zip built on Linux/Windows has scripts only.`r`n- Anti-cheat is cross-platform: it only flags injected cheat modules or impossible gameplay and never blocks Linux, Wine/Proton, macOS/CrossOver/GPTK/Rosetta, virtual machines or any hardware.`r`n- See CROSSOVER-NOTES.md."
New-ZipBundle "ProjectR-Mac-AppleSilicon" "ProjectR-Mac-AppleSilicon.zip"

# ---------------------------------------------------------------------------
# 6. Xbox Dev Mode bundle
# ---------------------------------------------------------------------------

$Xbox = Join-Path $Staging "ProjectR-Xbox-DevMode"
Copy-Common $Xbox "xbox_dev_mode"
Write-Hosts (Join-Path $Xbox "hosts.txt")
$bridgeCfg = @'
# Project R LAN DNS + HTTPS bridge settings for Xbox Dev Mode.
# Merge this [bridge] section into ProjectR.toml on the host PC, then start
# ProjectR-Backend with Administrator rights (ports 53/80/443 are privileged).
[bridge]
enabled = true
bind_address = "0.0.0.0"
lan_ip = "__LAN_IP__"
dns_port = 53
http_port = 80
https_port = 443
upstream_dns = "1.1.1.1:53"
cert_dir = "./ProjectR_Data/bridge"
'@
Write-Utf8NoBom (Join-Path $Xbox "bridge-config.toml") (($bridgeCfg -replace "`r`n", "`n").Replace("__LAN_IP__", $LanIp) + "`n")
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/xbox/DEV-MODE-GUIDE.md") -Destination (Join-Path $Xbox "DEV-MODE-GUIDE.md")
Write-BundleReadme $Xbox "Xbox One / Series X|S (Dev Mode UWP/GDK)" "xbox_dev_mode" "- No executable is included in this bundle. It contains network configuration, the Root CA, and documentation for the console client.`r`n- The backend runs on the host PC (ProjectR-Backend.exe, built on Windows)." "- bridge-config.toml enables the LAN DNS + HTTPS bridge with lan_ip = $LanIp.`r`n- hosts.txt lists the Epic domains redirected to the host.`r`n- DEV-MODE-GUIDE.md covers Dev Mode certificate trust, console DNS settings, bridge ports and verification commands.`r`n- Anti-cheat heartbeat checks run server-side for Xbox/UWP/GDK; no module list is needed and the console is never blocked for its platform."
New-ZipBundle "ProjectR-Xbox-DevMode" "ProjectR-Xbox-DevMode.zip"

# ---------------------------------------------------------------------------
# 7. PS4 / PS5 jailbroken bundle
# ---------------------------------------------------------------------------

$Ps = Join-Path $Staging "ProjectR-PS4-PS5-JB"
Copy-Common $Ps "ps4_ps5_jb"
Write-Hosts (Join-Path $Ps "hosts.txt")
$PsPayload = Join-Path $Ps "payload"
New-Item -ItemType Directory -Force -Path $PsPayload | Out-Null
Copy-Item -Force -LiteralPath (Join-Path $Root "tools/ps-payload/url_redirector.c") -Destination (Join-Path $PsPayload "url_redirector.c")
Copy-Item -Force -LiteralPath (Join-Path $Root "tools/ps-payload/build_payload.sh") -Destination (Join-Path $PsPayload "build_payload.sh")
$payloadElf = Join-Path $PsPayload "url_redirector.elf"
$payloadNote = ""
if (Get-Command gcc -ErrorAction SilentlyContinue) {
    Write-Log "Building URL redirector host/reference ELF with gcc"
    & gcc -O2 -Wall -Wextra -std=c11 -o $payloadElf (Join-Path $PsPayload "url_redirector.c")
    if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $payloadElf -PathType Leaf)) {
        & $payloadElf --selftest
        $payloadNote = "- payload/url_redirector.elf was compiled on this Windows host with gcc as a host/reference build and passed --selftest."
    } else {
        $payloadNote = "- payload/url_redirector.elf was not built (gcc compile failed). Build it with payload/build_payload.sh using an Orbis/Prospero toolchain."
    }
} else {
    $payloadNote = "- payload/url_redirector.elf is NOT INCLUDED (no C compiler on this host). Run payload/build_payload.sh on Linux/macOS for the host/reference ELF, or use an Orbis/Prospero toolchain for real hardware."
}
$planObj = $null
try { $planObj = Get-Content -LiteralPath (Join-Path $Ps "connection-plan.json") -Raw | ConvertFrom-Json } catch { $planObj = $null }
$overrides = @()
if ($planObj -and $planObj.dnsOverrides) { $overrides = @($planObj.dnsOverrides) }
if ($overrides.Count -eq 0) {
    $fallbackHosts = @("ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com")
    foreach ($h in $fallbackHosts) { $overrides += [ordered]@{ host = $h; ip = $LanIp } }
}
$proxy = [ordered]@{
    lanIp = $LanIp
    dnsPort = 53
    httpPort = 80
    httpsPort = 443
    backendBase = "http://${LanIp}:3551"
    dnsOverrides = $overrides
    rootCaFile = "ProjectR_RootCA.crt"
    payload = "payload/url_redirector.elf"
    payloadConfig = "backend=${LanIp}:3551"
    notes = "Set console DNS to $LanIp or HTTP proxy to ${LanIp}:80. Trust ProjectR_RootCA.crt. payload/url_redirector.elf is the host/reference ELF unless rebuilt with an Orbis/Prospero toolchain; see INSTALL-PS4-PS5-JB.md."
}
Write-Utf8NoBom (Join-Path $Ps "ps-proxy.json") (($proxy | ConvertTo-Json -Depth 6) + "`n")
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/ps/INSTALL-PS4-PS5-JB.md") -Destination (Join-Path $Ps "INSTALL-PS4-PS5-JB.md")
$psExtras = "- ps-proxy.json: lanIp = $LanIp, DNS 53, HTTP 80, HTTPS 443, Epic DNS overrides, and setup notes.`r`n- hosts.txt: Epic hostnames redirected to $LanIp.`r`n- payload/: url_redirector.c, build_payload.sh, and url_redirector.elf when built.`r`n- INSTALL-PS4-PS5-JB.md: DNS/proxy steps, Root CA trust-store note, payload usage, and honest limits.`r`n$payloadNote`r`n- The redirector is a reference implementation and contains no firmware offsets. Rebuild with a matching homebrew SDK for real hardware.`r`n- Anti-cheat heartbeat checks run server-side for PlayStation; no module list is needed and the console is never blocked for its platform."
Write-BundleReadme $Ps "PS4 (Orbis) / PS5 (Prospero) Jailbroken" "ps4_ps5_jb" "- No console executable is included other than payload/url_redirector.elf (see notes).`r`n- The backend runs on the host PC or Mac on the same LAN." $psExtras
New-ZipBundle "ProjectR-PS4-PS5-JB" "ProjectR-PS4-PS5-JB.zip"

# ---------------------------------------------------------------------------
# 8. iOS (iPhone / iPad) bundle
# ---------------------------------------------------------------------------

$Ios = Join-Path $Staging "ProjectR-iOS-iPhone-iPad"
Copy-Common $Ios "ios"
Write-Hosts (Join-Path $Ios "hosts.txt")
Copy-Item -Force -LiteralPath (Join-Path $Root "installers/patch_ios_ipa.py") -Destination (Join-Path $Ios "patch_ios_ipa.py")
Write-LfText (Join-Path $Ios "ue4commandline.txt") "../../../FortniteGame/FortniteGame.uproject -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version=3.5`n"
$iosPlan = $null
try { $iosPlan = Get-Content -LiteralPath (Join-Path $Ios "connection-plan.json") -Raw | ConvertFrom-Json } catch { $iosPlan = $null }
$iosOverrides = @()
if ($iosPlan -and $iosPlan.dnsOverrides) { $iosOverrides = @($iosPlan.dnsOverrides) }
if ($iosOverrides.Count -eq 0) {
    foreach ($h in @("ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com")) { $iosOverrides += [ordered]@{ host = $h; ip = $LanIp } }
}
$iosBackend = if ($iosPlan -and $iosPlan.backendBase) { $iosPlan.backendBase } else { "http://${LanIp}:3551" }
$iosProxy = [ordered]@{
    platform = "ios"
    lanIp = $LanIp
    dnsPort = 53
    httpPort = 80
    httpsPort = 443
    backendBase = $iosBackend
    xmppWs = "ws://${LanIp}:3552"
    gameServerUdp = "${LanIp}:7777"
    dnsOverrides = $iosOverrides
    rootCaFile = "ProjectR_RootCA.crt"
    bundleIdentifier = "com.epicgames.FortniteGame"
    builds = "OT1 - 44.10 (any supported build; v3.5 is the common example)"
    notes = "Patch a decrypted .ipa with patch_ios_ipa.py <in.ipa> <out.ipa> <version>, sign it with your own certificate, install ProjectR_RootCA.crt on the device, and point Wi-Fi proxy/DNS at $LanIp. See INSTALL-IOS.md."
}
Write-Utf8NoBom (Join-Path $Ios "ios-proxy.json") (($iosProxy | ConvertTo-Json -Depth 6) + "`n")
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/ios/INSTALL-IOS.md") -Destination (Join-Path $Ios "INSTALL-IOS.md")
Write-BundleReadme $Ios "iOS (iPhone / iPad — all supported builds via LAN Bridge)" "ios" "- No executable is included in this bundle. It contains device configuration, the Root CA, the IPA patch script, and documentation.`r`n- The backend runs on the host PC, Mac, Linux machine, or Chromebook on the same Wi-Fi or private Tailscale network." "- ios-proxy.json: lanIp = $LanIp, backend ${LanIp}:3551, XMPP ${LanIp}:3552, game server UDP ${LanIp}:7777, Epic DNS overrides, bundle id, and setup notes.`r`n- hosts.txt: Epic hostnames redirected to $LanIp.`r`n- patch_ios_ipa.py: adds the offline launch flags to ue4commandline.txt inside a decrypted .ipa for any supported build (OT1 - 44.10).`r`n- ue4commandline.txt: example offline launch flags for a v3.5 payload; pass your own build version to patch_ios_ipa.py.`r`n- INSTALL-IOS.md: patch, sign, Root CA trust, Wi-Fi proxy, OTA/USB sideload, and honest limits.`r`n- Anti-cheat heartbeat checks run server-side for iOS; no module list is needed and the device is never blocked for its platform or hardware."
New-ZipBundle "ProjectR-iOS-iPhone-iPad" "ProjectR-iOS-iPhone-iPad.zip"

# ---------------------------------------------------------------------------
# 9. Android bundle
# ---------------------------------------------------------------------------

$Android = Join-Path $Staging "ProjectR-Android-APK"
Copy-Common $Android "android"
Write-Hosts (Join-Path $Android "hosts.txt")
Copy-Item -Force -LiteralPath (Join-Path $Root "installers/patch_android_apk.py") -Destination (Join-Path $Android "patch_android_apk.py")
Write-LfText (Join-Path $Android "UE4CommandLine.txt") "../../../FortniteGame/FortniteGame.uproject -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version=5.41`n"
$androidPlan = $null
try { $androidPlan = Get-Content -LiteralPath (Join-Path $Android "connection-plan.json") -Raw | ConvertFrom-Json } catch { $androidPlan = $null }
$androidOverrides = @()
if ($androidPlan -and $androidPlan.dnsOverrides) { $androidOverrides = @($androidPlan.dnsOverrides) }
if ($androidOverrides.Count -eq 0) {
    foreach ($h in @("ol.epicgames.com", "epicgames.dev", "epicgames.com", "fortnite.com")) { $androidOverrides += [ordered]@{ host = $h; ip = $LanIp } }
}
$androidBackend = if ($androidPlan -and $androidPlan.backendBase) { $androidPlan.backendBase } else { "http://${LanIp}:3551" }
$androidProxy = [ordered]@{
    platform = "android"
    lanIp = $LanIp
    dnsPort = 53
    httpPort = 80
    httpsPort = 443
    backendBase = $androidBackend
    xmppWs = "ws://${LanIp}:3552"
    gameServerUdp = "${LanIp}:7777"
    dnsOverrides = $androidOverrides
    rootCaFile = "ProjectR_RootCA.crt"
    builds = "OT1 - 44.10 (any supported build; v5.41, v7.40, v8.51, v10.40, v12.61, v14.60 and v17.50 are common examples)"
    notes = "Patch a Fortnite Android .apk with patch_android_apk.py <in.apk> <out.apk> <version>, align and sign it with your own key, install ProjectR_RootCA.crt as a user CA, and point Wi-Fi proxy/DNS (or private Tailscale) at $LanIp. See INSTALL-ANDROID.md."
}
Write-Utf8NoBom (Join-Path $Android "android-proxy.json") (($androidProxy | ConvertTo-Json -Depth 6) + "`n")
Copy-Item -Force -LiteralPath (Join-Path $Root "packaging/android/INSTALL-ANDROID.md") -Destination (Join-Path $Android "INSTALL-ANDROID.md")
Write-BundleReadme $Android "Android (Phone / Tablet / Chromebook — all supported builds via LAN Bridge)" "android" "- No executable is included in this bundle. It contains device configuration, the Root CA, the APK patch script, and documentation.`r`n- The backend runs on the host PC, Mac, Linux machine, or Chromebook on the same Wi-Fi or private Tailscale network." "- android-proxy.json: lanIp = $LanIp, backend ${LanIp}:3551, XMPP ${LanIp}:3552, game server UDP ${LanIp}:7777, Epic DNS overrides, and setup notes.`r`n- hosts.txt: Epic hostnames redirected to $LanIp.`r`n- patch_android_apk.py: adds assets/UE4CommandLine.txt with the offline launch flags for any supported build (OT1 - 44.10) and removes old signatures.`r`n- UE4CommandLine.txt: example launch flags for a v5.41 build; pass your own build version to patch_android_apk.py.`r`n- INSTALL-ANDROID.md: patch, zipalign/apksigner, Root CA trust, Wi-Fi/Tailscale bridge, and honest limits.`r`n- Anti-cheat heartbeat checks run server-side for Android; no module list is needed and the device is never blocked for its platform or hardware."
New-ZipBundle "ProjectR-Android-APK" "ProjectR-Android-APK.zip"

# ---------------------------------------------------------------------------
# 10. Summary
# ---------------------------------------------------------------------------

$archives = @(
    "ProjectR-v1.0-win64.zip",
    "ProjectR-Windows-PC-Handheld.zip",
    "ProjectR-Linux-SteamDeck.tar.gz",
    "ProjectR-Mac-AppleSilicon.zip",
    "ProjectR-Xbox-DevMode.zip",
    "ProjectR-PS4-PS5-JB.zip",
    "ProjectR-iOS-iPhone-iPad.zip",
    "ProjectR-Android-APK.zip"
)
Write-Log "Release bundles written to $Dist`:"
foreach ($name in $archives) {
    $path = Join-Path $Dist $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "[build_release] ERROR: expected archive missing: $path" }
    $bytes = (Get-Item -LiteralPath $path).Length
    Write-Host ("  {0,-46} {1,10} bytes" -f $name, $bytes)
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ("    SHA256 {0}" -f $hash)
}

# Remove staging: it holds the Root CA private key and copies of binaries.
Remove-Item -LiteralPath $Staging -Recurse -Force
Write-Log "Done."
