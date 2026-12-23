# Installs the Project R local Root CA (ProjectR_RootCA.crt) into the Windows
# certificate store. Run it from the Windows bundle, or pass -CertPath.
# Local loopback play does not need this. It is for the LAN HTTPS bridge.
param(
    [string]$CertPath = "",
    [ValidateSet("LocalMachine", "CurrentUser")]
    [string]$Scope = "LocalMachine",
    [switch]$Elevated
)

$ErrorActionPreference = "Stop"

function Test-IsAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Find-RootCa {
    param([string]$Requested)
    if ($Requested) {
        $resolved = Resolve-Path -LiteralPath $Requested -ErrorAction SilentlyContinue
        if ($resolved) { return $resolved.Path }
        throw "Certificate not found: $Requested"
    }

    $here = $PSScriptRoot
    if (-not $here) { $here = (Get-Location).Path }
    $parent = Split-Path -Parent $here
    $cwd = (Get-Location).Path
    $candidates = @(
        (Join-Path $here "ProjectR_RootCA.crt"),
        (Join-Path $parent "ProjectR_RootCA.crt"),
        (Join-Path $cwd "ProjectR_RootCA.crt"),
        (Join-Path $here "ProjectR_Data\bridge\ProjectR_RootCA.crt"),
        (Join-Path $parent "ProjectR_Data\bridge\ProjectR_RootCA.crt"),
        (Join-Path $cwd "ProjectR_Data\bridge\ProjectR_RootCA.crt")
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }

    Write-Host "ProjectR_RootCA.crt was not found. Generating it with ProjectR-Shield..."
    $outDir = Join-Path $here "ProjectR_Data\bridge"
    $generated = $false
    $shieldPaths = @(
        (Join-Path $here "ProjectR-Shield.exe"),
        (Join-Path $parent "ProjectR-Shield.exe"),
        (Join-Path $cwd "ProjectR-Shield.exe"),
        (Join-Path $here "ProjectR-Shield"),
        (Join-Path $parent "ProjectR-Shield"),
        (Join-Path $cwd "ProjectR-Shield")
    )
    foreach ($shield in $shieldPaths) {
        if ($shield -and (Test-Path -LiteralPath $shield -PathType Leaf)) {
            & $shield gen-ca $outDir | Out-Null
            if ($LASTEXITCODE -eq 0) { $generated = $true; break }
        }
    }
    if (-not $generated) {
        $shieldCommand = Get-Command "ProjectR-Shield" -ErrorAction SilentlyContinue
        if ($shieldCommand) {
            & $shieldCommand.Source gen-ca $outDir | Out-Null
            if ($LASTEXITCODE -eq 0) { $generated = $true }
        }
    }
    if (-not $generated) {
        $cargo = Get-Command "cargo" -ErrorAction SilentlyContinue
        $repo = $null
        foreach ($dir in @($cwd, $here, $parent)) {
            if ($dir -and (Test-Path -LiteralPath (Join-Path $dir "project-r-shield\Cargo.toml"))) {
                $repo = $dir
                break
            }
        }
        if ($cargo -and $repo) {
            Push-Location $repo
            try {
                & cargo run --quiet -p project-r-shield -- gen-ca $outDir | Out-Null
                if ($LASTEXITCODE -eq 0) { $generated = $true }
            } finally {
                Pop-Location
            }
        }
    }

    $generatedCert = Join-Path $outDir "ProjectR_RootCA.crt"
    if (Test-Path -LiteralPath $generatedCert -PathType Leaf) {
        return (Resolve-Path -LiteralPath $generatedCert).Path
    }
    throw "Could not find or generate ProjectR_RootCA.crt. Start ProjectR-Backend once, or pass -CertPath."
}

if ($Scope -eq "LocalMachine" -and -not (Test-IsAdmin)) {
    $certFile = Find-RootCa -Requested $CertPath
    Write-Host "Administrator rights are needed for LocalMachine. Opening a UAC prompt..."
    $argList = @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", ('"' + $PSCommandPath + '"'),
        "-Scope", "LocalMachine",
        "-CertPath", ('"' + $certFile + '"'),
        "-Elevated"
    )
    $proc = Start-Process -FilePath "powershell.exe" -Verb RunAs -ArgumentList $argList -Wait -PassThru
    exit $proc.ExitCode
}

$certFile = Find-RootCa -Requested $CertPath
$store = if ($Scope -eq "LocalMachine") { "Cert:\LocalMachine\Root" } else { "Cert:\CurrentUser\Root" }
Write-Host "Certificate: $certFile"
Write-Host "Store:       $store"
$imported = Import-Certificate -FilePath $certFile -CertStoreLocation $store
$installed = Get-ChildItem -Path $store |
    Where-Object { $_.Thumbprint -eq $imported.Thumbprint } |
    Select-Object -First 1
if (-not $installed) {
    throw "Certificate import failed."
}
Write-Host ""
Write-Host "Installed Project R Root CA."
Write-Host ("Subject:    " + $installed.Subject)
Write-Host ("Thumbprint: " + $installed.Thumbprint)
Write-Host ("Expires:    " + $installed.NotAfter)
Write-Host ""
Write-Host "To remove it later, run this in PowerShell:"
Write-Host ("Get-ChildItem " + $store + " | Where-Object { `$_.Thumbprint -eq '" + $installed.Thumbprint + "' } | Remove-Item")
exit 0
