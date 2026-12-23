#!/usr/bin/env bash
# Project R - always-on remote backend installer (Ubuntu/Debian, x86_64 or arm64).
#
# Run this from a Project R source checkout on the server:
#   sudo ./installers/setup-remote-backend.sh --auth-key tskey-auth-XXXX
#
# The script installs Tailscale, joins the server to your private tailnet, builds
# ProjectR-Backend, and installs it as a systemd service that starts on boot.
# The backend listens only on the server's Tailscale address (100.x.x.x), so no
# game port is exposed to the public internet. Your Chromebook can stay off.
#
# Options:
#   --auth-key <key>     Tailscale auth key (or set TAILSCALE_AUTHKEY)
#   --install-dir <dir>  Install folder (default: /opt/projectr)
#   --user <name>        Service user (default: projectr)

set -euo pipefail

AUTH_KEY="${TAILSCALE_AUTHKEY:-}"
INSTALL_DIR="/opt/projectr"
SERVICE_USER="projectr"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --auth-key) AUTH_KEY="${2:-}"; shift 2 ;;
    --install-dir) INSTALL_DIR="${2:-}"; shift 2 ;;
    --user) SERVICE_USER="${2:-}"; shift 2 ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done

if [[ $EUID -ne 0 ]]; then
  echo "Run this script with sudo." >&2
  exit 1
fi

if [[ -z "$AUTH_KEY" ]]; then
  echo "Missing Tailscale auth key." >&2
  echo "Create one at https://login.tailscale.com/admin/settings/keys (Reusable on, Ephemeral off)." >&2
  echo "Then run: sudo ./installers/setup-remote-backend.sh --auth-key tskey-auth-..." >&2
  exit 1
fi

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -f "$REPO_DIR/Cargo.toml" || ! -f "$REPO_DIR/project-r-backend/Cargo.toml" ]]; then
  echo "Run this script from inside the Project R source checkout." >&2
  exit 1
fi

if ! command -v apt-get >/dev/null 2>&1; then
  echo "This script needs an Ubuntu or Debian server (apt-get not found)." >&2
  exit 1
fi

echo "[1/6] Installing packages..."
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq curl ca-certificates git build-essential pkg-config libssl-dev >/dev/null

echo "[2/6] Installing Tailscale..."
if ! command -v tailscale >/dev/null 2>&1; then
  curl -fsSL https://tailscale.com/install.sh | sh
fi
systemctl enable --now tailscaled

if ! tailscale ip -4 >/dev/null 2>&1; then
  echo "Joining the Tailscale network..."
  tailscale up --authkey "$AUTH_KEY" --hostname "projectr-backend"
fi
TS_IP="$(tailscale ip -4 | head -n 1)"
if [[ -z "$TS_IP" ]]; then
  echo "Tailscale did not give an IPv4 address. Check the auth key and try again." >&2
  exit 1
fi

# Let Tailscale traffic through the host firewall (Oracle/Ubuntu images block it by default).
if command -v iptables >/dev/null 2>&1; then
  iptables -C INPUT -i tailscale0 -j ACCEPT 2>/dev/null || iptables -I INPUT -i tailscale0 -j ACCEPT
  iptables -C INPUT -p udp --dport 41641 -j ACCEPT 2>/dev/null || iptables -I INPUT -p udp --dport 41641 -j ACCEPT
  if command -v netfilter-persistent >/dev/null 2>&1; then
    netfilter-persistent save >/dev/null 2>&1 || true
  fi
fi
if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q "Status: active"; then
  ufw allow in on tailscale0 >/dev/null
  ufw allow 41641/udp >/dev/null
fi

echo "[3/6] Creating service user and folders..."
id -u "$SERVICE_USER" >/dev/null 2>&1 || \
  useradd --system --home-dir "$INSTALL_DIR" --create-home --shell /usr/sbin/nologin "$SERVICE_USER"
mkdir -p "$INSTALL_DIR/src" "$INSTALL_DIR/ProjectR_Data"

echo "[4/6] Building ProjectR-Backend (this can take a few minutes)..."
export CARGO_HOME="$INSTALL_DIR/.cargo"
export RUSTUP_HOME="$INSTALL_DIR/.rustup"
if [[ ! -x "$CARGO_HOME/bin/cargo" ]]; then
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path
fi
tar -C "$REPO_DIR" \
  --exclude=./target --exclude=./node_modules --exclude=./dist --exclude=./.git \
  --exclude=./ProjectR_Data --exclude=./cache --exclude=./ios-dist \
  --exclude=./.env --exclude='./.env.*' --exclude='*.pem' --exclude='*.key' \
  -cf - . | tar -C "$INSTALL_DIR/src" -xf -
chown -R "$SERVICE_USER":"$SERVICE_USER" "$INSTALL_DIR"
runuser -u "$SERVICE_USER" -- env HOME="$INSTALL_DIR" CARGO_HOME="$CARGO_HOME" RUSTUP_HOME="$RUSTUP_HOME" \
  PATH="$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin" \
  cargo build --release --manifest-path "$INSTALL_DIR/src/Cargo.toml" -p project-r-backend
install -m 0755 "$INSTALL_DIR/src/target/release/ProjectR-Backend" "$INSTALL_DIR/ProjectR-Backend"
rm -rf "$INSTALL_DIR/src/target"

echo "[5/6] Writing config and systemd service..."
cat > "$INSTALL_DIR/ProjectR.toml" <<EOF
[project]
name = "Project R"
edition = "OT1 (Alpha) - Current Season (v44.10)"
build_version = "44.10"
supported_version_range = "OT1 - 44.10"
auto_detect_client_version = true
engine_version = "UE 4.10 - UE 5.6"
mode = "offline_single_player"
progression_mode = "unlock_all"

[network]
bind_address = "$TS_IP"
http_eos_port = 3551
xmpp_ws_port = 3552
admin_api_port = 3553
gameserver_udp_port = 7777
net_tick_rate = 60

[storage]
database_dir = "./ProjectR_Data"
database_file = "./ProjectR_Data/projectr_vault.redb"
pak_data_dir = "./ProjectR_Data"

[launcher]
game_executable = "FortniteClient-Win64-Shipping.exe"
hook_dll = "ProjectR_Hook.dll"
gameserver_dll = "ProjectR_GS.dll"
discord_bridge = "ProjectR-Bot.exe"
backend_executable = "ProjectR-Backend.exe"

[economy]
starting_vbucks = 1000000
starting_return_tickets = 3
reward_per_elim = 50
reward_per_win = 500
reward_per_stw_mission = 200
reward_per_creative_15m = 75

[shop_ai]
rotation_hours = 24
rotation_hour = 20
daily_slots = 12
featured_slots = 8
curated_bundle_slots = 4

[shield]
enabled = true
enforce_loopback_only = false
verify_dll_signatures = true
telemetry_interval_secs = 15

[discord]
enabled = false
client_id = "1584899856286097502"
guild_id = ""
bot_token_env = "DISCORD_BOT_TOKEN"
ipc_port = 3554
presence_update_secs = 15

[platform]
target_device = "ios_ch1_s3"
lan_bridge_enabled = true
lan_host_ip = "$TS_IP"
display_preset = "auto"
EOF
chown "$SERVICE_USER":"$SERVICE_USER" "$INSTALL_DIR/ProjectR.toml"

cat > /etc/systemd/system/projectr-backend.service <<EOF
[Unit]
Description=Project R Backend (private Tailscale LAN bridge)
Wants=network-online.target tailscaled.service
After=network-online.target tailscaled.service

[Service]
Type=simple
User=$SERVICE_USER
WorkingDirectory=$INSTALL_DIR
ExecStart=$INSTALL_DIR/ProjectR-Backend
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF

echo "[6/6] Starting Project R backend..."
systemctl daemon-reload
systemctl enable projectr-backend >/dev/null 2>&1
systemctl restart projectr-backend
sleep 2
systemctl --no-pager --full status projectr-backend | head -n 12 || true

echo ""
echo "Done. Project R backend is on your private Tailscale network:"
echo "  HTTP:  http://$TS_IP:3551"
echo "  XMPP:  ws://$TS_IP:3552"
echo "Test:  curl http://$TS_IP:3551/health"
echo ""
echo "On the iPhone:"
echo "  1. Install Tailscale from the App Store and sign in with the same account."
echo "  2. Turn the Tailscale VPN on when you play."
echo "  3. Use $TS_IP in place of your Chromebook IP in the iPhone config and proxy rules."
