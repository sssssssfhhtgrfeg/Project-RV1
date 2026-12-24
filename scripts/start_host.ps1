#Requires -Version 5.1
param(
    [int]$HttpPort = 3551,
    [int]$XmppPort = 3552,
    [int]$GameServerPort = 7777,
    [switch]$ConfigureFirewall
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
Set-Location $RootDir

Write-Host "=== Project-RV1 Production Host Supervisor ===" -ForegroundColor Cyan

function New-RandomHex([int]$ByteCount) {
    $bytes = New-Object byte[] $ByteCount
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($bytes)
    } finally {
        $rng.Dispose()
    }
    return (-join ($bytes | ForEach-Object { $_.ToString("x2") }))
}

function Get-EnvTextValue([string]$Text, [string]$Name) {
    if ($null -eq $Text) { return "" }
    $pattern = "(?m)^\s*" + [regex]::Escape($Name) + "\s*=\s*(.*?)\s*$"
    $match = [regex]::Match($Text, $pattern)
    if (-not $match.Success) { return "" }
    return $match.Groups[1].Value.Trim().Trim('"').Trim("'")
}

$EnvFile = Join-Path $RootDir ".env"
$EnvText = ""
if (Test-Path $EnvFile) {
    $EnvText = Get-Content -Path $EnvFile -Raw
    if ($null -eq $EnvText) { $EnvText = "" }
    $EnvText = $EnvText.TrimStart([char]0xFEFF)
} else {
    Write-Host "[!] Missing .env file. Generating secure defaults..." -ForegroundColor Yellow
    $RewardSecret = New-RandomHex 32
    $AdminToken = New-RandomHex 24
    $EnvText = @"
PROJECTR_HTTP_PORT=$HttpPort
PROJECTR_XMPP_PORT=$XmppPort
PROJECTR_REWARD_HMAC_SECRET=$RewardSecret
PROJECTR_ADMIN_TOKEN=$AdminToken
PROJECTR_ADMIN_API_KEY=$AdminToken
RUST_LOG=info
"@
    Set-Content -Path $EnvFile -Value $EnvText -Encoding UTF8
    Write-Host "[+] Created .env with PROJECTR_REWARD_HMAC_SECRET and PROJECTR_ADMIN_TOKEN." -ForegroundColor Green
}

$EnvChanged = $false
if ([string]::IsNullOrWhiteSpace((Get-EnvTextValue $EnvText "PROJECTR_REWARD_HMAC_SECRET"))) {
    $RewardSecret = New-RandomHex 32
    $EnvText = $EnvText.TrimEnd() + "`r`nPROJECTR_REWARD_HMAC_SECRET=$RewardSecret`r`n"
    $EnvChanged = $true
}
$AdminTokenValue = Get-EnvTextValue $EnvText "PROJECTR_ADMIN_TOKEN"
if ([string]::IsNullOrWhiteSpace($AdminTokenValue)) {
    $AdminTokenValue = Get-EnvTextValue $EnvText "PROJECTR_ADMIN_API_KEY"
}
if ([string]::IsNullOrWhiteSpace($AdminTokenValue)) {
    $AdminTokenValue = New-RandomHex 24
}
if ([string]::IsNullOrWhiteSpace((Get-EnvTextValue $EnvText "PROJECTR_ADMIN_TOKEN"))) {
    $EnvText = $EnvText.TrimEnd() + "`r`nPROJECTR_ADMIN_TOKEN=$AdminTokenValue`r`n"
    $EnvChanged = $true
}
if ([string]::IsNullOrWhiteSpace((Get-EnvTextValue $EnvText "PROJECTR_ADMIN_API_KEY"))) {
    $EnvText = $EnvText.TrimEnd() + "`r`nPROJECTR_ADMIN_API_KEY=$AdminTokenValue`r`n"
    $EnvChanged = $true
}
if ($EnvChanged) {
    Set-Content -Path $EnvFile -Value $EnvText -Encoding UTF8
    Write-Host "[+] Updated .env with canonical PROJECTR_* runtime secrets." -ForegroundColor Green
}

Get-Content $EnvFile | ForEach-Object {
    $line = $_.TrimStart([char]0xFEFF)
    if ($line -match "^\s*([^#][^=]+)=(.*)$") {
        $name = $matches[1].Trim()
        $value = $matches[2].Trim().Trim('"').Trim("'")
        [Environment]::SetEnvironmentVariable($name, $value, "Process")
    }
}

# Resolve the configured SQLite path (default ProjectR_Data/projectr.db).
$DbDir = Join-Path $RootDir "ProjectR_Data"
$TomlPath = Join-Path $RootDir "ProjectR.toml"
if (Test-Path $TomlPath) {
    $TomlText = Get-Content -Path $TomlPath -Raw
    $DbMatch = [regex]::Match($TomlText, '(?m)^\s*database_dir\s*=\s*"([^"]+)"')
    if ($DbMatch.Success) {
        $DbDir = Join-Path $RootDir $DbMatch.Groups[1].Value
    }
}
$DbPath = Join-Path $DbDir "projectr.db"
$LegacyDbPath = Join-Path $DbDir "project_r.sqlite"
if (-not (Test-Path $DbPath) -and (Test-Path $LegacyDbPath)) {
    $DbPath = $LegacyDbPath
}

function Test-SqliteIntegrity([string]$Path) {
    if (-not (Test-Path $Path)) { return $false }
    if (-not (Get-Command sqlite3 -ErrorAction SilentlyContinue)) {
        Write-Host "[!] sqlite3 CLI not found; skipping PRAGMA integrity_check for $Path" -ForegroundColor Yellow
        return $true
    }
    Write-Host "[*] Checking SQLite WAL database at $Path..." -ForegroundColor Gray
    $Check = (& sqlite3 $Path "PRAGMA integrity_check;" 2>&1 | Out-String).Trim()
    if ($Check -ne "ok") {
        throw "SQLite integrity check failed for ${Path}: $Check"
    }
    Write-Host "[+] SQLite integrity: OK" -ForegroundColor Green
    return $true
}

if ($ConfigureFirewall) {
    Write-Host "[*] Configuring Windows Defender Firewall rules..." -ForegroundColor Cyan
    New-NetFirewallRule -DisplayName "Project-RV1 HTTP/MCP" -Direction Inbound -Protocol TCP -LocalPort $HttpPort -Action Allow -ErrorAction SilentlyContinue | Out-Null
    New-NetFirewallRule -DisplayName "Project-RV1 XMPP" -Direction Inbound -Protocol TCP -LocalPort $XmppPort -Action Allow -ErrorAction SilentlyContinue | Out-Null
    New-NetFirewallRule -DisplayName "Project-RV1 GameServer UDP" -Direction Inbound -Protocol UDP -LocalPort $GameServerPort -Action Allow -ErrorAction SilentlyContinue | Out-Null
    Write-Host "[+] Firewall rules active for ports $HttpPort, $XmppPort (TCP) and $GameServerPort (UDP)." -ForegroundColor Green
}

$BackendExe = Join-Path $RootDir "target\release\ProjectR-Backend.exe"
if (-not (Test-Path $BackendExe)) {
    $LegacyExe = Join-Path $RootDir "target\release\project-r-backend.exe"
    if (Test-Path $LegacyExe) {
        $BackendExe = $LegacyExe
    }
}
if (-not (Test-Path $BackendExe)) {
    Write-Host "[*] Release binary not found. Building ProjectR-Backend..." -ForegroundColor Yellow
    & cargo build --release --bin ProjectR-Backend
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release --bin ProjectR-Backend failed with exit code $LASTEXITCODE"
    }
}

$IntegrityChecked = $false
if (Test-Path $DbPath) {
    $IntegrityChecked = Test-SqliteIntegrity $DbPath
}

Write-Host "[+] Starting Project-RV1 Backend on configured host (:${HttpPort} / XMPP :${XmppPort})..." -ForegroundColor Green
while ($true) {
    $Proc = Start-Process -FilePath $BackendExe -NoNewWindow -PassThru
    if (-not $IntegrityChecked) {
        # Fresh databases are created during startup; verify them once ready.
        for ($Attempt = 0; $Attempt -lt 30 -and -not $Proc.HasExited; $Attempt++) {
            Start-Sleep -Milliseconds 500
            if (Test-Path $DbPath) { break }
        }
        if (Test-Path $DbPath) {
            $IntegrityChecked = Test-SqliteIntegrity $DbPath
        }
    }
    $Proc.WaitForExit()
    $ExitCode = $Proc.ExitCode
    Write-Host "[!] Backend exited with code $ExitCode. Restarting in 2 seconds..." -ForegroundColor Red
    Start-Sleep -Seconds 2
}
