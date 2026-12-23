#!/usr/bin/env bash
# Project R Multiplayer dedicated server installer (Ubuntu/Debian x86_64).
# Separate service, ports, binary install path, and data folder from offline Project R.
# Progression mode only. It never reads or writes offline ProjectR_Data.
#
#   sudo ./installers/setup-multiplayer-server.sh
#   Optional: --bind <ip>  (default 127.0.0.1; use a private Tailscale/LAN IP for friends)
set -euo pipefail

INSTALL_DIR="/opt/projectr-multiplayer"
SERVICE_NAME="projectr-multiplayer"
SERVICE_USER="projectrmp"
BIND_IP="127.0.0.1"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --install-dir) INSTALL_DIR="${2:-}"; shift 2 ;;
    --bind) BIND_IP="${2:-}"; shift 2 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done
if [[ $EUID -ne 0 ]]; then echo "Run this script with sudo." >&2; exit 1; fi
REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN=""
for cand in "$REPO_DIR/target/release/ProjectR-Backend" "$REPO_DIR/release_bin/ProjectR-Backend" "$REPO_DIR/release_bin/linux/ProjectR-Backend"; do
  if [[ -x "$cand" ]]; then BIN="$cand"; break; fi
done
if [[ -z "$BIN" ]]; then
  if [[ -f "$REPO_DIR/Cargo.toml" ]] && command -v cargo >/dev/null 2>&1; then
    echo "Building ProjectR-Backend..."
    (cd "$REPO_DIR" && cargo build --release -p project-r-backend)
    BIN="$REPO_DIR/target/release/ProjectR-Backend"
  else
    echo "ProjectR-Backend binary not found and Cargo is not available." >&2
    exit 1
  fi
fi
id -u "$SERVICE_USER" >/dev/null 2>&1 || useradd --system --home-dir "$INSTALL_DIR" --create-home --shell /usr/sbin/nologin "$SERVICE_USER"
mkdir -p "$INSTALL_DIR/multiplayer_data"
install -m 0755 "$BIN" "$INSTALL_DIR/ProjectR-Backend"
install -m 0644 "$REPO_DIR/packaging/multiplayer/ProjectR.toml" "$INSTALL_DIR/ProjectR.toml"
if [[ "$BIND_IP" != "127.0.0.1" ]]; then
  sed -i "s/^bind_address = \"127.0.0.1\"/bind_address = \"$BIND_IP\"/" "$INSTALL_DIR/ProjectR.toml"
  sed -i 's/^enforce_loopback_only = true/enforce_loopback_only = false/' "$INSTALL_DIR/ProjectR.toml"
fi
chown -R "$SERVICE_USER":"$SERVICE_USER" "$INSTALL_DIR"
cat > "/etc/systemd/system/${SERVICE_NAME}.service" <<UNIT_EOF
[Unit]
Description=Project R Multiplayer (progression only, separate data)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=${SERVICE_USER}
WorkingDirectory=${INSTALL_DIR}
Environment=PROJECTR_EDITION=multiplayer
Environment=PROJECTR_MULTIPLAYER_DATA_DIR=${INSTALL_DIR}/multiplayer_data
ExecStart=${INSTALL_DIR}/ProjectR-Backend --data-dir ${INSTALL_DIR}/multiplayer_data
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT_EOF
systemctl daemon-reload
systemctl enable --now "$SERVICE_NAME"
echo "Installed ${SERVICE_NAME}. Data: ${INSTALL_DIR}/multiplayer_data"
echo "Ports: HTTP 3651, XMPP 3652, Admin 3653, UDP 7778 (separate from offline 3551/3552/3553/7777)."
echo "Progression mode only. Never expose these ports to the public internet."
