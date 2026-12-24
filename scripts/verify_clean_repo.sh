#!/usr/bin/env bash
# Verify the repository has no tracked proprietary binary assets, databases,
# live env files, or high-confidence hardcoded secrets.
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0
note() { echo "[verify_clean_repo] $*"; }
bad() { echo "[verify_clean_repo] ERROR: $*" >&2; fail=1; }

# 1. Tracked proprietary assets, databases, dumps, and live secret files.
bad_files="$(git ls-files | grep -Ei \
  '(^|/)(\.env(\..*)?|.*\.(db|db-wal|db-shm|db\.bak|sqlite|sqlite3|dmp|pak|utoc|ucas|sig)|oo2core[^/]*\.dll|FortniteClient[^/]*\.exe)$' \
  | grep -Ev '(^|/)\.env\.example$' || true)"
if [ -n "$bad_files" ]; then
  while IFS= read -r f; do bad "tracked forbidden file: $f"; done <<<"$bad_files"
fi

# 2. Non-ignored untracked files must not be proprietary assets or databases.
while IFS= read -r f; do
  [ -n "$f" ] || continue
  case "$(printf '%s' "$f" | tr '[:upper:]' '[:lower:]')" in
    *.pak|*.utoc|*.ucas|*.sig|*.db|*.db-wal|*.db-shm|*.db.bak|*.dmp|*.sqlite|*.sqlite3|oo2core*.dll|fortniteclient*.exe)
      bad "workspace contains forbidden binary/archive: $f" ;;
  esac
done < <(git ls-files --others --exclude-standard)

# 3. High-confidence secrets in tracked text files.
secret_patterns=(
  'ghp_[A-Za-z0-9]{30,}'
  'github_pat_[A-Za-z0-9_]{30,}'
  'sk-[A-Za-z0-9]{24,}'
  'mfa\.[A-Za-z0-9_-]{60,}'
  '[MN][A-Za-z0-9]{23}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,}'
  '-----BEGIN ([A-Z]+ )?PRIVATE KEY-----'
  "AES_KEY[[:space:]]*=[[:space:]]*[\"']?[0-9a-fA-F]{32,}"
)
for pat in "${secret_patterns[@]}"; do
  hits="$(git grep -InE -- "$pat" -- ':!*.md' ':!website*/public/*' ':!project-r-gameserver/tests/*' 2>/dev/null || true)"
  if [ -n "$hits" ]; then
    while IFS= read -r line; do bad "possible hardcoded secret: $line"; done <<<"$hits"
  fi
done

if [ "$fail" -ne 0 ]; then
  note "FAILED"
  exit 1
fi
note "OK: no tracked proprietary/game files, databases, dumps, or hardcoded secrets found."
