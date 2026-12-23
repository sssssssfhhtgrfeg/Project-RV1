# Project R - Windows runtime prerequisites helper.
# Installs or checks the Microsoft runtimes used by the Windows bundle:
#   - Visual C++ 2015-2022 Redistributable (x64)
#   - .NET Desktop Runtime 10 (for the optional Backport Studio helper)
#   - DirectX End-User Runtime (legacy D3DX/D3DCompile components)
# Run from an elevated or normal PowerShell:
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\Install-ProjectR-Prereqs.ps1
param(
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
$failed = 0

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    (New-Object Security.Principal.WindowsPrincipal($id)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Install-WingetPackage([string]$Id, [string]$Label) {
    if ($CheckOnly) {
        Write-Host "[check] $Label ($Id): install with winget install --id $Id -e"
        return
    }
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        Write-Host "[warn] winget not found; install $Label manually."
        $script:failed++
        return
    }
    Write-Host "[install] $Label ($Id)..."
    & winget install --id $Id --exact --silent --accept-package-agreements --accept-source-agreements
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[warn] winget could not install $Label (exit $LASTEXITCODE). Install it manually if needed."
        $script:failed++
    }
}

# DirectX legacy DLLs (d3dx9, XInput, D3DCompiler) are required by older Fortnite builds.
$d3dcompiler = Join-Path $env:SystemRoot 'System32\d3dcompiler_47.dll'
if (Test-Path $d3dcompiler) {
    Write-Host "[ok] DirectX D3DCompiler is present."
} else {
    Install-WingetPackage 'Microsoft.DirectX' 'DirectX End-User Runtime'
}

# VC++ runtime is present on most PCs; check the x64 runtime file before installing.
$vcruntime = Join-Path $env:SystemRoot 'System32\vcruntime140_1.dll'
if (Test-Path $vcruntime) {
    Write-Host "[ok] Visual C++ x64 runtime is present."
} else {
    Install-WingetPackage 'Microsoft.VCRedist.2015+.x64' 'Visual C++ Redistributable x64'
}

if (-not $CheckOnly) {
    Install-WingetPackage 'Microsoft.DotNet.DesktopRuntime.10' '.NET Desktop Runtime 10'
}

Write-Host ""
if ($CheckOnly) {
    Write-Host "Check complete. Run without -CheckOnly to install missing packages."
} elseif ($failed -gt 0) {
    Write-Host "$failed package(s) need manual installation. Project R still runs without Backport Studio."
} else {
    Write-Host "All prerequisites are ready. Start ProjectR-Launcher.exe or Launch-ProjectR.bat."
}
if (-not (Test-Admin)) {
    Write-Host "[note] Some installers may ask for administrator approval (UAC)."
}
