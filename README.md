> ### Legal Disclaimer & Non-Commercial Educational Notice
>
> **Project R** is an independent, fan-made, non-commercial, open-source project created strictly for **educational research and offline local preservation**. It is **not** affiliated with, endorsed by, sponsored by, or approved by any original game publisher, developer, console vendor, or IP holder.
>
> - **Zero proprietary assets, game binaries, leaked code, or copyrighted materials** are hosted or distributed in this repository—users must supply their own legally obtained files.
> - **Commercial monetization, paywalls, piracy, and interacting with or disrupting live commercial servers or anti-cheat systems are strictly prohibited.**
> - See [`DISCLAIMER.md`](DISCLAIMER.md) • [`LICENSE`](LICENSE) • [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) • [Contributing & DCO](.github/CONTRIBUTING.md) • [Private Security / IP Takedown Contact](.github/SECURITY.md)

# Project R (`OT1 – v44.10`)

> **Local-only security boundary:** The web portal and backend bind to `127.0.0.1` only. Do not expose
> their ports through a public tunnel or port-forwarding rule. The LAN console bridge, where explicitly
> enabled, must remain restricted to private IPv4 networks and must not be used as an admin host.

## Quick Start

Project R does not include or download Fortnite game files. You must provide a legally obtained,
locally stored Fortnite build that you are authorized to preserve and use.

1. Install Node.js and Rust for the web/desktop tools you plan to run.
2. Clone this repository and install web dependencies with `npm install`.
3. Copy `.env.example` to `.env`, then set only the Discord credentials and secrets you intend to use.
4. Run `npm run dev` to start the local web portal at `http://127.0.0.1:3000`.
5. Open the launcher, select a supported local Fortnite build folder, and choose **Prepare & Clone Client**
   before starting an offline session.

The `ProjectR-Launcher` can prepare the build, select a target device, configure the offline backend,
manage the locker and V-Bucks vault, render locker images, configure Discord, and start or stop
a local session. The Rust backend and bot provide the local EOS/XMPP, vault, locker, matchmaking,
Discord, and shield services. These services remain loopback-only unless a private-LAN bridge is
explicitly configured and validated for a console or handheld.

Offline, single-player Fortnite preservation suite supporting **Online Test Alpha (`OT1`) through Current Season (`v44.10`, Fortnite Infinite S1)** across all supported hardware:
- **Windows Desktop (`x64`)**
- **Gaming Laptops (`144Hz–240Hz DX12`)**
- **Windows Handhelds** (ASUS ROG Ally / Ally X, Lenovo Legion Go, MSI Claw)
- **Linux Desktop** (Ubuntu, Fedora, Arch, Pop!_OS, Linux Mint, Bazzite — native Linux backend + Proton/Wine)
- **Steam Deck & Linux Handhelds** (`SteamOS` / Bazzite / ChimeraOS)
- **Mac** (Apple Silicon **M1–M6+** & Intel macOS)
- **Xbox Dev Mode** (Series X|S & Xbox One UWP/GDK)
- **Jailbroken PS5** (`etaHEN` + `kstuff` + **Itemzflow** unpacked loose folder)

> **Security & Isolation:** Local gameplay traffic stays on loopback (`127.0.0.1`) or your private home LAN (`192.168.x.x` / `10.x.x.x`) when Console LAN Bridge mode is enabled. Your Admin Locker API (`127.0.0.1:3553`) always remains strictly local.

---

## 1. Easy Install (Just Download & Run — No Setup Needed)

Go to the **Releases** page on GitHub (not *Code → Download ZIP*, which only has source files) and download the file for your device:

- **Windows (PC, Gaming Laptop, ROG Ally / Legion Go / MSI Claw):**
  Download **`ProjectR-Setup-Windows-x64.exe`** → double-click → click **Install** → click **Launch Project R**. *(Portable ZIP `ProjectR-Windows-x64.zip` is also available and includes double-click `Install-ProjectR.bat`.)*
- **Mac (Apple Silicon M1–M6+ & Intel):**
  Download **`ProjectR-macOS-Universal.tar.gz`** → extract it → double-click **`Install-ProjectR.command`**. It clears macOS warnings, puts Project R in Applications, and opens it.
- **Linux Desktop & Steam Deck:**
  Download **`ProjectR-Linux-x64.tar.gz`** → extract it → run **`./install-projectr.sh`**. It adds Project R to your app menu and launches it.

Once Project R opens: **pick your Fortnite build folder → click Play**. Everything (`ProjectR.toml`, shortcuts, Discord Client ID, and `ProjectR_Data/`) is already set up automatically.

---

## 2. Building from Source (Optional)

### Windows (`x86_64-pc-windows-msvc`)
Requires **Rust**, **.NET 10 SDK**, and **Visual Studio C++ Build Tools (`v143`)**:
```powershell
cargo build --release --workspace
dotnet publish project-r-backporter/project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o dist/backporter
msbuild project-r-gameserver/project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
.\target\release\ProjectR-Launcher.exe --e2e-test --mock-verify
```

### Linux Desktop & Steam Deck (`x86_64-unknown-linux-gnu`)
Install system dependencies first:
- **Ubuntu / Debian / Pop!_OS / Mint:**
  `sudo apt install -y build-essential pkg-config libssl-dev libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`
- **Fedora / Bazzite (toolbox):**
  `sudo dnf install -y gcc pkg-config openssl-devel gtk3-devel libxcb-devel libxkbcommon-devel`
- **Arch / CachyOS / SteamOS:**
  `sudo pacman -S --needed base-devel pkgconf openssl gtk3 libxcb libxkbcommon`

Then build & verify:
```bash
cargo build --release --workspace
./target/release/ProjectR-Launcher --e2e-test --mock-verify
```

### Mac (Apple Silicon M1–M6+ & Intel)
Requires **Xcode Command Line Tools** (`xcode-select --install`) and **Rust**:
```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --workspace --target aarch64-apple-darwin
```

---

## 3. Step-by-Step Hardware Tutorials

### Tutorial 1: Windows Desktop (`x64`)
1. Have an archived Fortnite PC build (`OT1 – v44.10`) on disk with `FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe`.
2. Right-click `ProjectR-Launcher.exe` → **Run as Administrator**.
3. In **Play & Setup**:
   - Click **Browse** (or paste your Fortnite folder path) and click **Auto-Detect Version**.
   - Set **Target Device** to **Windows Desktop (x64)**.
   - Click **Prepare & Clone Client** once (clones `ProjectRClient-Win64-Shipping.exe` and writes isolated DX12/Nanite settings to `%LOCALAPPDATA%\FortniteGame\Saved_ProjectR_*`).
4. Pick your Playlist (Battle Royale, Zero Build, Reload, Party Royale, Creative, or Save the World) and **AI Bot Fill (`0–99`)**, then click **Play Offline Session**.
5. Press `INSERT` or `F8` in-game for the Dev Trainer, and click **Stop Session** when finished.

---

### Tutorial 2: Gaming Laptops (`144Hz–240Hz DX12`)
1. Plug in your charger and switch your laptop power profile to **Performance / Turbo** (enable **Discrete GPU / MUX** mode if available so Fortnite doesn't launch on integrated graphics).
2. Right-click `ProjectR-Launcher.exe` → **Run as Administrator**.
3. Select **Target Device → Gaming Laptop (144Hz–240Hz DX12)** and click **Prepare & Clone Client** (writes a `1080p` Borderless `144Hz+` DX12 `GameUserSettings.ini` with VSync off).
4. Pick your season (`OT1–44.10`), Playlist, and AI Bots, then click **Play Offline Session**.
5. *Tip for dual-GPU laptops:* If FPS feels capped, add `ProjectRClient-Win64-Shipping.exe` under **Windows Settings → System → Display → Graphics → High Performance**.

---

### Tutorial 3: Windows Handhelds (ROG Ally, Legion Go, MSI Claw)
1. Set your handheld's quick-menu TDP to **15W–25W** and set **Controller Mode** to **Gamepad** (so menus & gameplay detect thumbsticks immediately).
2. Run `ProjectR-Launcher.exe`, pick **Target Device → Windows Handheld**, and click **Prepare & Clone Client**.
   - This writes a handheld-tuned `1280x720` **DX11 Performance (`ES31`)** `GameUserSettings.ini` with Nanite off and VRR-friendly uncapped pacing.
3. Click **Play Offline Session** to launch Fortnite directly on `127.0.0.1` with zero external internet required.

---

### Tutorial 4: Linux Desktop (Ubuntu, Fedora, Arch, Mint, Pop!_OS)
Linux runs `ProjectR-Backend`, `ProjectR-Launcher`, and `ProjectR-Bot` **natively**, while running the `Win64` Fortnite client on loopback (`127.0.0.1:3551`) via **Proton** or **Wine/Lutris**:
1. Extract `ProjectR-Linux-x64.tar.gz` into `~/Applications/ProjectR/` and mark the binaries executable:
   ```bash
   chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot
   ```
2. Set `target_device = "linux_desktop"` in `ProjectR.toml` (or pick **Linux Desktop** inside `./ProjectR-Launcher`) and start `./ProjectR-Backend` (or click **Play Offline Session** inside `./ProjectR-Launcher` to start backend + bot on `127.0.0.1:3551`).
3. Click **Export Device Config** to generate `ProjectR_Data/Devices/linux_desktop/DefaultEngine.ini` and `GameUserSettings.ini`.
4. Copy both `.ini` files into your Fortnite build folder under `FortniteGame/Config/DefaultEngine.ini` and your Wine/Proton prefix's `AppData/Local/FortniteGame/Saved_ProjectR_*/Config/WindowsClient/GameUserSettings.ini`.
5. Add `FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe` in **Steam** (as a Non-Steam Game → Compatibility → **Proton Experimental** or **GE-Proton**) or in **Lutris / Heroic**:
   - Set **Launch Options**:
     ```text
     -AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_PASSWORD=projectr_offline -AUTH_TYPE=epic -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING
     ```
6. Launch Fortnite from Steam/Lutris while `ProjectR-Backend` is running—it connects straight to `http://127.0.0.1:3551`!

---

### Tutorial 5: Steam Deck & Linux Handhelds (SteamOS / Bazzite)
1. Switch to **Desktop Mode**, extract `ProjectR-Linux-x64.tar.gz` to `~/ProjectR/`, and run `chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot`.
2. Start `./ProjectR-Launcher`, set **Target Device → Steam Deck / Linux Handheld (SteamOS)**, and click **Export Device Config** (writes a `1280x720` `60 FPS` DX11 Performance `GameUserSettings.ini` + `DefaultEngine.ini`).
3. Copy `DefaultEngine.ini` into `FortniteGame/Config/DefaultEngine.ini`.
4. Add `FortniteClient-Win64-Shipping.exe` to Steam, set Compatibility to **Proton Experimental / GE-Proton**, and paste the offline launch flags (`-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_TYPE=epic -epicportal -skippatchcheck -nossl -NOSSLPINNING`).
5. Optional convenience: add `./ProjectR-Backend` as a background script or Steam launch wrapper before starting Gaming Mode, then launch Fortnite in **Gaming Mode** with full Steam Deck controller layout!

---

### Tutorial 6: Mac (Apple Silicon M1–M6+ & Intel macOS)
1. Extract `ProjectR-macOS-Universal.tar.gz` into `~/Applications/ProjectR/` and clear macOS quarantine if needed:
   ```bash
   xattr -cr ~/Applications/ProjectR
   chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot
   ```
2. Run `./ProjectR-Launcher`, choose **Target Device → Mac (Apple M1–M6+ & Intel macOS)**, and start **Play Offline Session** (`127.0.0.1:3551` & `:3552`).
3. Click **Export Device Config** and copy `ProjectR_Data/Devices/mac_apple/DefaultEngine.ini` into your build's `FortniteGame/Config/DefaultEngine.ini`.
4. Launch the game using either:
   - **Native macOS build** (older Season 1–13 Mac builds), OR
   - **CrossOver / Whisky / Apple Game Porting Toolkit (GPTK)** for Windows builds (`OT1–v44.10`): enable **D3DMetal** + **MSync**, point the bottle executable to `FortniteClient-Win64-Shipping.exe` with `-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_TYPE=epic -epicportal -skippatchcheck -nossl -NOSSLPINNING`.

---

### Tutorial 7: Xbox Dev Mode (Series X|S & Xbox One)
1. Switch your Xbox to **Developer Mode** via the **Xbox Dev Mode Activation** app and note the **Remote Access** URL (`https://<XBOX_IP>:11443`).
2. On your host PC, Mac, or Linux machine, open `ProjectR.toml` and set:
   ```toml
   [platform]
   target_device = "xbox_dev_mode"
   lan_bridge_enabled = true
   lan_host_ip = "192.168.1.50" # Replace with your host PC/Mac/Linux local IP
   ```
   *(Or select **Xbox Dev Mode** + type your LAN IP inside `ProjectR-Launcher`.)*
3. Click **Export Device Config** to generate `ProjectR_Data/Devices/xbox_dev_mode/DefaultEngine.ini`.
4. Place `DefaultEngine.ini` inside your UWP/GDK build's `FortniteGame/Config/`, upload & install via the Xbox Device Portal (`https://<XBOX_IP>:11443`), start **Play Offline Session** on your host machine, and launch on Xbox.

---

### Tutorial 8: Jailbroken PS5 (`etaHEN` / `kstuff`) & Fixing the `.pkg` Issue
> **Why `.pkg` fails on PS5:** Unlike PS4 fPKGs or Xbox Dev Mode packages, **native PS5 builds cannot be packed or installed as working retail `.pkg` files** on PS5 jailbreaks (`etaHEN` / `kstuff`)—repacking or installing a `.pkg` triggers **`CE-100028-1`**, missing keystone, or encrypted license errors.

**Step-by-Step Fix — Launch as an Unpacked Loose Folder via Itemzflow (No `.pkg` Needed):**
1. On your host PC, Mac, or Linux machine, set `target_device = "ps5_jailbroken"`, `lan_bridge_enabled = true`, and `lan_host_ip` to your host LAN IP (e.g. `192.168.1.50`).
2. Click **Export Device Config** in `ProjectR-Launcher` (writes `DefaultEngine.ini`, `sce_sys_param_example.json`, and `PS5_PKG_BYPASS_GUIDE.txt` into `ProjectR_Data/Devices/ps5_jailbroken/`), then click **Play Offline Session**.
3. On your PS5, verify **`etaHEN`** and **`kstuff`** are active in `etaHEN Toolbox` (this lets the PS5 execute decrypted `eboot.bin` and `.sprx` files directly).
4. Do **not** build a `.pkg`. Copy the **unpacked decrypted folder** (`eboot.bin`, `sce_sys/`, `sce_module/`, `FortniteGame/`, `Engine/`) either:
   - Via **PS5 FTP** (port `1337` or `2121`) into `/data/games/ProjectR/`, **or**
   - Onto an **exFAT USB SSD/drive** inside `/ProjectR/` (which mounts at `/mnt/usb0/ProjectR/`).
5. Copy the generated `DefaultEngine.ini` into both `FortniteGame/Saved/Config/PS5/DefaultEngine.ini` and `FortniteGame/Config/DefaultEngine.ini`. If `sce_sys/param.json` is missing, rename `sce_sys_param_example.json` to `sce_sys/param.json`.
6. Open **Itemzflow** on PS5 → **Scan / Add Game Path** → select `/data/games/ProjectR` (or `/mnt/usb0/ProjectR`) → **Change App Type** (`PS5 App`, or `PS4 App` if using a PS4-compat dump) → **Launch**.

*(Note: `.pkg` only works on PS5 if you are running a **PS4-era** backwards-compatibility dump built as a **PS4 Fake PKG (`fPKG`)** using `orbis-pub-gen` + `Fake PKG Tools` with `kstuff` active—always place `DefaultEngine.ini` inside `Image0/FortniteGame/Config/` before generating the `.gp4`/`.pkg`.)*

---

## 4. Launcher Tabs Reference

| Tab | What It Does |
| :--- | :--- |
| **Play & Setup** | Pick season (`OT1–44.10`), Target Device, LAN Host IP, Clone/Prepare, Playlist, AI Bot Fill (`0–99`), Start/Stop Session |
| **Admin Locker** | Switch between **Unlock All** & **Progression Mode**, set Golden Peely / Scratched 8-Ball %, edit V-Bucks, reset Refund Tickets, grant Template IDs |
| **ProjectR-ShopAI** | View or force-rotate the 24-hour AI Item Shop catalog |
| **Backport Studio** | Downgrade retail cosmetics & Kicks from `Paks` into `ProjectR_Data\~mods` |
| **Security (Shield)** | Verify loopback isolation & apply admin secret (`projectr_v31_40_admin_secret`) |

---

## 5. Discord Bot & 12 Slash Commands (Works Without Launching the Game)

To use Discord Rich Presence, inspect/edit **Locker & Stats** from Discord or the Web Portal even when Fortnite is closed, and control your launcher:

1. Open the **Project R Web Portal** (`Locker & Stats` and `Discord Bot & Servers` tabs) to sign in with Discord, link your server, and inspect/edit your Cosmetics, V-Bucks, Career Stats, Battle Pass Level, and Item Shop anytime—with zero game launch required.
2. Create a Discord application and set its OAuth2 redirect URI to `http://127.0.0.1:3000/auth/callback`. Put its **Application Client ID** and **Client Secret** in your local `.env`, then add the **Server (Guild) ID** and client ID to `ProjectR.toml`:
   ```toml
   [discord]
   enabled = true
   client_id = "YOUR_APPLICATION_CLIENT_ID"
   guild_id = "YOUR_SERVER_ID"
   bot_token_env = "DISCORD_BOT_TOKEN"
   ipc_port = 3554
   presence_update_secs = 15
   ```
3. Set your **Discord Bot Token** in your local environment before running `ProjectR-Bot`:
   - **Windows PowerShell:** `$env:DISCORD_BOT_TOKEN = "YOUR_BOT_TOKEN"; .\ProjectR-Bot.exe`
   - **Linux / Mac:** `export DISCORD_BOT_TOKEN="YOUR_BOT_TOKEN" && ./ProjectR-Bot`

> **Duplicate Command Protection:** Slash commands are synced once globally and per-server overrides are cleared automatically so commands never appear twice in Discord.

### Available Slash Commands (12)
- `/status` — Live backend/vault status, active season, playlist, bots, and V-Bucks (works even when game is closed)
- `/stats [wins] [eliminations] [level]` — View or update Career Victory Royales, Eliminations, and Battle Pass Level without launching Fortnite
- `/season <version>` — Switch active Fortnite season (`OT1 – 44.10`)
- `/launcher <action> [playlist] [bots] [version]` — Check status, prepare build folder, start, or stop `ProjectR-Launcher`
- `/platform <device> [host_ip]` — Switch target hardware (Windows Desktop, Laptop, Handhelds, Linux Desktop, Mac M1–M6+, Xbox Dev Mode, PS5) and output `DefaultEngine.ini`
- `/locker <mode>` — Toggle `unlock_all` or `progression`
- `/grant <template_id>` — Grant any cosmetic or item ID with live XMPP & Vault sync
- `/vbucks <amount>` — Set offline V-Bucks balance
- `/peely <skin> <percent>` — Set Solid Gold Peely or Scratched 8-Ball completion %
- `/shop [rotate]` — Inspect or rotate the 24h Item Shop
- `/stw` — List playable Save the World missions (Stonewood through Twine Peaks PL 145)
- `/shield` — Inspect `ProjectR-Shield` integrity and port bindings


# === Project R — Chromebook Linux terminal install ===
#
# 1) System packages
# sudo apt update
# sudo apt install -y git curl build-essential pkg-config libssl-dev unzip socat
#
# 2) Node.js 20
# curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.39.7/install.sh | bash
# source ~/.bashrc
# nvm install 20
#
# 3) Rust
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
# source "$HOME/.cargo/env"
#
# 4) Get the project
# cd ~
# git clone https://github.com/sssssssfhhtgrfeg/Project-RV1.git
# cd Project-RV1
#
# 5) Build the backend (10–20 min)
# cargo build --release -p project-r-backend
#
# 6) ProjectR.toml before start: http_eos_port = 4551, xmpp_ws_port = 4552,
#    lan_bridge_enabled = true, lan_host_ip = "127.0.0.1"
#
# 7) Start backend (terminal 1)
# ./target/release/ProjectR-Backend
#
# 8) Start relays (terminal 2)
# socat TCP-LISTEN:3551,fork,reuseaddr TCP:127.0.0.1:4551 &
# socat TCP-LISTEN:3552,fork,reuseaddr TCP:127.0.0.1:4552 &
#
# 9) ChromeOS: Settings > Advanced > Developers > Linux > Port forwarding
#    Add TCP 3551 and TCP 3552
#
# 10) Start web portal (terminal 3)
# npm install
# npm run dev
# Then open http://127.0.0.1:3000 in the Chromebook browser
#
# Test from iPhone Safari: http://CHROMEBOOK_LAN_IP:3551/health

sudo apt install -y usbmuxd libimobiledevice-utils
idevice_id -l
