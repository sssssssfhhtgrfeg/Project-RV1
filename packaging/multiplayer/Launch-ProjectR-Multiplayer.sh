#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export PROJECTR_EDITION=multiplayer
export PROJECTR_MULTIPLAYER_DATA_DIR="$ROOT/multiplayer_data"
export PORT="${PORT:-3100}"
export PROJECTR_HTTP_PORT="${PROJECTR_HTTP_PORT:-3651}"
export HOST="${HOST:-127.0.0.1}"
mkdir -p "$PROJECTR_MULTIPLAYER_DATA_DIR"
echo "Project R Multiplayer: progression mode only. Data: $PROJECTR_MULTIPLAYER_DATA_DIR"
if [[ -x "$ROOT/ProjectR-Backend" ]]; then
  "$ROOT/ProjectR-Backend" --data-dir "$PROJECTR_MULTIPLAYER_DATA_DIR" &
elif [[ -x "$ROOT/target/release/project-r-backend" ]]; then
  "$ROOT/target/release/project-r-backend" --data-dir "$PROJECTR_MULTIPLAYER_DATA_DIR" &
else
  echo "No ProjectR-Backend binary in $ROOT. Install it with installers/setup-multiplayer-server.sh."
  exit 1
fi
echo "Multiplayer backend: http://127.0.0.1:${PROJECTR_HTTP_PORT}  Portal: http://127.0.0.1:${PORT}"
wait
