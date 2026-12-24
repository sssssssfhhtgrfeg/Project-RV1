# Verify Project-RV1 has no tracked proprietary/game files, databases, dumps,
# live env files, or high-confidence hardcoded secrets.
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $Root
$failed = $false
function Bad([string]$Message) { Write-Host "[verify_clean_repo] ERROR: $Message" -ForegroundColor Red; $script:failed = $true }

$tracked = & git ls-files
foreach ($f in $tracked) {
    if ($f -match '(^|/)\.env(\..*)?$' -and $f -notmatch '(^|/)\.env\.example$') { Bad "tracked env file: $f" }
    if ($f -match '(?i)\.(db|db-wal|db-shm|db\.bak|sqlite|sqlite3|dmp|pak|utoc|ucas|sig)$') { Bad "tracked forbidden file: $f" }
    if ($f -match '(?i)(^|/)oo2core[^/]*\.dll$' -or $f -match '(?i)FortniteClient[^/]*\.exe$') { Bad "tracked proprietary binary: $f" }
}

$untracked = & git ls-files --others --exclude-standard
foreach ($f in $untracked) {
    if ($f -match '(?i)(\.(pak|utoc|ucas|sig|db|db-wal|db-shm|db\.bak|dmp|sqlite|sqlite3)$|^oo2core.*\.dll$|^FortniteClient.*\.exe$|(^|/)\.env$)') { Bad "workspace contains forbidden file: $f" }
}

$patterns = @(
    'ghp_[A-Za-z0-9]{30,}',
    'github_pat_[A-Za-z0-9_]{30,}',
    'sk-[A-Za-z0-9]{24,}',
    'mfa\.[A-Za-z0-9_-]{60,}',
    '[MN][A-Za-z0-9]{23}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,}',
    '-----BEGIN ([A-Z]+ )?PRIVATE KEY-----',
    'AES_KEY\s*=\s*["'']?[0-9a-fA-F]{32,}'
)
foreach ($pat in $patterns) {
    $hits = & git grep -InE -- $pat -- ':!*.md' ':!website*/public/*' ':!project-r-gameserver/tests/*' 2>$null
    if ($LASTEXITCODE -eq 0 -and $hits) { foreach ($line in $hits) { Bad "possible hardcoded secret: $line" } }
}

if ($failed) { Write-Host "[verify_clean_repo] FAILED"; exit 1 }
Write-Host "[verify_clean_repo] OK: no forbidden files or hardcoded secrets found."
exit 0
