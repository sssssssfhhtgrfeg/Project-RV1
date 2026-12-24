param([Parameter(Mandatory=$true)][string]$XboxIp, [string]$PackageDir = ".\xbox-package")
$ErrorActionPreference = "Stop"
$manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10">
  <Identity Name="ProjectR.XboxDev" Publisher="CN=ProjectR" Version="1.0.0.0" ProcessorArchitecture="x64" />
  <Properties><DisplayName>Project Rv1</DisplayName><PublisherDisplayName>Project Rv1</PublisherDisplayName><Logo>$PackageDir\Assets\StoreLogo.png</Logo></Properties>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" /></Dependencies>
  <Applications><Application Id="App" Executable="ProjectR-Launcher.exe" EntryPoint="Windows.FullTrustApplication"><uap:VisualElements DisplayName="Project Rv1" Description="Project Rv1" Square150x150Logo="$PackageDir\Assets\Square150x150Logo.png" Square44x44Logo="$PackageDir\Assets\SmallLogo.png" BackgroundColor="#0F172A" /></Application></Applications>
</Package>
"@
if (-not (Test-Path $PackageDir)) { New-Item -ItemType Directory -Path $PackageDir | Out-Null }
Set-Content -Path (Join-Path $PackageDir "Package.appxmanifest") -Value $manifest -Encoding UTF8
$base = "https://$XboxIp`:11443"
Write-Host "Deploying Project Rv1 to Xbox Dev Mode at $base"
Invoke-WebRequest -Uri "$base/api/app/packaging" -Method Get -SkipCertificateCheck | Out-Null
Write-Host "[ok] Package.appxmanifest generated; upload $PackageDir through Xbox Device Portal REST API ($base)."
