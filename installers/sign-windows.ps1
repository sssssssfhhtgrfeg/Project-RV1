# Project R - optional Authenticode code signing for Windows binaries.
#
# Called by build_release.ps1 when a certificate is configured. Signing is
# skipped without error when no certificate secret is set, so unsigned local
# builds keep working.
#
# Environment:
#   WINDOWS_CERT_PFX_BASE64   base64 of a .pfx (recommended for CI secrets)
#   WINDOWS_CERT_PFX_PATH     path to a .pfx on disk (alternative)
#   WINDOWS_CERT_PASSWORD     password for the .pfx
#
# Usage:
#   pwsh -File installers\sign-windows.ps1 -Files target\release\ProjectR-Launcher.exe, ...

param(
    [Parameter(Mandatory = $true)]
    [string[]]$Files,
    [string]$TimestampUrl = "http://timestamp.digicert.com"
)

$ErrorActionPreference = "Stop"

$pfxBase64 = $env:WINDOWS_CERT_PFX_BASE64
$pfxPath = $env:WINDOWS_CERT_PFX_PATH
$password = if ($null -eq $env:WINDOWS_CERT_PASSWORD) { "" } else { $env:WINDOWS_CERT_PASSWORD }

if ([string]::IsNullOrWhiteSpace($pfxBase64) -and [string]::IsNullOrWhiteSpace($pfxPath)) {
    Write-Host "[sign] Code signing skipped: set WINDOWS_CERT_PFX_BASE64 (or WINDOWS_CERT_PFX_PATH) and WINDOWS_CERT_PASSWORD to sign."
    exit 0
}

$signtool = $null
$cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -First 1
if ($cmd) { $signtool = $cmd.Source }
if (-not $signtool) {
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (Test-Path -LiteralPath $kits) {
        $signtool = Get-ChildItem -LiteralPath $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' } |
            Sort-Object FullName -Descending |
            Select-Object -First 1 -ExpandProperty FullName
    }
}
if (-not $signtool) {
    Write-Error "[sign] signtool.exe was not found. Install the Windows SDK (Desktop development with C++) or run from a Developer PowerShell."
    exit 1
}
Write-Host "[sign] Using $signtool"

$tempPfx = $null
$usePfx = $pfxPath
if ([string]::IsNullOrWhiteSpace($usePfx)) {
    $tempPfx = Join-Path ([System.IO.Path]::GetTempPath()) ("projectr-sign-" + [guid]::NewGuid().ToString("N") + ".pfx")
    [System.IO.File]::WriteAllBytes($tempPfx, [Convert]::FromBase64String($pfxBase64))
    $usePfx = $tempPfx
}
if (-not (Test-Path -LiteralPath $usePfx -PathType Leaf)) {
    Write-Error "[sign] Certificate file not found: $usePfx"
    exit 1
}

$signed = 0
try {
    foreach ($file in $Files) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
            Write-Host "[sign] skip missing $file"
            continue
        }
        $resolved = (Resolve-Path -LiteralPath $file).Path
        $signArgs = @("sign", "/fd", "SHA256", "/f", $usePfx, "/p", $password, "/tr", $TimestampUrl, "/td", "SHA256", $resolved)
        & $signtool @signArgs
        if ($LASTEXITCODE -ne 0) {
            throw "[sign] signtool failed for $resolved (exit $LASTEXITCODE)"
        }
        Write-Host "[sign] signed $resolved"
        $signed++
    }
} finally {
    if ($tempPfx -and (Test-Path -LiteralPath $tempPfx)) {
        Remove-Item -LiteralPath $tempPfx -Force -ErrorAction SilentlyContinue
    }
}

Write-Host "[sign] Signed $signed file(s) with SHA-256 and timestamp $TimestampUrl."
if ($env:GITHUB_STEP_SUMMARY) {
    "Windows code signing: $signed file(s) signed (SHA-256, timestamp $TimestampUrl)." | Add-Content -Path $env:GITHUB_STEP_SUMMARY
}
exit 0
