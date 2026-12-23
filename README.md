> ### Legal Disclaimer & Non-Commercial Educational Notice
>
> **Project R** is an independent, fan-made, non-commercial, open-source project created strictly for **educational research and offline local preservation**. It is **not** affiliated with, endorsed by, sponsored by, or approved by any original game publisher, developer, console vendor, or IP holder.
>
> - **Zero proprietary assets, game binaries, leaked code, or copyrighted materials** are hosted or distributed in this repository—users must supply their own legally obtained files.
> - **Commercial monetization, paywalls, piracy, and interacting with or disrupting live commercial servers or anti-cheat systems are strictly prohibited.**
> - See [`DISCLAIMER.md`](DISCLAIMER.md) • [`LICENSE`](LICENSE) • [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) • [Contributing & DCO](.github/CONTRIBUTING.md) • [Private Security / IP Takedown Contact](.github/SECURITY.md)

# Project R (`OT1 – v44.10`)

**Links:** [Public Website](https://project-r-b6qqdc.freebuff.site) · [Discord Community](https://discord.gg/EU5dTS8aTf) · [GitHub Repository](https://github.com/sssssssfhhtgrfeg/Project-RV1) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases) · [Release Notes](release-notes/v31.40-multiplatform.md)

> **Local-only security boundary:** The web portal and backend bind to `127.0.0.1` only. Do not expose
> their ports through a public tunnel or port-forwarding rule. The LAN console bridge, where explicitly
> enabled, must remain restricted to private IPv4 networks and must not be used as an admin host.

> **Public website:** [project-r-b6qqdc.freebuff.site](https://project-r-b6qqdc.freebuff.site) — landing page, 20-command explorer, hardware list, and setup steps. The site is static and holds no secrets or backend. Source lives in [`website/`](website/README.md). The portal and backend stay on `127.0.0.1`.
>
> **Community:** Join the Project R Discord server at [discord.gg/EU5dTS8aTf](https://discord.gg/EU5dTS8aTf) for help, bug reports, and build tips.

## Quick Start

Project R does not include or download Fortnite game files. You must provide a legally obtained,
locally stored Fortnite build that you are authorized to preserve and use.

1. **Host:** get the launcher running with [Section 1](#1-install--setup-all-platforms--easiest-path) (Windows, Linux, or Mac).
2. **Launcher:** pick your local Fortnite build folder, click **Prepare & Clone Client**, choose a playlist, then click **Play Offline Session**.
3. **Optional web portal and TypeScript Discord bot:** install Node.js, run `npm install`, copy `.env.example` to `.env` and set only the keys you use, then run `npm run dev` (`http://127.0.0.1:3000`). The Rust `ProjectR-Bot` needs `DISCORD_BOT_TOKEN` when you want slash commands.

The `ProjectR-Launcher` prepares the build, selects a target device, starts the offline backend, manages the locker and V-Bucks vault, renders locker images, and starts or stops a local session. The backend and bot stay loopback-only unless a private-LAN bridge is enabled for consoles and phones.

Offline, single-player Fortnite preservation suite supporting **Online Test Alpha (`OT1`) through Current Season (`v44.10`, Fortnite Infinite S1)** across all supported hardware:
- **Windows Desktop (`x64`)**
- **Gaming Laptops (`144Hz–240Hz DX12`)**
- **Workstation Desktop** (Xeon / Threadripper / Core i9 / Ryzen 9 + RTX / Radeon Pro — 4K DX12 profile)
- **Workstation Laptop** (mobile workstations — 2560×1600 DX12 profile)
- **Windows Handhelds** (ASUS ROG Ally / Ally X, Lenovo Legion Go, MSI Claw)
- **Linux Desktop** (Ubuntu, Fedora, Arch, Pop!_OS, Linux Mint, Bazzite — native Linux backend + Proton/Wine)
- **Steam Deck & Linux Handhelds** (`SteamOS` / Bazzite / ChimeraOS)
- **Mac** (MacBook, iMac, Mac mini, Mac Studio, Mac Pro — Apple Silicon **M1–M6+** & Intel; native Mac builds up to `v13.40`, or Win64 builds via CrossOver/Whisky/GPTK)
- **Chromebook** (ChromeOS Linux / Crostini / Android)
- **Xbox Dev Mode** (Xbox Series X|S, Xbox One X|S, Xbox One — UWP/GDK)
- **Jailbroken PS4** (PS4, PS4 Slim, PS4 Pro — GoldHEN fPKG)
- **Jailbroken PS5** (PS5, PS5 Slim, PS5 Pro — `etaHEN` + `kstuff` + **Itemzflow** unpacked loose folder)
- **Nintendo Switch** (Switch 1 / Switch Lite / Switch OLED homebrew with Atmosphere; Switch 2 profile ready for future homebrew)
- **iOS (iPhone / iPad)** — all supported builds (`OT1 – v44.10`): patched `.ipa`, OTA manifest or USB sideload, Wi-Fi proxy + Root CA (LAN Bridge bundle)
- **Android (Phone / Tablet / Chromebook)** — all supported builds (`OT1 – v44.10`): patched `.apk` (`assets/UE4CommandLine.txt`), own-key re-sign, Wi-Fi or private Tailscale LAN Bridge bundle

> **Security & Isolation:** Local gameplay traffic stays on loopback (`127.0.0.1`) or your private home LAN (`192.168.x.x` / `10.x.x.x`) when Console LAN Bridge mode is enabled. Your Admin Locker API (`127.0.0.1:3553`) always remains strictly local.

---

## 1. Install & Setup (all platforms — easiest path)

### Step 0 — Get the bundles
- **Option A — build them yourself (always works):**
  - **Windows host:** install Rust (https://rustup.rs), Visual Studio 2022 C++ Build Tools (`v143`), and the .NET 10 SDK (optional, for Backport Studio). In PowerShell at the repo root:
    ```powershell
    powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -LanIp 192.168.1.50
    ```
  - **Linux / macOS host:** install Rust, `zip`, `tar`, and `python3`. In the repo root:
    ```bash
    PROJECTR_LAN_IP=192.168.1.50 bash build_release.sh
    ```
  - `192.168.1.50` is your host's private LAN IP. Use `127.0.0.1` for a single-PC setup.
- **Option B — download:** get the file for your platform from [GitHub Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases): `ProjectR-Setup-Windows-x64.exe` (installer) or `ProjectR-Windows-PC-Handheld.zip`, plus the Linux, Mac, Xbox, PS4/PS5, iOS and Android bundles. If a release has no assets yet, use Option A or run the tag workflow.
- Both options produce seven bundles in `dist\` (or `dist/`): `ProjectR-Windows-PC-Handheld.zip`, `ProjectR-Linux-SteamDeck.tar.gz`, `ProjectR-Mac-AppleSilicon.zip`, `ProjectR-Xbox-DevMode.zip`, `ProjectR-PS4-PS5-JB.zip`, `ProjectR-iOS-iPhone-iPad.zip`, `ProjectR-Android-APK.zip`.
- **Important for Windows:** a Windows bundle built on Linux has **no `.exe` or `.dll` files** because they need Windows + MSVC. For real Windows play, run `build_release.ps1` on Windows (or copy the binaries from `release_bin\` into the bundle).

### Windows PC, laptop, or handheld (x64)
1. Extract `ProjectR-Windows-PC-Handheld.zip`.
2. Double-click **`Install-ProjectR.bat`**. It copies Project R to `%LOCALAPPDATA%\Programs\Project R`, adds Desktop and Start Menu shortcuts, and starts the launcher. To run without installing, double-click **`Launch-ProjectR.bat`** instead.
3. In the launcher: click **Browse** and pick your Fortnite build folder → **Auto-Detect Version** → keep Target Device **Windows Desktop (x64)** (or **Windows Handheld** for ROG Ally / Legion Go / MSI Claw) → **Prepare & Clone Client**.
4. Pick a playlist and bot count, then click **Play Offline Session**. Right-click `ProjectR-Launcher.exe` and choose **Run as administrator** if DLL injection or port binding fails.
5. Admin dashboard: `http://127.0.0.1:3553/admin`. The token is `PROJECTR_ADMIN_TOKEN`, or the `pr_admin_...` token printed once in the backend log.
6. Optional self-test from the bundle or installed folder: `.\ProjectR-E2E.exe --e2e-test --offline` and `.\ProjectR-Launcher.exe --mock-verify`.

### Linux desktop and Steam Deck (Proton)
1. Extract and enter the folder:
   ```bash
   tar -xzf ProjectR-Linux-SteamDeck.tar.gz
   cd ProjectR-Linux-SteamDeck
   chmod +x *.sh ProjectR-* 2>/dev/null || true
   ```
2. Run `./install-projectr.sh` (copies to `~/.local/share/ProjectR`, adds an app-menu entry, starts the launcher when present) or run `./launch-steamdeck.sh` directly in the folder.
3. In the launcher: set Target Device to **Linux Desktop (Ubuntu, Fedora, Arch, Mint, Pop!_OS)** or **Steam Deck / Linux Handheld (SteamOS)**, pick your build folder, click **Prepare & Clone Client**, then **Play Offline Session**.
4. In Steam: add `FortniteClient-Win64-Shipping.exe` as a Non-Steam Game with **Proton Experimental** or **GE-Proton**. Copy the `WINEDLLOVERRIDES=...` line that `launch-steamdeck.sh` prints into **Properties → Launch Options**.
5. Put `ProjectR_Hook.dll` and `ProjectR_GS.dll` (from the Windows bundle) next to the game's Win64 exe inside the Proton prefix.

### Mac (Apple Silicon, CrossOver / GPTK)
1. Extract `ProjectR-Mac-AppleSilicon.zip` and run `./Install-ProjectR.command` (or use the files in the folder directly).
2. Start the backend: run `ProjectR-Backend` if it is in the folder. If it is missing (a zip built on Linux/Windows has scripts only), build it on the Mac with `cargo build --release --workspace` and copy `target/release/ProjectR-*` into the folder, or run the backend on another LAN machine and set `PROJECTR_BACKEND_URL=http://<lan-ip>:3551`.
3. Create a CrossOver or GPTK bottle named `ProjectR`, then patch it:
   ```bash
   ./patch-crossover-bottle.sh --bottle "$HOME/Library/Application Support/CrossOver/Bottles/ProjectR"
   ```
4. Launch the game: `./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe"`. If you build the launcher on macOS, run `./ProjectR-Launcher` and pick **Mac** as the target device.

### iOS, Android, Xbox, PS4 / PS5, Switch
1. Start the backend on your PC, Mac, Linux machine, or Chromebook. In `ProjectR.toml` (or the launcher) set `lan_bridge_enabled = true` and `lan_host_ip` to the host's private IP, then click **Play Offline Session** to start the LAN bridge.
2. Follow the numbered steps in the bundle guide: `INSTALL-IOS.md`, `INSTALL-ANDROID.md`, `DEV-MODE-GUIDE.md`, `INSTALL-PS4-PS5-JB.md`, or Tutorial 13 for Switch below.
3. iOS and Android work with every supported build (`OT1 – v44.10`): run `python3 patch_ios_ipa.py <in.ipa> <out.ipa> <version>` or `python3 patch_android_apk.py <in.apk> <out.apk> <version>`, then sign with your own certificate or key.

> **Windows fixes in this release:** `build_release.ps1` now builds `ProjectR_Hook.dll` and `ProjectR-Launcher.exe` by default, copies `Install-ProjectR.bat`, `ProjectR-E2E.exe`, and the Backport helper when present, and lists missing files clearly. The Visual Studio solution now includes `ProjectR-E2E`. `Install-ProjectR.bat` and `Launch-ProjectR.bat` are inside the bundle, use CRLF line endings, and print clear steps when a binary is missing. See [section 7.8](#78-release-packaging-build_releasesh-build_releaseps1).

---

## 2. Building from Source (Optional)

### Windows (`x86_64-pc-windows-msvc`)
Requires **Rust** (MSVC toolchain), **Visual Studio 2022 C++ Build Tools (`v143`)**, and the **.NET 10 SDK** (optional, for Backport Studio):
```powershell
# 1. Rust binaries and ProjectR_Hook.dll (cdylib)
cargo build --release --workspace
# 2. ProjectR_GS.dll and ProjectR-E2E.exe in project-r-gameserver\x64\Release\
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
# 3. Optional Backport Studio helper next to the launcher
dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o target\release
# 4. Build all seven bundles into dist\ (reuses the binaries above)
powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust -LanIp 192.168.1.50
# 5. Check the result
.\target\release\ProjectR-Launcher.exe --mock-verify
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
2. Extract `ProjectR-Windows-PC-Handheld.zip` and double-click `Install-ProjectR.bat` (or `Launch-ProjectR.bat` to run in place). Right-click `ProjectR-Launcher.exe` → **Run as Administrator**.
3. In **Play & Setup**:
   - Click **Browse** (or paste your Fortnite folder path) and click **Auto-Detect Version**.
   - Set **Target Device** to **Windows Desktop (x64)**.
   - Click **Prepare & Clone Client** once (clones `ProjectRClient-Win64-Shipping.exe` and writes isolated DX12/Nanite settings to `%LOCALAPPDATA%\FortniteGame\Saved_ProjectR_*`).
4. Pick your Playlist (Battle Royale, Zero Build, Reload, Party Royale, Creative, or Save the World) and **Bot Fill (`0–99`, placeholder bot count)**, then click **Play Offline Session**.
5. Press `INSERT` or `F8` in-game for the Dev Trainer, and click **Stop Session** when finished.

---

### Tutorial 2: Gaming Laptops (`144Hz–240Hz DX12`)
1. Plug in your charger and switch your laptop power profile to **Performance / Turbo** (enable **Discrete GPU / MUX** mode if available so Fortnite doesn't launch on integrated graphics).
2. Right-click `ProjectR-Launcher.exe` → **Run as Administrator**.
3. Select **Target Device → Gaming Laptop (144Hz–240Hz DX12)** and click **Prepare & Clone Client** (writes a `1080p` Borderless `144Hz+` DX12 `GameUserSettings.ini` with VSync off).
4. Pick your season (`OT1–44.10`), Playlist, and bot fill count, then click **Play Offline Session**.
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
1. Extract `ProjectR-Linux-SteamDeck.tar.gz`, enter the folder, and run `./install-projectr.sh` (or `chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot launch-steamdeck.sh`).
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
1. Switch to **Desktop Mode**, extract `ProjectR-Linux-SteamDeck.tar.gz`, enter the folder, and run `chmod +x *.sh ProjectR-* && ./install-projectr.sh` (or `./launch-steamdeck.sh` directly).
2. Start `./ProjectR-Launcher`, set **Target Device → Steam Deck / Linux Handheld (SteamOS)**, and click **Export Device Config** (writes a `1280x720` `60 FPS` DX11 Performance `GameUserSettings.ini` + `DefaultEngine.ini`).
3. Copy `DefaultEngine.ini` into `FortniteGame/Config/DefaultEngine.ini`.
4. Add `FortniteClient-Win64-Shipping.exe` to Steam, set Compatibility to **Proton Experimental / GE-Proton**, and paste the offline launch flags (`-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_TYPE=epic -epicportal -skippatchcheck -nossl -NOSSLPINNING`).
5. Optional convenience: add `./ProjectR-Backend` as a background script or Steam launch wrapper before starting Gaming Mode, then launch Fortnite in **Gaming Mode** with full Steam Deck controller layout!

---

### Tutorial 6: Mac (Apple Silicon M1–M6+ & Intel macOS)
1. Extract `ProjectR-Mac-AppleSilicon.zip` and run `./Install-ProjectR.command`. It copies the files to `~/Applications/Project R`, clears the macOS quarantine flag, and marks binaries and scripts executable. If the bundle has no native `ProjectR-Backend` (a zip built on Linux/Windows has scripts only), build it on the Mac with `cargo build --release --workspace` and copy `target/release/ProjectR-*` into the folder, or run the backend on another LAN machine and set `PROJECTR_BACKEND_URL=http://<lan-ip>:3551`.
2. Start the backend (`./ProjectR-Backend`), then run `./patch-crossover-bottle.sh --bottle "$HOME/Library/Application Support/CrossOver/Bottles/ProjectR"` and `./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe"`. If you build the launcher on macOS, run `./ProjectR-Launcher` instead, choose **Target Device → Mac (Apple M1–M6+ & Intel macOS)**, select your Fortnite build folder, and click **Prepare & Clone Client**.
   - **Native Mac build** (up to `v13.40`): the launcher detects `FortniteGame/Binaries/Mac/FortniteClient-Mac-Shipping.app/Contents/MacOS/FortniteClient-Mac-Shipping`. Copy `DefaultEngine.ini` and `GameUserSettings.ini` into the build's `FortniteGame/Saved/Config/MacClient/`, then click **Play Offline Session** to launch it.
   - **Win64 build**: copy `ProjectR_Data/Devices/mac_apple/DefaultEngine.ini` into `FortniteGame/Config/DefaultEngine.ini` and launch `FortniteClient-Win64-Shipping.exe` in **CrossOver / Whisky / Apple Game Porting Toolkit (GPTK)** (enable **D3DMetal** + **MSync**) with `-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_TYPE=epic -epicportal -skippatchcheck -nossl -NOSSLPINNING`.

---

### Tutorial 7: Xbox Dev Mode (Xbox Series X|S, Xbox One X|S, Xbox One)
1. Activate **Developer Mode** on your Xbox via the **Xbox Dev Mode Activation** app. Every Xbox One and Xbox Series model (Series X, Series S, Xbox One X, Xbox One S, original Xbox One) can do this. Note the **Remote Access** URL (`https://<XBOX_IP>:11443`).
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

### Tutorial 8: Jailbroken PS4 & PS5 (All Models)
> **PS4 (PS4, PS4 Slim, PS4 Pro — GoldHEN):** On your host machine set `target_device = "ps4_jailbroken"`, `lan_bridge_enabled = true`, and `lan_host_ip` to your host LAN IP, click **Export Device Config**, and start **Play Offline Session**. Jailbreak the PS4 with GoldHEN, place `DefaultEngine.ini` inside `Image0/FortniteGame/Config/`, and build a PS4 Fake PKG (fPKG) with `orbis-pub-gen` + Fake PKG Tools (or use an unpacked GoldHEN build). Install and launch the fPKG while the LAN Bridge listens on `:3551` / `:3552`.

#### PS5 (PS5, PS5 Slim, PS5 Pro — `etaHEN` / `kstuff`) & Fixing the `.pkg` Issue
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

### Tutorial 9: iOS (iPhone / iPad — all supported builds, `OT1 – v44.10`)
1. Use a **decrypted** `.ipa` for your build version (any supported build `OT1 – v44.10`; Chapter 1 Season 3 `v3.5` is the common example). Encrypted App Store `.ipa` files crash immediately when sideloaded.
2. Patch `Payload/FortniteClient.app/ue4commandline.txt` inside the archive: append `-epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING -projectr-version=<version>`, then save the file and re-sign the `.ipa` with your own certificate. You can also run the bundled script (pass your build version as the third argument):
   ```bash
   python3 installers/patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-iOS-3.5.ipa 3.5
   ```
3. On your host PC/Mac/Linux machine, set `target_device = "ios_ch1_s3"`, `lan_bridge_enabled = true`, and `lan_host_ip` to your host LAN IP (e.g. `192.168.1.50`). Select **iOS (iPhone / iPad — all builds OT1–44.10, LAN Bridge)** in `ProjectR-Launcher`, click **Export Device Config**, and click **Play Offline Session**. This writes `DefaultEngine.ini`, `GameUserSettings.ini`, `ue4commandline.txt`, `manifest.plist`, and `patch_ios_ipa.py` into `ProjectR_Data/Devices/ios_ch1_s3/` and starts the LAN Bridge on `:3551` (HTTP) and `:3552` (XMPP). The prebuilt bundle `ProjectR-iOS-iPhone-iPad.zip` (with `ProjectR_RootCA.crt`, `ios-proxy.json`, `hosts.txt`, the patch script, and `INSTALL-IOS.md`) is in `dist/` after `build_release.sh`.
4. **Redirect iOS traffic:** on the iPhone/iPad, set the Wi-Fi HTTP Proxy to your host and redirect Epic domains to your host's Proxy/DNS rules (Surge, Shadowrocket, or a LAN proxy). Because `v3.5` predates the stricter SSL pinning of `v14.00`, a proxy + Root CA works without a `.dylib` patch.
5. Generate a Root CA once and install it on the device:
   ```bash
   openssl req -x509 -newkey rsa:2048 -nodes -keyout projectr-ca.key -out projectr-root-ca.crt -days 3650 -subj "/CN=Project R Root CA"
   ```
   On iOS: **Settings → General → VPN & Device Management** to install the profile, then **Settings → General → About → Certificate Trust Settings** to enable full trust.
6. **Host the `.ipa`:** put `ProjectR-iOS-3.5.ipa` (or your version) and `projectr-root-ca.crt` in the portal `ios-dist/` folder (ignored by Git). Set `IOS_PUBLIC_BASE_URL` to your public HTTPS origin in `.env` and start the portal. The portal publishes `/api/ios/manifest.plist` and the download links shown in the **iPhone & iPad** card.
7. **Install:** tap **Install on iOS (OTA)** in the portal (needs an Apple Developer/Enterprise-signed `.ipa`), or sideload the direct `.ipa` with Sideloadly, AltStore, SideStore, or from the launcher button / `ideviceinstaller -i ProjectR-iOS-3.5.ipa`. The launcher **Sideload .ipa over USB** button calls `ideviceinstaller` when it is installed.

### Tutorial 10: Always-On Backend (Chromebook Off)
The backend must run on a device that stays on. To keep your Chromebook off, run the backend on a small always-on Ubuntu server and connect the iPhone to it through a private Tailscale network. Project R binds only to the server's Tailscale address, so no game port is open to the internet.
1. Create an Ubuntu server that stays on (for example **Oracle Cloud Always Free** or **Google Cloud e2-micro**; both need a debit or credit card for sign-up). Do **not** open ports `3551` or `3552` in the cloud firewall.
2. Copy this repository to the server (`git clone`, or `scp -r` from another machine) and log in over SSH.
3. Create a free Tailscale account at <https://login.tailscale.com>. In **Settings → Keys**, create an auth key with **Reusable** on and **Ephemeral** off.
4. From the repository folder on the server, run:
   ```bash
   sudo ./installers/setup-remote-backend.sh --auth-key tskey-auth-XXXX
   ```
   The script installs Tailscale, joins the server to your network, builds `ProjectR-Backend`, and starts it as a systemd service (`projectr-backend`) that starts again at each boot. It prints the server's Tailscale IP (`100.x.x.x`).
5. On the iPhone, install **Tailscale** from the App Store and sign in with the same account. Turn the VPN on when you play.
6. Use the printed Tailscale IP instead of the Chromebook IP everywhere in the iPhone setup: the `McpUrl` / `XmppServerUrl` values and your proxy rules. The Chromebook is no longer needed.

### Tutorial 11: Android (Phone / Tablet / Chromebook — all supported builds, LAN Bridge)
1. Use a Fortnite Android `.apk` for any supported build (`OT1 – v44.10`; `v5.41`, `v7.40`, `v8.51`, `v10.40`, `v12.61`, `v14.60`, and `v17.50` are common examples).
2. On your host PC/Mac/Linux machine, set `target_device = "android"`, `lan_bridge_enabled = true`, and `lan_host_ip` to your host LAN IP (or a Tailscale `100.x` address). Click **Export Device Config**, then **Play Offline Session**. This runs the LAN Bridge on `:3551` (HTTP) and `:3552` (XMPP) and writes `UE4CommandLine.txt`, `DefaultEngine.ini`, `GameUserSettings.ini`, and `patch_android_apk.py` into `ProjectR_Data/Devices/android/`. The prebuilt bundle `ProjectR-Android-APK.zip` (with `ProjectR_RootCA.crt`, `android-proxy.json`, `hosts.txt`, the patch script, and `INSTALL-ANDROID.md`) is in `dist/` after `build_release.sh`.
3. Patch the APK. The script adds `assets/UE4CommandLine.txt` with the offline launch flags and removes the old signatures:
   ```bash
   python3 installers/patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk 5.41
   ```
4. Align and sign the patched APK with your own key (`zipalign` and `apksigner` are in the Android SDK build-tools):
   ```bash
   zipalign -f 4 ProjectR-Fortnite.apk ProjectR-Fortnite-aligned.apk
   apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk ProjectR-Fortnite-aligned.apk
   ```
5. Uninstall any old Fortnite app (the signing key changes), then install `ProjectR-Fortnite-signed.apk`. Keep the phone on the same Wi-Fi as the host, or put both on a private Tailscale network. Open Fortnite while the LAN Bridge is running.

### Tutorial 12: Workstation Hardware (Desktop & Laptop)
1. Use the native Windows x64 or Linux x64 bundles (`ProjectR-Windows-PC-Handheld.zip` or `ProjectR-Linux-SteamDeck.tar.gz`).
2. In `ProjectR-Launcher`, choose **Workstation Desktop** (`workstation_desktop`, 3840×2160 DX12, 240 FPS limit) or **Workstation Laptop** (`workstation_laptop`, 2560×1600 DX12, 165 FPS limit), browse to your Fortnite build folder, and click **Prepare & Clone Client**.
3. Click **Play Offline Session**. The backend listens on `127.0.0.1:3551` / `:3552`. On Linux, start `./ProjectR-Backend` and launch the client through Proton with the offline flags.

### Tutorial 13: Nintendo Switch (Switch 1 / Lite / OLED / Switch 2 — Homebrew)
1. Homebrew is possible on Switch 1 (unpatched consoles) and on Switch Lite / Switch OLED with a modchip, using Atmosphere + LayeredFS. **Switch 2 has no public homebrew yet**; the `switch_jailbroken` profile is ready for when it exists.
2. On your host PC/Mac/Linux machine set `target_device = "switch_jailbroken"`, `lan_bridge_enabled = true`, and `lan_host_ip` to your host LAN IP. Click **Export Device Config**, then **Play Offline Session**.
3. Copy your Switch Fortnite build and `DefaultEngine.ini` (`FortniteGame/Config/`) to the SD card (for example `/switch/ProjectR/`).
4. Boot Atmosphere with LayeredFS and launch the game while the host LAN Bridge listens on `:3551` (HTTP) and `:3552` (XMPP).

### Current Limitations (Read This)
- **Real-game testing:** this repository cannot launch Fortnite or real console builds. Code checks and backend tests can pass, but zero Unreal Engine crashes on real hardware cannot be guaranteed. Test each build yourself.
- **Creative mode:** the backend stores islands and favorites (`creative.rs`), the game server grants the Creative Phone, loads playsets, tracks placed actors/devices and saves islands (`creative.{h,cpp}`), and Creative playtime rewards work. Live UEFN islands, Discovery services and on-island device scripting are not reproduced.
- **AI, bosses, NPCs, and vendors:** `bots.{h,cpp}`, `npcs.{h,cpp}` and `stw.{h,cpp}` implement bot/boss spawning, combat AI, 30 service NPCs, hireable followers, Gold-Bar vendors, hero abilities, husk waves and the Mythic Storm King through runtime reflection. These modules pass stub compilation and an offline smoke test, but they are best-effort reflection code and are not validated inside a real Fortnite process.
- **Console modding:** jailbreak and homebrew availability depends on your firmware, hardware revision, and modchip. PS4/PS5 `fPKG`/loose-folder steps, the reference ELF URL redirector and Switch homebrew steps are guides or reference payloads, not tested installers.
- **Windows redirect DLL name:** the native Windows redirector is the existing `ProjectR_Hook.dll` (SSL-pinning/EOS bypass plus HTTP/HTTPS/XMPP redirection). No separate `ProjectR-Client.dll` binary is shipped.
- **Console heartbeat upload:** Console Heartbeat Mode and the signed-token checks exist in both Rust and C++. The C++ game server accepts heartbeat reports and validates tokens locally through its exports; a real console telemetry uplink still has to call `/api/projectr/shield/heartbeat` from the client or a relay.
- **iOS and Android:** both targets accept all supported builds (`OT1 – v44.10`) in the launcher, config export, bundle builder, bridge plans, and Shield (mobile heartbeat mode, platform ids `ios` and `android`). The bundles contain configuration, the Root CA, patch scripts, and guides. No Apple-signed `.ipa` or signed `.apk` is included, and neither target was tested on a real phone or tablet.

---

## 4. Launcher Tabs Reference

| Tab | What It Does |
| :--- | :--- |
| **Play & Setup** | Pick season (`OT1–44.10`), Target Device (PC, Mac, Linux, workstations, consoles, iOS, Android), LAN Host IP, Clone/Prepare, Export Device Config, iOS USB sideload, Playlist, Bot Fill (`0–99`), Start/Stop Session |
| **Admin Locker** | Switch between **Unlock All** & **Progression Mode**, set Golden Peely / Scratched 8-Ball %, edit V-Bucks, reset Refund Tickets, grant Template IDs |
| **ProjectR-ShopAI** | View or force-rotate the 24-hour AI Item Shop catalog |
| **Backport Studio** | Downgrade retail cosmetics & Kicks from `Paks` into `ProjectR_Data\~mods` |
| **Security (Shield)** | Verify loopback isolation & apply admin secret (`PROJECTR_ADMIN_TOKEN`, or the legacy `projectr_v31_40_admin_secret`) |

---

## 5. Discord Bot & 20 Slash Commands (Works Without Launching the Game)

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

### Available Slash Commands (20)
- `/help` — Show all 20 commands, categories, and quick tips
- `/status` — Live backend/vault status, active season, playlist, bot fill, and V-Bucks (works even when the game is closed)
- `/stats [wins] [eliminations] [level]` — View or update Career Victory Royales, Eliminations, and Battle Pass Level without launching Fortnite
- `/play [playlist] [bots] [version]` — Set playlist, bot fill, or build version and queue an offline game session in one step
- `/season <version>` — Switch active Fortnite season (`OT1 – 44.10`)
- `/seasons` — List supported build versions and show the active season
- `/launcher <action> [playlist] [bots] [version]` — Check status, prepare the build folder, start, or stop `ProjectR-Launcher`
- `/platform <device> [host_ip]` — Switch target hardware (Windows Desktop, Workstation Desktop/Laptop, Gaming Laptop, Handhelds, Linux Desktop, Mac, Chromebook, Xbox Dev Mode, PS4, PS5, Switch, iOS, Android) and output `DefaultEngine.ini`
- `/locker <mode>` — Toggle `unlock_all` or `progression` (no options = generate a locker image)
- `/search <query> [category] [limit]` — Search the cosmetic index and return template IDs for `/grant` and `/loadout`
- `/grant <template_id>` — Grant any cosmetic or item ID with live XMPP & Vault sync
- `/revoke <template_id>` — Remove a granted cosmetic from your offline locker
- `/loadout [slot] [template_id]` — View your equipped loadout, or equip a cosmetic by slot and template ID
- `/vbucks <amount>` — Set offline V-Bucks balance
- `/peely <skin> <percent>` — Set Solid Gold Peely or Scratched 8-Ball completion %
- `/shop [rotate]` — Inspect or rotate the 24h Item Shop
- `/buy <item>` — Buy a shop offer with offline V-Bucks
- `/stw` — List playable Save the World missions (Stonewood through Twine Peaks PL 145)
- `/shield` — Inspect `ProjectR-Shield` integrity and port bindings
- `/ping` — Check bot gateway, vault speed, and backend reachability

> **Bot experience:** The TypeScript bot and the Rust `ProjectR-Bot` share the same 20 commands. Every response has an **Open Web Portal** button and a footer. Error messages are visible only to the user who ran the command. `/search` replies privately and can take a few seconds on first use while it builds the cosmetic index. The Rust bot reads `PROJECTR_PORTAL_URL` for the portal button (default `http://127.0.0.1:3000`). **Bot Fill** is a placeholder bot count; it does not run real Creative or NPC AI.

### If the bot is offline (fix and checks)
- **What was wrong:** the `/platform` command description (103 characters) and its `host_ip` option description (136 characters) were longer than Discord's 100-character limit. Discord rejected the whole command sync with HTTP 400, so the bot showed no slash commands. Both descriptions are fixed in the Rust bot and the TypeScript portal bot, and a Rust unit test now checks every command against Discord's limits (name, description length, option order, choices).
- **Set the token.** `ProjectR-Bot` (or `npm run dev` for the portal bot) needs `DISCORD_BOT_TOKEN`. Without it the bot now prints `DISCORD_BOT_TOKEN is not set. The slash-command gateway stays offline...` and still runs Rich Presence and its status server on `127.0.0.1:3554`.
- **Restart and read the log.** A healthy Rust bot prints `Registered 20 Discord slash commands.` and then `Discord Bot Gateway connected and ONLINE.` Gateway close code `4004` means a bad token; `4014` means refused intents. Both are logged with a hint.
- **Invite the bot correctly.** The invite must include the `bot` and `applications.commands` scopes (`/api/bot/invite-url` on the portal builds the link). Global commands can take up to an hour to appear in Discord after a sync; restarting the Discord app refreshes the list.
- **Check status.** Rust bot: `curl http://127.0.0.1:3554/` (or open it in a browser) shows `discordConnected`, `discordGatewayOnline`, and `registeredCommands`. Portal: `/api/bot/config` shows `hasBotToken` and `gatewayStatus`.
- **Still stuck?** Run `ProjectR-Bot --once` for a one-line backend/IPC check, then restart the bot or the portal. Ask in the [Discord server](https://discord.gg/EU5dTS8aTf) with the bot log lines.

## 6. Universe Stack — Multiplayer, Friends/Party, Custom Matches, STW, Creative, Metaverse

Project R now ships a shared cross-build universe layer on top of the Rust backend and the C++ game server (`project-r-gameserver/ProjectR_GS.dll`).

### Backend (Rust) — new modules
- `project-r-shared/src/universe.rs` — curated catalog for every mode family (OT/Chapter 1 through Chapter 7+, LTMs, Creative, STW, Lego, Festival, Rocket Racing, Ballistic), era detection, playlist classifier and merge logic.
- `registry.rs` — merges the catalog with playlists/assets discovered by the game server. Endpoints: `GET /api/projectr/playlists`, `GET /api/projectr/playlists/:id/rules`, `GET /api/projectr/registry/summary`, `POST /api/projectr/registry/discovered`; `enabled_features` now lists the active build's playlists.
- `social.rs` + `xmpp.rs` — friends, presence, blocklist, recent players, Party V1/V2 (`/party/api/v1/Fortnite/*`), party invites/ready/emote/squad/playlist/chat. Built-in XMPP stanza server (SASL auth, bind/session, roster, presence, message relay) and XMPP notifications (`com.epicgames.social.party.notification.v0.*`).
- `matches.rs` — custom matches with host commands (`!start`, `!kick`, `!storm 1-12`, `!gravity 0.1-5`, `!give WID_…`, `!bots 0-99`, `!event <name>`, `!end`), plus matchmaking ticket/session endpoints that map `customKey` to the dedicated game server. `!end` now releases the orchestrator server and clears the active event.
- `creative.rs` — Discovery v1/v2/v3 and Creative surfaces (era-aware), favorites, history, island save/load (`/fortnite/api/game/v2/creative/island/:code/save|load`) stored in redb + JSON on disk.
- `campaign.rs` — Save the World profile (heroes, survivors, defenders, schematics, backpack/storage, Storm Shield zones, Ventures, expeditions, power level) with mission completion, crafting, venture claims and expedition endpoints.
- `passes.rs` — Battle Pass, OG Pass, Music Pass and LEGO Pass tracks (10,000 XP per tier, 100 tiers), tier claims and Gold Bars. Match rewards now grant XP to all four passes.

All universe data lives in `ProjectR_Data/project_r_universe.redb`.

### Game server (C++) — new modules
- `ue_reflection.{h,cpp}` — runtime reflection for UE4.16 through UE5.5+: pattern scan for GObjects (contiguous legacy and 64K chunked), GNames (TNameEntryArray and FNamePool), ProcessEvent; UField and FField property-chain walking; LWC double-precision math; dynamic `UFunction` argument buffers; property get/set; `SpawnActor` and `K2_GiveItemToPlayer` helpers.
- `playlist_registry.{h,cpp}` — scans GObjects and mounted build files (`PROJECTR_FORTNITE_DIR`) for `UFortPlaylistAthena`, `UFortPlaysetItemDefinition`, `UFortWeaponItemDefinition`, AI definitions, Tandem NPCs and `UFortZoneTheme`, then pushes the snapshot to `/api/projectr/registry/discovered`.
- `version_pack.{h,cpp}` — loads the same `version-packs/<version>.json` files as the Rust backend in the C++ server: exact match from the DLL folder, `ProjectR_Data/version-packs`, `PROJECTR_VERSION_PACKS_DIR`/`PROJECTR_AUTO_PACKS_DIR` or the working directory, else the nearest lower pack (`exact: false`). `ProjectR_GS_SetBuildVersion` and server start register the pack playlists in `PlaylistRegistry` (tag `pack:<version>`) and apply the pack `defaultPlaylist` unless `PROJECTR_PLAYLIST`/`ProjectR_GS_SetPlaylist` chose one explicitly. `ProjectR_GS_DiscoveryJson` includes a `versionPack` object; `ProjectR_GS_VersionPackJson` returns it directly.
- `gamemodes.{h,cpp}` — rules for every mode family and LTM (Zero Build overshield, Reload team-wipe respawns, Blitz 32-player fast circles, Respawn Rumble, Boxfights, Delulu proximity radius, Impostors, Air Royale, Floor is Lava, Arsenal, The Getaway, Getaway safes, Party Royale, Lego, Festival, Ballistic, Rocket Racing, STW), match runtime (storm, lava, gravity, score limits) and host commands.
- `gameserver_net.{h,cpp}` — UDP dedicated server (`PR` protocol) with Hello/Login/Join/State/Chat/Emote/Build/Fire/Respawn/HostCommand messages, custom match keys, party squad teams, movement validation and NetDriver hooks (`TickFlush`, `ServerAcknowledgePossession`, `HandleStartingNewPlayer`, `NotifyControlMessage`).
- `bots.{h,cpp}` — discovers AI definitions, spawns bots and bosses, runs combat AI via reflection, and drops Mythics, Vault Keycards, Medallions (Ch4–5) and Sprites/Boons (Ch6–7).
- `npcs.{h,cpp}` — 30 service NPCs across POIs (vendors, medics, hirelings, rift operators, upgrade benches, bounty boards, vehicle dealers), Gold-Bar purchase validation (`WID_Athena_GoldBars`), `ServerAttemptInteract`, and hireable follower AI (follow, 5000-unit teleport catch-up, DBNO revive, squad pings).
- `stw.{h,cpp}` — hero abilities (Teddy, Shockwave, Dragon Slash, Going Commando, BASE), `ServerCraftSchematic`, traps, defender posts, BluGlo, objectives, husk waves, Mythic Storm King (crystals → horn → Mythic drops), Dungeons (keys, urns, monolith, mini-boss), Frostnite, Survive the Horde, Hit the Road and Ventures.
- `creative.{h,cpp}` — Creative Phone grant (`WID_CreativeTool`), playset loading, placed actor/device tracking, JSON save/load matching the backend island format and auto-save.
- `metaverse.{h,cpp}` — Lego Odyssey/Brick Life worlds (bricks, recipes, blueprint snapping, villagers, jobs, housing, hunger/temperature), Festival (song/jam catalogs, rhythm scoring), Ballistic (buy phase, Rift Point plant/defuse, viewmodel), Rocket Racing (boost, drift, lap/checkpoint validation).
- `gameplay_modern.{h,cpp}` — Sidekicks, DBNO overhaul (self revive 10s, DBNO sprint with faster bleed-out, Roll & Tumble), drivable Reboot Vans, Simple/Turbo Building, Wingsuits, Ledge Jump/Wall Kick, modern locker slots (Kicks, Sidekick, Jam Track, Instrument, Vehicle, LEGO Kit) and 4-pass progression.
- `dllmain.cpp` — DLL exports: `ProjectR_GS_Init`, `Shutdown`, `SetPlaylist`, `SetBuildVersion`, `SetBotCount`, `ApplyHostCommand`, `RescanUniverse`, `PushDiscovery`, `DiscoveryJson`, `AuthorizeAdmin`, `NetPlayerCount`.

### Environment variables (game server)
`PROJECTR_FORTNITE_DIR` (mounted build directory for asset scan), `PROJECTR_PLAYLIST`, `PROJECTR_BUILD_VERSION`, `PROJECTR_BOT_FILL`, `PROJECTR_MATCH_KEY`, `PROJECTR_CREATIVE_ISLAND`, `PROJECTR_ADMIN_SECRET`, `PROJECTR_UDP_PORT`, `PROJECTR_CUSTOM_KEY`, `PROJECTR_SHIELD_SECRET`, `PROJECTR_CRASH_LOG_DIR`, `PROJECTR_PERF_PROFILE`, `PROJECTR_TICK_RATE`, `PROJECTR_CULL_DISTANCE`, `PROJECTR_AI_HZ`, `PROJECTR_HARDWARE_CORES`, `PROJECTR_VERSION_PACKS_DIR`, `PROJECTR_AUTO_PACKS_DIR`.

### Verification status
See [Verification Status (this release)](#8-verification-status-this-release) at the end of this document.

---

## 7. Production Systems — Shield, Hardware Scaling, Orchestrator, Launcher, Admin, Events/Shop, Crash Handler & E2E

### 7.1 ProjectR-Shield and the platform bridge (`project-r-shield/`, `projectr_anticheat.toml`)
- **Platforms:** `windows_pc`, `windows_handheld`, `linux_steam_deck`, `mac_apple_silicon`, `xbox_one`, `xbox_series`, `ps4`, `ps5`, `ios`, `android`. Detection uses the platform id or the User-Agent (for example `iPhone`/`iPad`/`iOS` or `Android`/`Dalvik`).
- **PC mode:** module inspection plus heartbeat checks. **Heartbeat Mode (Xbox UWP/GDK, PS4/PS5, iOS, Android):** no Windows PE module list is expected. The server validates a signed session token and checks movement physics, combat traces, packet/bandwidth rates, inventory mutations and build/edit rates. Mobile clients use the same heartbeat mode, so they never get flagged for missing Windows module lists.
- **Translation-layer exemptions:** Linux/Wine/Proton whitelists `winegstreamer`, `wine64-preloader`, `dxvk`/`d3d11.so`/`dxgi.so`, `vkd3d-proton`, `gamescope`, `mangohud`, `vkbasalt`, `steam-runtime` and related libraries. macOS/CrossOver/GPTK/Rosetta whitelists `libMoltenVK`, `D3DMetal`, `wine64-preloader`, `crossover`, `gptk`, `rosetta` and related libraries. Windows handheld vendor overlays (Armoury Crate, Legion Zone, MSI Center, Game Bar, overlay renderers) are exempted; blocked tools (Cheat Engine, debuggers, injectors) still score 200.
- **Frame-time normalization:** Mac/CrossOver spikes are clamped at `median × 5 + 60 ms` with an extra movement-spike allowance; non-translation hosts clamp at `median × 3 + 25 ms`. A real speedhack, teleport, vertical launch or world-bounds jump still flags.
- **Scoring (`projectr_anticheat.toml`):** kick at 100, ban at 170, max 300, decay 6 points per minute. Token TTL is 300 seconds.
- **Signed tokens:** `base64url(JSON {v,a,p,i,e,n,m}) + "." + hex(HMAC-SHA256(secret, payload))`. The Rust backend and C++ `ServerShield::IssueSessionToken` / `VerifySessionToken` use the same format. The key is `PROJECTR_SHIELD_SECRET` when set; otherwise both sides use the shared local constant `projectr_local_shield_secret_v1`. Session-stage token checks enforce nonce replay protection; heartbeat reuses the same token.
- **Bridge (`platform_bridge.rs`):** generates a local Root CA and per-host leaf certificates with `rcgen`, answers DNS A queries for Epic domains (`*.ol.epicgames.com`, `*.epicgames.dev`, ...) and terminates TLS toward the Rust backend on 3551/3552/3553. `build_connection_plan()` returns per-target plans and environment (`WINEDLLOVERRIDES`, `PROJECTR_SHIELD_PLATFORM`, DNS overrides, launch arguments, steps) for `windows_pc_handheld`, `linux_steam_deck`, `mac_apple_silicon`, `xbox_dev_mode`, `ps4_ps5_jb`, `ios` and `android`.
  - **Windows PC and handhelds (ROG Ally, Legion Go, MSI Claw):** the native runtime redirector is the existing `ProjectR_Hook.dll` (SSL-pinning/EOS bypass, HTTP/HTTPS/XMPP redirection) injected by the launcher; `ProjectR_GS.dll` is injected alongside it. No separate `ProjectR-Client.dll` binary exists.
  - **Linux / Steam Deck / Proton:** launch with `WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b"` (written into the bundle script).
  - **Apple Silicon Mac (CrossOver / GPTK / Rosetta 2):** bundle sets bottle environment, installs the Root CA and launches through the CrossOver/GPTK script.
  - **Xbox Dev Mode and PS4/PS5:** bundle provides `ProjectR_RootCA.crt`, bridge hosts/proxy configuration and setup guides. `tools/ps-payload/url_redirector.c` is a reference Orbis/Prospero ELF payload for URL redirect; it builds and passes an x86_64 host self-test, and has no firmware offsets.
  - **iOS (iPhone / iPad) and Android:** bundle provides `ProjectR_RootCA.crt`, `ios-proxy.json` / `android-proxy.json`, `hosts.txt`, the `.ipa`/`.apk` patch script, example command-line files, and `INSTALL-IOS.md` / `INSTALL-ANDROID.md`. Both accept all supported builds (`OT1 – v44.10`) and use Shield mobile heartbeat mode (`ios`, `android`).
- **Rust CLI:** `ProjectR-Shield verify-config`, `gen-ca <dir>`, `plan <target> [--lan-ip]`, `hosts`, `bridge`.
- **HTTP API:** `POST /api/projectr/shield/session`, `POST /api/projectr/shield/heartbeat`, `GET /api/projectr/shield/scores`, `POST /api/projectr/shield/crash`, `GET /api/projectr/shield/crashes` (admin), `POST /api/projectr/shield/ban` (admin), `DELETE /api/projectr/shield/ban/:account_id` (admin), `GET /api/projectr/bridge/{plans,plan/:platform,rootca.crt,hosts,status}`.

### 7.2 Hardware-adaptive scaling (`hardware_scaler.{h,cpp}`, `gameserver_net.cpp`, `gamemodes.cpp`)
- **Tiers:** `mobile` (30 Hz, cull 100,000, AI 8 Hz, NPC 5 Hz, 48 actors; iOS, Android), `low_end_handheld` (30 Hz, cull 120,000, AI 10 Hz, NPC 6 Hz, 64 actors), `legacy_console` (30 Hz, 150,000, 10 Hz, 8 Hz, 80 actors; PS4, Xbox One, Steam Deck/Linux), `current_console` (45 Hz, 200,000, 15 Hz, 10 Hz, 120 actors; PS5, Xbox Series), `desktop` (60 Hz, 300,000, 20 Hz, 12 Hz, 200 actors), `high_end` (60 Hz, 400,000, 30 Hz, 16 Hz, 256 actors; 16+ CPU cores or explicit profile).
- **Active-player scaling:** 20+ players scales tick/cull/AI by 0.92, 40+ by 0.80, 64+ by 0.65 (tick multiplier 0.67 and AI/NPC multiplier 0.60 below 0.75); tick rate never drops under 20 Hz.
- **Session sync:** clients send their platform id on the optional 4th Hello line; the lowest tier in the session caps the profile. `BroadcastState()` applies `NetCullDistanceSquared`, always replicates same-team actors, sorts by distance and caps the actor list at `MaxReplicatedActors`.
- **Server loop:** `TickLoop()` uses the effective tick rate. Bot and NPC updates run on cadence accumulators. Creative/Party Royale 15-minute rewards count elapsed seconds instead of raw ticks.
- **Environment variables:** `PROJECTR_PERF_PROFILE` (`auto`, `mobile`, `low_end_handheld`, `legacy_console`, `current_console`, `desktop`, `high_end`), `PROJECTR_TICK_RATE`, `PROJECTR_CULL_DISTANCE`, `PROJECTR_AI_HZ`, `PROJECTR_HARDWARE_CORES`. Matching defaults live in `[performance]` of `ProjectR.toml`.

### 7.3 Multi-match headless orchestrator (`orchestrator.rs`)
- Spawns one `FortniteClient-Win64-Shipping.exe -nullrhi -nosound` per active match or `customKey` on a probed free UDP port from 7777 upward, with `PROJECTR_UDP_PORT`, playlist, match key, shield secret and admin token in its environment and a per-key log file.
- Health loop checks child processes, restarts crashed servers up to 2 times, and releases the process on `!end`, match finish or admin delete.
- Endpoints: `GET /api/projectr/orchestrator/status`, `GET /api/projectr/orchestrator/servers`, `POST /api/projectr/orchestrator/spawn` (admin), `DELETE /api/projectr/orchestrator/servers/:key` (admin). Settings live in `[orchestrator]` of `ProjectR.toml`.

### 7.4 Unified desktop launcher (`project-r-launcher/`)
- Rust `eframe`/`egui` GUI. Tabs: Play & Setup, Account, Admin Locker, ProjectR-ShopAI, Backport Studio, Security (Shield).
- Multi-build folder detection (one level under the chosen roots, versions `OT1` through `44.10`), isolated launch argument `-saveddirsuffix=ProjectR`, automatic `ProjectR_Hook.dll` / `ProjectR_GS.dll` injection on Windows, local account registration/login, and an auto-updater using a configurable manifest URL (`PROJECTR_UPDATE_MANIFEST_URL`, default `http://127.0.0.1:3551/api/projectr/updates/manifest`).
- Run `ProjectR-Launcher --mock-verify` for the non-GUI backend verification pass. Details: [`project-r-launcher/README-launcher.md`](project-r-launcher/README-launcher.md).

### 7.5 Web admin and moderation dashboard (`/admin`)
- Single-file embedded HTML/JS page served at `/admin` (HTTP port and admin port). Protected by an admin bearer token: set `PROJECTR_ADMIN_TOKEN`, or the backend generates `pr_admin_<random>` on first start, logs it once and stores it in the redb `runtime_meta` table.
- Tabs: Overview, Servers, Players (platform icons), Anti-Cheat (live suspicion scores, heartbeats, crash reports), Replays (`.prdemo` canvas viewer), Bans, Grants, Events, Shop/Quests. Polls every 3 seconds.
- APIs: `GET /admin/api/overview`, `POST /admin/api/grant` (V-Bucks delta/setVbucks, cosmetic grant into the Athena profile), plus the shield, event, shop, replay and orchestrator endpoints above.

### 7.6 Live events, shop rotation, quests and replays
- **Events:** 18 event ids shared by `events.rs` and `events.cpp`: `storm_surge`, `supply_drop`, `meteor_shower`, `gold_rush`, `zero_point`, `doomsday`, `galactus`, `travis_scott`, `rift_tour`, `collision`, `fracture`, `the_end`, `butter_barn`, `device`, `sky_fire`, `ice_storm`, `kamehameha`, `star_wars`. Hosts trigger them in-game with `!event <id or name>`; the server broadcasts `Event\n<name>\n<ok>` on the control channel. Modifiers adjust gravity, storm phase/radius, storm end, granted weapons or Gold Bars; periodic pulses keep mutators active; events expire after their duration. Reflected live-event actor spawning is best-effort and only runs when a real world exists.
- **Shop and quests:** background scheduler ticks every 15 seconds; at 00:00 UTC it rotates the Item Shop, generates 4 daily quests and 5 weekly quests (ISO week) in redb, and quest progress advances from match rewards and playtime. APIs: `GET /api/projectr/shop/rotation/status`, `POST /api/projectr/shop/rotation/tick` (admin; `{"force":true}` or `{"at":"<RFC3339>"}` for deterministic tests), `GET /api/projectr/quests/:account_id`, `POST /api/projectr/quests/:account_id/progress`.
- **Replays:** `.prdemo` JSON (`format: "prdemo/1"`, players, frames with `players` map and `events`) in the redb `replays` table. APIs: `POST /api/projectr/replays`, `GET /api/projectr/replays`, `GET /api/projectr/replays/:id`, `DELETE /api/projectr/replays/:id` (admin). A `prdemo-example` replay is seeded at startup.
- **Accounts and manifest:** `POST /api/projectr/accounts/register`, `POST /api/projectr/accounts/login`, `GET /api/projectr/accounts` (admin), `GET /api/projectr/updates/manifest` (`version`, `notes`, `url`/`download_url`, `sha256`, `downloadAvailable`, overridable with `PROJECTR_RELEASE_VERSION`, `PROJECTR_UPDATE_URL`, `PROJECTR_UPDATE_SHA256`, `PROJECTR_UPDATE_NOTES`). `GET /downloads/:file` serves update archives from `PROJECTR_DOWNLOADS_DIR` (default `ProjectR_Data/downloads`) and only accepts flat ASCII file names. When `PROJECTR_UPDATE_SHA256` is unset, the manifest hashes `ProjectR_Data/downloads/ProjectR-Windows-PC-Handheld.zip` if that file exists.

### 7.7 Crash handler and `--e2e-test` runner (`crash_handler.{h,cpp}`, `e2e_test.{h,cpp}`, `e2e_main.cpp`)
- **VEH:** `AddVectoredExceptionHandler` intercepts access violations, divide-by-zero, stack overflow, illegal instruction, stack buffer overrun, bounds and in-page errors. Reports include exception code/reason, fault address, pid/tid, stack frames (`RtlCaptureStackBackTrace`) and the active `UObject`/`UFunction` last executed through `ProcessEvent`/`CallFunctionOn` (tracked per thread in `ue_reflection.cpp`). The log file `ProjectR_GS_crash_<pid>_<tick>.log` is written to `PROJECTR_CRASH_LOG_DIR` (or the working directory) and the JSON report is POSTed to `/api/projectr/shield/crash`, where it is listed for admins on `/admin`.
- **DLL exports added:** `ProjectR_GS_TriggerEvent`, `ProjectR_GS_EndEvent`, `ProjectR_GS_ActiveEventJson`, `ProjectR_GS_EventsCatalogJson`, `ProjectR_GS_PerformanceJson`, `ProjectR_GS_SetActivePlayerCount`, `ProjectR_GS_LastCrashReportPath`, `ProjectR_GS_RunE2ETest`, `ProjectR_GS_VersionPackJson` (23 `ProjectR_GS_*` exports in total).
- **E2E runner:** build `project-r-e2e.vcxproj` → `ProjectR-E2E.exe --e2e-test [--offline] [--backend <ProjectR-Backend.exe>] [--url 127.0.0.1:3551] [--port 7787] [--clients 2]`. Online mode launches the backend (when `--backend` is given), waits for `/health`, checks OAuth, creates a party, joins with a second account, starts the UDP server, connects two clients (Hello with platform id / Login / Join), triggers `!event travis_scott` and verifies the hardware scaler. Offline mode drives the same UDP protocol in memory through `ProcessIncomingDatagram` and reports HTTP steps as skipped. Output is line-based PASS/FAIL/SKIP with exit code 0 on success. Both modes include a `version-pack` step: it sets build `44.10`, checks that the pack is loaded and exact with season 44, that its default playlist is in `PlaylistRegistry` and active, then restores the previous build.

### 7.8 Release packaging (`build_release.sh`, `build_release.ps1`)
Both scripts generate seven platform bundles in `dist/`:
- `ProjectR-Windows-PC-Handheld.zip` — `Install-ProjectR.bat`, `Launch-ProjectR.bat`, launcher/backend/bot/shield `.exe` files, `ProjectR_Hook.dll`, `ProjectR_GS.dll`, `ProjectR-E2E.exe` and `project-r-backporter.exe` (when built), `ProjectR.toml`, shield config and plan. Built on Linux, it has scripts and configs only; `README-BUNDLE.txt` lists each missing binary.
- `ProjectR-Linux-SteamDeck.tar.gz` — native backend/bot/shield/launcher binaries (when built), `install-projectr.sh`, `launch-steamdeck.sh` with `WINEDLLOVERRIDES`, configs and Root CA.
- `ProjectR-Mac-AppleSilicon.zip` — `Install-ProjectR.command`, CrossOver bottle patcher, launch script, native binaries (when built on macOS), configs and `ProjectR_RootCA.crt`.
- `ProjectR-Xbox-DevMode.zip` — `ProjectR_RootCA.crt`, bridge/DNS proxy configuration, plan and Dev Mode guide.
- `ProjectR-PS4-PS5-JB.zip` — Root CA, local DNS/proxy config, plan, install guide and the ELF URL redirector payload.
- `ProjectR-iOS-iPhone-iPad.zip` — `ProjectR_RootCA.crt`, `ios-proxy.json`, `hosts.txt`, `connection-plan.json`, `patch_ios_ipa.py`, example `ue4commandline.txt` and `INSTALL-IOS.md` (all supported builds).
- `ProjectR-Android-APK.zip` — `ProjectR_RootCA.crt`, `android-proxy.json`, `hosts.txt`, `connection-plan.json`, `patch_android_apk.py`, example `UE4CommandLine.txt` and `INSTALL-ANDROID.md` (all supported builds).
- Every bundle also carries `version-packs/` (one JSON data pack per supported build, `index.json` plus `README.md`); `ProjectR_GS.dll` reads these packs (see `version_pack.{h,cpp}`).
- **Windows code signing (optional):** set `WINDOWS_CERT_PFX_BASE64` + `WINDOWS_CERT_PASSWORD` (or `WINDOWS_CERT_PFX_PATH` locally) and `build_release.ps1` signs the Rust `.exe`/`.dll` files and MSVC `ProjectR_GS.dll`/`ProjectR-E2E.exe` with `installers/sign-windows.ps1` before bundling. When Inno Setup 6 (`ISCC.exe`) is installed, the script also builds `ProjectR-Setup-Windows-x64.exe` and signs it with the same certificate. Without a certificate the build stays unsigned and logs a skip line.
- **macOS signing (optional):** `build_release.sh` on macOS calls `installers/sign-macos-bundle.sh` for the Mac zip when `PROJECTR_MACOS_SIGN_IDENTITY` is set; optional `PROJECTR_MACOS_CERT_P12_BASE64`/`PROJECTR_MACOS_CERT_PASSWORD` import a certificate into a temporary keychain, and `PROJECTR_MACOS_NOTARY_PROFILE` (or Apple ID/password/team id) runs `xcrun notarytool submit --wait`.
- **GitHub Release publishing:** pushing a tag that matches `v*`, `V*` or `[0-9]*` (for example `V4` or `v2.3`) runs `windows-build.yml` and `bundles-linux-macos.yml`. Their `release` jobs use the built-in `GITHUB_TOKEN` (`contents: write`) to create or update the release and upload all seven bundles: `ProjectR-Windows-PC-Handheld.zip`, `ProjectR-Linux-SteamDeck.tar.gz`, `ProjectR-Mac-AppleSilicon.zip`, `ProjectR-Xbox-DevMode.zip`, `ProjectR-PS4-PS5-JB.zip`, `ProjectR-iOS-iPhone-iPad.zip` and `ProjectR-Android-APK.zip`. The Windows job installs Inno Setup 6, builds `ProjectR-Setup-Windows-x64.exe`, and uploads it with the individual Windows files (`ProjectR-Launcher.exe`, `ProjectR-Backend.exe`, `ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR-E2E.exe`, `ProjectR_Hook.dll`, `ProjectR_GS.dll` and `project-r-backporter.exe` when built). To fill an existing tag/release (like `V4`) without moving the tag, run each workflow from `main` with the `release_tag` input set to the tag name. Both release jobs can create the release at the same time; a failed create is treated as success when the release then exists.

### 7.9 v2 additions: version packs, LAN companion, diagnostics, doctor and stateful services

- **Version packs (`version-packs/`)**: one JSON file per supported build (24 packs, `OT1` – `44.10`). `GET /api/projectr/versions` and `GET /api/projectr/versions/<version>` resolve a build to its pack; `/fortnite/api/versioncheck` includes the resolved pack. A new season is a new `<version>.json` file (see `version-packs/README.md`); if no exact pack exists, the nearest lower pack is used and marked `fallback: true`. `ProjectR-Shield versions --dir version-packs --version 44.10` prints the catalog and `ProjectR-Shield export-version-packs version-packs` regenerates the built-in files. A pack cannot fix a changed protocol or new client checks; a new season can still need code work and real-device tests.
- **LAN companion (`/companion`)**: a small web app for iPhone, Android and Chromebook browsers. In the Admin dashboard open **Companion → Pair a phone**: the backend shows a 6-character code and a QR code (5-minute expiry, single use). The device exchanges the code at `POST /companion/api/pair/claim` for a 30-day device token (stored only as a SHA-256 hash in redb) and then reads `GET /companion/api/state`: server status, active version pack, inventory summary, online players, managed servers, live events and shop rotation. It is read-only. Admin routes: `POST /admin/api/companion/pair/start`, `GET /admin/api/companion/devices`, `DELETE /admin/api/companion/devices/:id`. The phone must reach the backend over the LAN: enable the LAN bridge and set a private `lan_host_ip`. It also serves `/companion/manifest.webmanifest`, `/companion/sw.js` and `/companion/icon.svg`.
- **Auto-update for new seasons, packs and launcher**: an unseen build (for example `45.00` or `52.10`) gets an **auto pack** on first use (versioncheck, `GET /api/projectr/versions/<version>`, admin season change, launcher remote). Auto packs copy engine, feature flags and the default playlist from the nearest lower preset, are saved in `ProjectR_Data/version-packs/<version>.json` (so curated `version-packs/` stays clean), and are marked "auto pack (not tested)". `/fortnite/api/versioncheck` adds `supportLevel` (`official` / `auto` / `pack` / `none`) and `officialSupported`; `PROJECTR_AUTO_PACKS=0` turns auto packs off. The backend syncs the pack feed (`version-packs/index.json` + packs) at startup and every 6 hours; existing files are kept, the last result is stored as `packSyncLast`, and offline errors are non-fatal. `PROJECTR_PACK_SYNC=0` turns sync off; `PROJECTR_PACK_SYNC_URL` sets another feed. Admins can trigger `POST /api/projectr/versions/sync` (optional body `{"url": "..."}`); CLI: `ProjectR-Shield sync-packs [--url URL] [--dir DIR]` and `ProjectR-Shield auto-pack 45.00 [--dir DIR]`. `ProjectR-Launcher --auto-update` checks the update manifest, downloads and SHA-256-verifies a newer launcher (replaces and restarts on Windows, stages the file elsewhere), and syncs packs; `--no-packs` skips packs. `PROJECTR_UPDATE_MANIFEST_URL` overrides the manifest URL. Auto packs and feed sync are data only: a new season can still need code changes and real-device tests.
- **Stateful endpoints** (stored in the existing redb vault): EULA acceptances (`GET /eulatracking/api/shared/agreements/fn`, `GET/POST/PUT /eulatracking/api/public/agreements/fn/account/:account_id`, `POST /api/projectr/eula/:account_id`), Data Router events (`POST /datarouter/api/v1/public/data`, last 200 kept; `GET /api/projectr/datarouter/events` admin), access grants (`/fortnite/api/game/v2/grant_access/:account_id`) and the waiting-room queue (`POST /api/projectr/admin/queue` admin; `GET /waitingroom/api/waitingroom` returns 204 when the queue is off, or the position, wait time and `Retry-After` when on).
- **Crash grouping and diagnostics**: crash reports are grouped by signature (explicit `signature`, or module/function + exception code, or the first message line with hex addresses masked). `GET /admin/api/overview` includes `crashGroups`, `queue`, `companionDevices` and `versionPack`. `GET /admin/api/diagnostics` downloads `projectr-diagnostics.json` with the config summary, counts, crash groups, EULA acceptances, access grants, companion devices (no tokens), version pack state and which secret environment variables are set (names only). It never includes tokens, secrets or passwords.
- **Admin dashboard additions**: the Companion tab (create a code, show the QR, list and revoke devices), crash groups, waiting-room queue controls and a **Download diagnostics** button.
- **Bind guard**: HTTP/XMPP listeners only bind loopback or private LAN addresses (RFC 1918 and 100.64.0.0/10). `PROJECTR_BIND_HOST` overrides the bind host; a public address is refused at startup unless `PROJECTR_ALLOW_PUBLIC_BIND=1` is set.
- **`ProjectR-Shield doctor`**: `ProjectR-Shield doctor [--config ProjectR.toml] [--packs-dir version-packs] [--cert-dir DIR] [--backend 127.0.0.1:3551] [--no-port-probe] [--json]` prints `[PASS]`, `[WARN]` or `[FAIL]` for config, build version, version pack, database folder, bind host, LAN bridge IP, anti-cheat config, Root CA, backend `/health` and the local ports. It exits 1 only on `FAIL`.
- **CI**: `.github/workflows/windows-build.yml` runs the Rust build/tests (`--locked`), MSVC build, E2E tests, installs Inno Setup 6, builds the installer, checks the bundle and uploads `ProjectR-Windows-PC-Handheld`, `windows-release-exes`, `e2e-test-result` and `windows-build-logs` (now with `rust-test.log`); Rust test failures, MSVC errors and E2E failures print `::error::` annotations visible without a signed-in GitHub session. `.github/workflows/ci.yml` runs Linux Rust tests/version packs/`doctor` (`--locked`) and a `windows-cross` job that cross-compiles every C++ game-server file for `x86_64-windows-gnu` with mingw-w64, links the DLL and E2E exe and checks the 23 exports. `.github/workflows/bundles-linux-macos.yml` builds the Linux and macOS bundles. On tags matching `v*`, `V*` or `[0-9]*`, both workflows publish release assets to GitHub Releases; the `release_tag` workflow input publishes to an existing tag such as `V4`. The old `build_release.yml` (old zip names, old release tag) was removed.

Environment (`build_release.sh`): `PROJECTR_LAN_IP` (default `127.0.0.1`), `PROJECTR_SKIP_RUST=1` (reuse existing binaries without cargo), `PROJECTR_BUILD_LAUNCHER=1` (also build the egui launcher). Optional signing: `WINDOWS_CERT_PFX_BASE64`/`WINDOWS_CERT_PFX_PATH` + `WINDOWS_CERT_PASSWORD` for `build_release.ps1`; `PROJECTR_MACOS_SIGN_IDENTITY` (+ `PROJECTR_MACOS_CERT_P12_BASE64`, `PROJECTR_MACOS_CERT_PASSWORD`, `PROJECTR_MACOS_NOTARY_PROFILE`) for `build_release.sh` on macOS. Switches (`build_release.ps1`): `-LanIp`, `-SkipRust`, `-SkipLauncher` (the launcher is built by default). On macOS, `build_release.sh` puts Mach-O binaries from `target/release` into the Mac zip, not into the Linux tar. When Inno Setup 6 (`ISCC.exe`) is installed, `build_release.ps1` builds `ProjectR-Setup-Windows-x64.exe` from `installers/ProjectR-Setup.iss` and the bundle contents (the staging `release_pkg` folder is removed after the build); without `ISCC.exe` it skips the installer and keeps the zip, which also has `Install-ProjectR.bat`. GitHub Releases publish the installer plus the individual Windows `.exe`/`.dll` files next to the zip. `Cargo.lock` is committed and both build scripts call `cargo build --locked`.

## 8. Verification Status (this release)

What was run and passed here (Linux cloud VM, no Windows, GPU, console, or phone):
- **Rust tests (v2.2 pass):** `cargo test --locked -p project-r-shared -p project-r-shield -p project-r-discord -p project-r-backend` — 16 shared, 27 shield, 1 bot and 44 backend tests pass. Backend tests now include safe download names and local update-archive SHA-256; orchestrator tests use portable shell commands (`cmd /C` on Windows) instead of `/bin/sh`. `cargo check --locked -p project-r-launcher` passes. `Cargo.lock` is now committed.
- **Discord bot command check:** the Rust bot's `slash_command_definitions_match_discord_limits` test validates all 20 commands against Discord's limits (names, 100-character descriptions, required-before-optional order, choice counts and names). The TypeScript portal bot uses the same corrected `/platform` descriptions. `ProjectR-Bot --once` and the status server on `127.0.0.1:3554` were run; without `DISCORD_BOT_TOKEN` the bot logs that the gateway stays offline.
- **Cross-language tokens:** Rust-issued PS5 and Mac session tokens verify in the C++ `ServerShield`, and a C++-issued PS5 token is accepted by the Rust backend heartbeat endpoint (5 interop checks passed earlier; the token format is unchanged, and iOS/Android tokens use the same format with `m: console`).
- **Live backend smoke:** 63 HTTP checks passed against the built `ProjectR-Backend` on `127.0.0.1:3551/3553`: `/admin` page and bearer protection, platform sessions and heartbeats, bans, crash reports, bridge plans/Root CA/hosts/status, events, shop rotation, quests, replays, orchestrator, accounts and updater manifest.
- **Mobile HTTP smoke:** 16 checks passed against the same backend: `/api/projectr/bridge/plans` lists 7 targets including `ios` and `android`; `/plan/ios` and `/plan/android` return `mode: console`, `transport: wifi_proxy_ipa` / `wifi_proxy_apk`, `PROJECTR_SHIELD_PLATFORM=ios|android`, `PROJECTR_BRIDGE_MODE=mobile` and 16 DNS overrides; iOS and Android sessions issue heartbeat-mode tokens; UA detection works from the `User-Agent` header; valid mobile heartbeats are allowed with no module list; forged tokens and an iOS token used for Android are rejected; mobile abuse still flags `fire_rate` and `damage_cap`; Windows PC stays in `pc` mode.
- **Patch scripts:** `installers/patch_ios_ipa.py` (version `31.40`) and `installers/patch_android_apk.py` (version `44.10`) patched synthetic test archives, wrote `-projectr-version=<version>` with the offline flags, and produced valid output archives. This confirms the all-builds path.
- **C++ for Windows (cross-compile, not MSVC; v2.2 pass):** all 19 game-server `.cpp` files compile for `x86_64-windows-gnu` with Zig 0.13 (mingw-w64 headers) and link as `ProjectR_GS.dll` and `ProjectR-E2E.exe` with `winhttp` + `ws2_32`; the DLL has 23 `ProjectR_GS_*` exports (the new one is `ProjectR_GS_VersionPackJson`). The new `version_pack.cpp` passes a native Linux test: exact `44.10` pack, `OT6.5`, nearest-lower fallback (`43.10` → `40.00`, `45.00` → `44.10`), invalid version/JSON/schema rejection and the JSON summary. Earlier stub-header checks (109/109 smoke, 29/29 mobile, offline E2E `3 passed, 3 skipped`) were not re-run after the version-pack change because their stub harness was not part of this pass.
- **Windows CI (MSVC + E2E, run 51276967501 on commit `3fe2d8a`):** the `windows-build` job passed. Steps: Rust release build, Rust unit tests, MSVC build of `ProjectR_GS.dll` and `ProjectR-E2E.exe`, export check, E2E offline and online, Windows bundle build and contents check, and uploads of the bundle, E2E result and build logs. Linux CI run 51276967514 passed the Rust/script/doctor job and the new mingw-w64 `windows-cross` job.
- **Release pipeline fixes (PR #10, commit `27a49af`):** Windows CI run 51286472810 passed all steps, including the Inno Setup 6 install, `ProjectR-Setup-Windows-x64.exe` build, zip contents check, release executable staging (the installer, eight required exe/dll files and optional `project-r-backporter.exe`) and the `windows-release-exes` artifact upload. Linux CI run 51286474492 passed the Rust/script/doctor job; the mingw-w64 `windows-cross` job result is recorded in the PR. Locally, YAML parse, PowerShell parse, `bash -n`, mock `gh` runs of both release scripts (normal create, create race and missing zip/exe cases), `npm run lint` and `npm run build` passed. Tag filters now match `V4`/`v*` tags; no live release job has run yet and the `V4` release is still empty until both workflows are run from `main` with `release_tag=V4` after merge (no GitHub release write credentials were available here).
- **Portal and site:** `npm run lint` and `npm run build` pass. `website/` was deployed to preview, then production, and re-published; the live page was fetched and checked for the Discord invite, iOS/Android cards, seven bundles and bot fix note.
- **Packaging:** `PROJECTR_SKIP_RUST=1 PROJECTR_LAN_IP=192.168.1.50 bash build_release.sh` produced seven bundles in `dist/` (Windows, Linux/Steam Deck, Mac, Xbox, PS4/PS5, iOS, Android). The iOS/Android bundles carry real `connection-plan.json` output from `ProjectR-Shield plan ios|android`, Root CA, proxy JSON, hosts, patch scripts, guides and examples. No signed `.ipa`/`.apk` is included, and the Linux archive carries debug-built binaries.
- **Windows packaging and installers:** the Visual Studio solution now includes `project-r-e2e.vcxproj`; both C++ projects list the same 17 sources (DLL entry point or E2E `main`). `build_release.ps1` parses cleanly with the PowerShell parser and ran under PowerShell 7.4.6 on this Linux VM with `-SkipRust -SkipLauncher`: it generated the Root CA, wrote real `connection-plan.json` output for all seven targets, built the PS payload self-test, and created all seven bundles. This run found and fixed a real syntax bug (`"$dll:"` must be `"${dll}:"`), backslash-joined relative paths, and JSON/hosts parsing when cargo prints warnings. `cargo check --target x86_64-pc-windows-msvc -p project-r-shared` passes; the other crates need MSVC `lib.exe`/`ml64.exe` for their C dependencies (`ring`, `libudis86-sys`), so they were not cross-checked here. `bash -n` passes for all shell installers and launch scripts. `install-projectr.sh` was run from the extracted Linux bundle with temporary `HOME` folders and `PROJECTR_NO_START=1`: with the launcher present it copied the files, removed itself, and wrote a desktop entry that runs the launcher; without the launcher it wrote a desktop entry for `launch-steamdeck.sh` and printed the next steps. `Install-ProjectR.command` installed the Mac bundle into a temporary `HOME` and printed the next steps (no native binaries in a Linux-built zip); `patch-crossover-bottle.sh` patched a test bottle (Root CA copied, env file written). Both Windows `.bat` files in the zip use CRLF line endings, and `Launch-ProjectR.bat` contains the missing-backend check.

What was not verified:
- **Real Fortnite client, console, or phone play tests.** The MSVC build, export count, E2E offline/online runs and bundle check passed on `windows-latest` in CI, but these use the test harness and a synthetic UDP path; a real game client, launcher DLL injection into the game and live engine reflection calls were not run here. Test each supported build on real hardware.
- **Code signing, notarization and live GitHub Release publishing.** No certificate or Apple identity was available, so the signing paths in `installers/sign-windows.ps1` and `installers/sign-macos-bundle.sh` did not sign a real file. The `release` jobs are skipped on pull requests and were tested locally only with a mock `gh`; no asset has been uploaded to a GitHub Release. The `V4` release stays empty until someone runs both workflows from `main` with `release_tag=V4` (or pushes a new matching tag) after merge. That first live run will show whether `gh release` upload works end to end.
- **Real iOS/Android devices, CrossOver/GPTK/Rosetta, Steam Deck/Proton, Xbox Dev Mode and jailbroken PS4/PS5 sessions.** The bridge/TLS/DNS code and Shield rules are tested in Rust/C++ on localhost; real device trust stores, signing, and the reference ELF payload on Orbis/Prospero were not run.
- **A live Discord gateway connection.** No bot token was available here, so the gateway and real slash-command sync were not exercised. The registration payload is validated by the unit test; restart the bot and check for `Registered 20 Discord slash commands.`
- **`build_release.ps1` and the `.bat` installers.** `build_release.ps1` ran on Windows CI (run 51286472810), including the Inno Setup installer build and bundle creation, and ran under PowerShell 7.4.6 on Linux (`-SkipRust`) where it skipped the installer and built seven bundles. The installer was not installed or launched on a Windows desktop, and `Install-ProjectR.bat`, `Launch-ProjectR.bat` and the GUI launcher windows were not clicked through here. Test those after downloading the release files on Windows.
