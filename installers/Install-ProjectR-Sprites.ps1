param(
  [string]$Dest = (Join-Path (Get-Location) 'cache\cosmetics\icons'),
  [string]$Url = 'https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Released-Sprites.zip',
  [switch]$Force
)
$ErrorActionPreference = 'Stop'
try {
  $existing = 0
  if (Test-Path -LiteralPath $Dest) {
    $existing = @(Get-ChildItem -LiteralPath $Dest -Filter '*.png' -File -ErrorAction SilentlyContinue).Count
  }
  if (-not $Force -and $existing -ge 16000) {
    Write-Host "Released sprites already installed ($existing PNGs)."
    exit 0
  }
  Write-Host "Downloading released sprite pack..."
  $tmp = Join-Path $env:TEMP ("projectr-sprites-" + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Force -Path $tmp | Out-Null
  $zip = Join-Path $tmp 'ProjectR-Released-Sprites.zip'
  Invoke-WebRequest -Uri $Url -OutFile $zip -UseBasicParsing
  Expand-Archive -LiteralPath $zip -DestinationPath $tmp -Force
  $icons = Join-Path $tmp 'icons'
  if (-not (Test-Path -LiteralPath $icons)) { throw 'Sprite pack has no icons folder.' }
  New-Item -ItemType Directory -Force -Path $Dest | Out-Null
  Copy-Item -Path (Join-Path $icons '*.png') -Destination $Dest -Force
  $count = @(Get-ChildItem -LiteralPath $Dest -Filter '*.png' -File).Count
  Write-Host "Installed released sprites: $count PNGs in $Dest"
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
} catch {
  Write-Warning ("Sprite pack was not installed: " + $_.Exception.Message)
  Write-Host "You can still use Sync Metadata + Sprites in the portal to download sprites later."
}
