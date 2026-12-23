> ### Legal Disclaimer & Non-Commercial Educational Notice
>
> **Project R** is an independent, fan-made, non-commercial, open-source project for **educational research and offline local preservation**. It is **not** affiliated with, endorsed by, sponsored by, or approved by Epic Games, any console vendor, or any IP holder.
>
> - **No proprietary assets, game binaries, leaked code, or keys** are hosted or distributed in this repository. You must supply your own legally obtained files.
> - **Commercial monetization, paywalls, piracy, and attacks on live services or anti-cheat systems are prohibited.**
> - See [`DISCLAIMER.md`](DISCLAIMER.md), [`LICENSE`](LICENSE), [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), [Contributing](.github/CONTRIBUTING.md), and [Security](.github/SECURITY.md).

# Project R

Project R runs local Fortnite builds offline. It has a Rust backend, a C++ game server, a desktop launcher, a hook DLL, a local web portal, and a purple static site. The supported presets cover **OT1 through v44.10**. It supports Windows, Windows handhelds, Linux/Steam Deck, Apple Silicon Macs, virtual machines, Xbox Dev Mode, jailbroken PS4/PS5, iOS, Android, and Chromebook.

**Links:** [Website](https://project-r-b6qqdc.freebuff.site) · [Discord](https://discord.gg/EU5dTS8aTf) · [GitHub](https://github.com/sssssssfhhtgrfeg/Project-RV1) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

**Easy download:** [Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip) · [One-click installer](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat) · [Optional Root CA installer](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Cert.bat) · [All releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

**Local-only boundary:** The backend, portal, and admin API bind to `127.0.0.1` by default. Do not expose their ports to the public internet. The private-LAN bridge is for local devices only and must stay on a private IPv4 network.

## Install and play now

| Platform | Get this | Guide |
| --- | --- | --- |
| Windows PC / laptop | [ProjectR-Windows-PC-Handheld.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip) | [Windows PC and laptop](#windows-pc-and-laptop) |
| Windows handheld (ROG Ally, Legion Go, MSI Claw) | Same Windows zip | [Windows handheld](#windows-handheld) |
| Linux / Steam Deck | [ProjectR-Linux-SteamDeck.tar.gz](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz) | [Linux / Steam Deck](#linux--steam-deck) |
| Apple Silicon Mac (M1–M5) | [ProjectR-Mac-AppleSilicon.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip) | [Apple Silicon Mac](#apple-silicon-mac) |
| Virtual machine | Windows zip in a Windows guest, or host backend + guest client | [Virtual machine](#virtual-machine) |
| Xbox Dev Mode | Xbox bundle on [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases) | [Xbox Dev Mode](#xbox-dev-mode) |
| PS4 / PS5 (jailbroken) | PS4/PS5 bundle on Releases | [PS4 / PS5](#ps4--ps5-jailbroken) |
| iOS (iPhone / iPad) | iOS bundle on Releases | [iOS](#ios-iphone--ipad) |
| Android / Chromebook | Android bundle on Releases | [Android / Chromebook](#android--chromebook) |

**Fastest path (Windows):**

1. Download the Windows zip and extract it to a folder you can write to.
2. Double-click `Install-ProjectR.bat` (or `Launch-ProjectR.bat` to run in place).
3. Open `ProjectR-Launcher.exe`. Select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, pick a playlist, then click **Play Offline Session**.
4. Optional: double-click `Install-ProjectR-Cert.bat` only for the LAN HTTPS bridge, a console or phone through this PC, or browser trust. It installs for the current Windows user with no Administrator prompt.
5. Keep the backend on `127.0.0.1` unless you use the private-LAN bridge.

The [website platform hub](https://project-r-b6qqdc.freebuff.site/#platforms) has the same tutorials in a purple step-by-step layout. Every platform needs your own legally obtained Fortnite build; no game files, keys, or signed apps are hosted here.

## Platform tutorials

### Windows PC and laptop

1. Extract the Windows zip and run `Install-ProjectR.bat`.
2. In `ProjectR-Launcher.exe`: **Browse** → pick your build folder → **Auto-Detect Version** → keep **Windows Desktop (x64)** → **Prepare & Clone Client** → pick a playlist → **Play Offline Session**.
3. Wait for the lobby, then open **Console** in the launcher or `http://127.0.0.1:3000` and send `listassets weapons` to test the bridge.
4. If DLL injection or port binding fails, right-click the launcher and choose **Run as administrator**. Check `README-BUNDLE.txt` for any `NOT INCLUDED` line.

Full notes: [`packaging/windows/WINDOWS-NOTES.md`](packaging/windows/WINDOWS-NOTES.md).

### Windows handheld

1. Use the same Windows zip and `Install-ProjectR.bat`.
2. Choose **Windows Handheld** in the launcher. `PROJECTR_PERF_PROFILE=auto` selects the handheld tier: 30 Hz tick, shorter cull distance, lower AI/NPC update rate.
3. Lower the in-game resolution to 720p or 900p if frame rate drops.
4. Vendor overlays (Armoury Crate, Legion Zone, MSI Center, Steam overlay, Xbox Game Bar) work normally. Anti-cheat never blocks handheld hardware or overlays.

### Linux / Steam Deck

1. Download `ProjectR-Linux-SteamDeck.tar.gz`, extract it, and run `./install-projectr.sh` (or `./launch-steamdeck.sh` in place).
2. Run the Windows Fortnite client through Proton or Wine. Steam launch options:

   ```text
   WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b" PROJECTR_PLATFORM=linux_steam_deck PROJECTR_PERF_PROFILE=auto %command% -saveddirsuffix=ProjectR -epicportal -skippatchcheck
   ```

3. Open `http://127.0.0.1:3000` for the portal. The backend log is `/tmp/projectr-backend.log`.
4. A tar built on Windows has scripts only. Build on Linux with `cargo build --release --workspace` and rerun `build_release.sh`.

Wine, Proton, DXVK, VKD3D-Proton, gamescope, MangoHud, vkBasalt, gamemode, and the Steam runtime are allowed by anti-cheat. Full notes: [`packaging/linux/STEAM-DECK-NOTES.md`](packaging/linux/STEAM-DECK-NOTES.md).

### Apple Silicon Mac

1. Download `ProjectR-Mac-AppleSilicon.zip`, extract it, and run `./Install-ProjectR.command`.
2. Patch your bottle: `./patch-crossover-bottle.sh --bottle "$HOME/Library/Application Support/CrossOver/Bottles/ProjectR"`.
3. Start the backend, then run `./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/ProjectRClient-Win64-Shipping.exe"`.
4. If native Mac binaries are missing, run the backend on another LAN machine and set `PROJECTR_BACKEND_URL=http://<lan-ip>:3551`, or build with `cargo build --release --workspace` on macOS.

MoltenVK, D3DMetal, wine64-preloader, CrossOver, GPTK, and Rosetta layers are allowed by anti-cheat. Full notes: [`packaging/mac/CROSSOVER-NOTES.md`](packaging/mac/CROSSOVER-NOTES.md).

### Virtual machine

Select **Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)** in the launcher, portal/Discord `/platform`, or `GET /api/projectr/platforms`. Platform id and aliases: `virtual_machine`, `vm`, `vmware`, `virtualbox`, `hyper_v`, `hyperv`, `qemu`, `kvm`, `proxmox`, `parallels`, `cloud_vm`.

1. Give the VM at least **4 GB RAM**, 3D acceleration, and a **bridged** or **host-only** private network adapter for host-to-VM play.
2. In a Windows guest, extract the Windows zip and run `Install-ProjectR.bat`. Or keep the backend on the host and set `PROJECTR_BACKEND_URL=http://<host-ip>:3551` in the guest.
3. Select **Virtual Machine**, click **Prepare & Clone Client**, then **Play Offline Session**.
4. The VM profile writes `PreferredRHI=DX11`, dynamic resolution, 1280×720, 60 FPS, and fullscreen to `GameUserSettings.ini`. The game server uses a 45 Hz VM tier with 200000 cull distance, 12 Hz AI, 8 Hz NPCs, and 120 replicated actors. `PROJECTR_PLATFORM=virtual_machine` and `PROJECTR_PERF_PROFILE=vm` are set automatically.
5. `ProjectR-Shield plan virtual_machine --lan-ip <ip>` or `/api/projectr/bridge/plan/virtual_machine` returns the `native_dll_vm` plan and environment.

Anti-cheat never blocks a VM or hypervisor. VMware, VirtualBox, Hyper-V, KVM/QEMU, Proxmox, Parallels, virtio, SVGA3D, and virtual audio/network drivers are allowed. Full notes: [`packaging/vm/INSTALL-VM.md`](packaging/vm/INSTALL-VM.md).

### Xbox Dev Mode

1. On the host PC, set `lan_ip` in `bridge-config.toml` to your private LAN IP, merge `[bridge]` into `ProjectR.toml`, and start `ProjectR-Backend.exe`.
2. Allow UDP 53, TCP 80, TCP 443, TCP 3551, TCP 3552, and UDP 7777+ on the private network. Binding ports 53/80/443 needs Administrator rights.
3. Install and trust `ProjectR_RootCA.crt` in the Dev Mode certificate store, set the Xbox DNS to Manual with the host IP as Primary DNS, then run your own UWP/GDK Fortnite client.

No UWP game package is included. Xbox clients use server-side heartbeat checks and signed tokens without PE module scans. Full guide: [`packaging/xbox/DEV-MODE-GUIDE.md`](packaging/xbox/DEV-MODE-GUIDE.md).

### PS4 / PS5 (jailbroken)

1. On the host, enable the LAN bridge with your LAN IP and allow UDP 53, TCP 80/443, TCP 3551/3552, and UDP 7777+.
2. Set the console DNS to the host IP (or HTTP proxy `<host-ip>:80`) and trust `ProjectR_RootCA.crt` in the store used by your payload or network stack.
3. Put `backend=<host-ip>:3551` in `payload/url_redirector.cfg`, load `payload/url_redirector.elf` with your homebrew loader, then launch Fortnite. Build the payload with a matching Orbis/Prospero SDK for real hardware; the bundled ELF is a host reference build.

No firmware offsets or PSN/Epic online bypass are included. PlayStation clients use signed tokens and server-side heartbeat checks without PE module scans. Full guide: [`packaging/ps/INSTALL-PS4-PS5-JB.md`](packaging/ps/INSTALL-PS4-PS5-JB.md).

### iOS (iPhone / iPad)

1. Start the backend on your PC, Mac, Linux machine, or Chromebook and enable the LAN bridge with your private IP.
2. Patch your own decrypted `.ipa` with `python3 patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-iOS-3.5.ipa 3.5`, then sign it with your certificate (Sideloadly, AltStore, SideStore, or Xcode).
3. Install the signed `.ipa` with Sideloadly, AltStore, SideStore, the portal OTA button, or `ideviceinstaller -i ProjectR-iOS-3.5.ipa`.
4. Copy `ProjectR_RootCA.crt` to the device, install the profile, enable full trust in **Certificate Trust Settings**, and set the Wi-Fi proxy or DNS to the host IP in `ios-proxy.json`.
5. Launch Fortnite while the bridge runs. Early builds fit the proxy + Root CA path best; newer builds use stronger pinning.

No Apple-signed app or `.ipa` is included. iOS clients use signed tokens and server-side heartbeat checks. Full guide: [`packaging/ios/INSTALL-IOS.md`](packaging/ios/INSTALL-IOS.md).

### Android / Chromebook

1. Start the host on a PC, Mac, Linux machine, or Chromebook Linux terminal and enable the LAN bridge with your private Wi-Fi or Tailscale IP.
2. Patch, align, and sign your own APK:

   ```bash
   python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk 5.41
   zipalign -f 4 ProjectR-Fortnite.apk ProjectR-Fortnite-aligned.apk
   apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk ProjectR-Fortnite-aligned.apk
   ```

3. Uninstall any old Fortnite app, install the signed APK, install `ProjectR_RootCA.crt` as a user CA, and point the Wi-Fi proxy or private DNS at the host IP in `android-proxy.json`.
4. Launch Fortnite while the bridge runs. The backend uses ports 3551/3552 and game server UDP 7777+.

No signed APK or game file is included. Android clients use signed tokens and server-side heartbeat checks. Full guide: [`packaging/android/INSTALL-ANDROID.md`](packaging/android/INSTALL-ANDROID.md).

## What to do in game

1. Wait for the lobby. The launcher has already started the backend and injected `ProjectR_Hook.dll` and `ProjectR_GS.dll`.
2. Open **Console** in the launcher, or open `http://127.0.0.1:3000` and select **Console**.
3. Check the badge. **Hook polling** means the hook is connected. **Hook waiting** means start a Play session with both DLLs.
4. Send `listassets weapons`. A `done` row with `Applied in ProjectR_GS: listassets weapons` means the command bridge works.
5. Start or join a match. Try `god`, `infammo`, `spawnbot 10`, `spawnboss Boss_Titan`, `hirenpc`, `spawnvehicle <VehicleName>`, or `cheatscript god; infammo; timescale 1.5`.
6. Read each result. A failed command shows `error`. Check the arguments and make sure both DLLs are loaded.
7. Locker and shop edits send an XMPP `com.epicgames.mcp.profile_updated` refresh to the open lobby, so cosmetics and loadouts should update without a restart. If your build does not refresh, restart the session.

See [When you load into Fortnite](#when-you-load-into-fortnite) for the full tutorial and [Console command bridge](#console-command-bridge) for the command list. Optional local portal from source: run `npm install`, then `npm run dev`, and open `http://127.0.0.1:3000`. To sync portal locker equips to the live backend profile, start the backend and portal with the same `PROJECTR_ADMIN_TOKEN`; otherwise the portal still updates its own vault and reports `backendSynced: false`.

## Play with friends (current status)

**Solo offline play works now. Real two-player Fortnite sessions are experimental and not verified yet. Do not advertise friend multiplayer as finished.**

**Experimental LAN setup:**

1. Put the host and the other device on the same private Wi-Fi or a private Tailscale network. Never open ports to the public internet.
2. In `ProjectR.toml`, set `[bridge] enabled = true` and `lan_ip` to the host's private IPv4 address. Or pass `PROJECTR_LAN_IP=<host-ip>` when you build a bundle.
3. Start a Play session on the host. Ports: HTTP `3551`, XMPP `3552`, admin `3553` (loopback only), and game server UDP `7777` and up.
4. Check the plan with `ProjectR-Shield plan <target> --lan-ip <host-ip>` or `GET /api/projectr/bridge/plan/<target>`.
5. Set `PROJECTR_MATCH_KEY` before launch to use a private custom match key. The C++ LAN UDP relay (`GameServerNet`) shares party teams for connected relay players.

**What exists now:** local friends, presence, party, invite, matchmaking ticket/session, and custom-match routes in the backend, plus the C++ LAN UDP relay.

**Current limits:**

- `POST /account/api/oauth/token` always signs in as `ProjectR_OfflineUser`. Two clients on the same backend share one account. Separate backends do not share parties, friends, or matchmaking tickets.
- No live test has joined two Fortnite clients through the backend, EOS party, or matchmaking. The C++ LAN relay is not a substitute for Fortnite replication.
- Real friend sessions need per-client account mapping, shared session routing, and a live two-client test per Fortnite era. Until then, treat multiplayer as experimental and local-test only.

## Anti-cheat and safety

Anti-cheat is back for every platform and hardware, including Linux, Steam Deck, Apple Silicon, virtual machines, consoles, and mobile. It is enabled by default: `ProjectR.toml` `[anticheat]` points to the rules in `projectr_anticheat.toml`.

**What it checks**

- Injected or loaded cheat modules and tools by blocked name (for example Cheat Engine, x64dbg, Process Hacker, Frida, Extreme Injector). Consoles and mobile do not need to report a module list.
- Server-side heartbeat checks: impossible movement/speed/teleport, fire-rate and damage anomalies, packet/byte floods, build/edit/inventory mutation limits, inventory hash mismatch, and desync counts.
- Signed session tokens (HMAC-SHA256) and banned accounts.

**What it never blocks**

- It never blocks for OS, hardware, platform, VM/hypervisor, jailbreak, or controller type. VMware, VirtualBox, Hyper-V, KVM/QEMU, Proxmox, Parallels, virtio, SVGA3D, Wine, Proton, DXVK, VKD3D, gamescope, MangoHud, vkBasalt, gamemode, Steam overlay, CrossOver, GPTK, Rosetta, MoltenVK, D3DMetal, vendor handheld overlays, and console/mobile User-Agents are explicitly allowed.
- Unknown platform libraries are not flagged. Only real cheat names and signals trigger a flag.

**Controls**

- Disable: set `enabled = false` in `projectr_anticheat.toml`, or set `PROJECTR_ANTICHEAT_ENABLED=0`.
- Check rules with `ProjectR-Shield verify-config projectr_anticheat.toml`.
- `ProjectR-Shield` keeps connection plans, Root CA, LAN bridge, doctor, and version packs, plus the anti-cheat engine and config check.
- The admin dashboard at `http://127.0.0.1:3553/admin` has the Anti-Cheat tab (heartbeats and suspicion scores), manual bans, crash reports, and moderation tools.
- Backend endpoints: `POST /api/projectr/shield/session`, `POST /api/projectr/shield/heartbeat`, `GET /api/projectr/shield/scores`, `POST /api/projectr/shield/ban`, `DELETE /api/projectr/shield/ban/:account_id`, `POST /api/projectr/shield/crash`, and `GET /api/projectr/shield/crashes`.
- The hook keeps the offline redirect, TLS and EOS session stubs, Pak/IoStore signature bypass, trainer, console bridge, and the injection guard. The guard blocks only known cheat module names when they load while anti-cheat is enabled; normal overlays (Steam, Discord, capture tools), OS modules, hardware drivers, Wine/Proton, CrossOver and VM modules are never blocked. `ProjectR_Hook_VerifyAdminSecret` only verifies `PROJECTR_ADMIN_TOKEN` and has no side effect; `ProjectR_Hook_AuthorizeAdmin` grants a 15-minute bypass, `ProjectR_Hook_RevokeAdmin` clears it, and `ProjectR_Hook_Shutdown` clears it too. There is no hardcoded secret.
- The admin bearer token comes from `PROJECTR_ADMIN_TOKEN` or a generated `pr_admin_*` token printed in the backend log. Signed session tokens use `PROJECTR_SHIELD_SECRET` when set; otherwise the backend creates a local install secret on first start.
- `POST /api/projectr/shield/session` requires proof of account ownership: the admin bearer token, or a live account login/OAuth token issued for the same `accountId`. Log in or register first, or use the admin token for local operator tools. Anonymous callers cannot mint tokens.
- `POST /api/projectr/shield/heartbeat` requires a valid signed session token for the same account and platform. Missing, expired, forged, or mismatched tokens return 401 and never change scores, heartbeats, or bans.
- `POST /api/projectr/equip` requires the admin bearer token for every caller, including loopback relays. Give the backend and portal (and Discord bot, when used) the same `PROJECTR_ADMIN_TOKEN` so portal locker equips sync to the live profile.
- In-game admin whitelisting in `ProjectR_GS.dll` is bound to one player ID, expires after 15 minutes, and can be revoked. `ProjectR_GS_AuthorizeAdmin` only verifies the secret and never whitelists a fixed player; use `ProjectR_GS_AuthorizeAdminForPlayer` and `ProjectR_GS_RevokeAdmin`.
- `ProjectR_GS.dll` validates heartbeat tokens with `PROJECTR_SHIELD_SECRET`. It fails closed when the secret is empty, so set the same `PROJECTR_SHIELD_SECRET` in the launcher environment if you use C++ server-side heartbeat token validation.

**Honest status:** Engine, token, platform-exemption, and config tests run in unit tests. Live enforcement inside a real Fortnite client and two-player session is not tested yet. Test with the build you supply.

## Performance and load times

What is tuned already:

- Use the release bundles for the fastest setup. They ship prebuilt Rust binaries (thin LTO, `codegen-units = 1`) and the MSVC game-server DLLs.
- The static site is plain HTML, CSS, and small vanilla JS with no frameworks. Shop images declare dimensions and load lazily.
- The portal ships as one small prebuilt Vite bundle. Use the built assets in normal play; `npm run dev` is for development.
- The auto-update scanner reads at most 4 MB per file, caps file and asset counts, and merges previous results. Asset lookups use the manifest and SQLite index. Encrypted containers open only when AES keys exist; `retoc` attempts are time-bounded.
- The game server picks hardware tiers automatically (`auto`, `vm`, `low_end_handheld`, `legacy_console`, `current_console`, `desktop`, `high_end`). The launcher chooses the profile from the device, and the server scales tick rate, cull distance, AI/NPC rates, and replication for the weakest connected client platform.
- Keep backend and portal on the same machine for loopback speed. For consoles and phones, use a wired host or 5 GHz Wi-Fi on a private LAN.
- Encrypted index scanning needs AES keys for encrypted paks and the optional `retoc` sidecar for encrypted `.utoc` names. Without them, scans use file names and embedded strings.

## Windows Root CA (optional)

Local loopback play on a regular Windows PC does not need a certificate. Install `ProjectR_RootCA.crt` only for the LAN HTTPS bridge, a console or phone through this PC, or browser trust.

- In the Windows bundle, double-click `Install-ProjectR-Cert.bat`. It installs the certificate for the current Windows user with **no Administrator prompt**, generates the Root CA if it is missing, imports it into `Cert:\CurrentUser\Root`, and prints the thumbprint.
- Current user manual install: `powershell -ExecutionPolicy Bypass -File .\install-root-ca.ps1`.
- All users, from an already elevated PowerShell only: `Import-Certificate -FilePath .\ProjectR_RootCA.crt -CertStoreLocation Cert:\LocalMachine\Root`.
- Keep `ProjectR_RootCA.key` private on the host PC. Never share that key.

## When you load into Fortnite

Use this tutorial after the client reaches the lobby. The launcher has already started the backend on `127.0.0.1` and injected `ProjectR_Hook.dll` and `ProjectR_GS.dll`.

1. **Open Console.** Select the **Console** tab in the launcher, or open `http://127.0.0.1:3000` and select **Console** in the portal.
2. **Check the hook badge.** `Hook polling` means the hook is talking to the backend. `Hook waiting` means no hook poll arrived in the last 6 seconds. Start a Play session with the hook and game server enabled.
3. **Test the bridge.** Send `listassets weapons`. A `done` row with `Applied in ProjectR_GS: listassets weapons` means the command reached the game server.
4. **Start or join a match.** Pick your playlist in the launcher before launch, or use the normal in-game match start. The local matchmaking session points to `127.0.0.1:7777`.
5. **Use sandbox commands in the match.** Click a quick command or type your own:
   - `god`, `infammo`, `instantreload`: toggle cheats.
   - `spawnbot 10`: spawn bots. `spawnboss Boss_Titan`: spawn a boss. `hirenpc`: hire a follower.
   - `giveweapon WID_Assault_Auto_Athena_SR 1`: add a weapon. Use `listassets weapons` to find names from your build.
   - `spawnsidekick`, `spawnvehicle <VehicleName>`, `spawnrebootvan`, `givewingsuit`, `giveselfrevive`.
   - `setgravity 0.5`, `timescale 1.5`, `skiptostorm 3`, `botsfreeze 1`.
   - `cheatscript god; infammo; timescale 1.5`: run several commands in one line.
6. **Read the result.** Each command moves from `queued` to `dispatched` to `done` or `error`. If a command fails, check the arguments and make sure both DLLs are loaded in the game process.
7. **Profile and shop changes.** Edit the locker and shop in the portal, Discord bot, or backend. The backend sends an XMPP `com.epicgames.mcp.profile_updated` refresh so the open lobby reloads the Athena profile. Live Fortnite hot-reload is not yet tested here; if the lobby does not change, restart the session.

The live in-game call path needs a real Fortnite client with both DLLs. It was not tested in this build environment. See [Verification status and limits](#verification-status-and-limits).

## Auto-update pipeline

New build files are indexed automatically. The scanner runs from the backend watcher, from the launcher before each session, from the portal, or by hand.

**What it scans**

- `.pak`, `.utoc`, and `.ucas` files in `PROJECTR_FORTNITE_DIR`, `ProjectR_Data/builds`, `ProjectR_Data/paks`, `data/fortnite`, and any folder you pass explicitly.
- AES key files such as `aes_keys.json`, `AESKeys.json`, and `*.aes`. Only the count and file names are stored; key values are never written to the manifest.

The scanner reads file names, bounded printable ASCII/UTF-16LE strings, and decrypted directory indexes. Encrypted `.pak` indexes open with keys loaded from `aes_keys.json` / `*.aes` through the `unpak` reader. Encrypted `.utoc` directory indexes open when the optional [retoc](https://github.com/trumank/retoc) binary is set with `PROJECTR_RETOC` or placed next to the backend. Keys stay in memory only and are not passed on the `retoc` command line; `retoc` calls are time-bounded. Oodle-compressed chunk contents are not decoded for extra strings; asset names from the directory index are still indexed.

**What it indexes**

| Group | Examples |
| --- | --- |
| Cosmetics | `AthenaCharacter`, `AthenaBackpack`, `AthenaPickaxe`, `AthenaDance`, `AthenaItemWrap`, `AthenaGlider`, `AthenaSkyDiveContrail`, `CosmeticShoes`, `SparksSong`, `CosmeticCompanion` |
| Battle Pass and passes | `AthenaSeasonItemDefinition`, reward tracks, seasonal pass entries |
| Storefront | `FortCatalogOffer`, `FortMtxOfferData`, bundles |
| Gameplay | `UFortWeaponItemDefinition`, `UFortWorldItemDefinition`, `UFortAthenaAIBotCustomizationData`, vehicles, ability sets |

**Saved files**

- `data/auto_update_manifest.json` is the versioned manifest. It is mirrored to `ProjectR_Data/auto_update_manifest.json`.
- `data/auto_update_index.sqlite` is the SQLite index. Tables: `manifest_meta` (one row per build version) and `assets` (category, id, name, kind, template id, path, source). It is mirrored to `ProjectR_Data/auto_update_index.sqlite`.
- Old assets merge into new scans, so a rescan does not drop items that were indexed before.

**Run a scan by hand**

```bash
cargo run -p project-r-backend -- --scan-auto-update \
  --build-folder /path/to/Fortnite \
  --build-version 44.10 \
  --data-dir data \
  --database-dir ProjectR_Data
```

**HTTP and CLI endpoints**

| Method and path | Purpose |
| --- | --- |
| `GET /api/projectr/auto-update/manifest` | Latest manifest JSON from backend memory. |
| `POST /api/projectr/auto-update/scan` | Scan now. Body: `build_folder`, `build_version`, `extra_dirs`. |
| `GET /api/projectr/catalog/cosmetics` | Built-in catalog plus manifest cosmetics. Alias: `/api/projectr/cosmetics`. |
| `GET /api/projectr/auto-update/status` | Portal proxy with backend and local-file fallback. |
| `POST /api/projectr/auto-update/scan` | Portal proxy to the backend scan. |

**Environment variables**

- `PROJECTR_AUTO_UPDATE_WATCH_SECS`: watcher interval in seconds. Default `60`. Set `0` to disable. The watcher scans only build container/AES-key files and rescans once on startup if files changed while the backend was stopped.
- `PROJECTR_AUTO_UPDATE_MANIFEST`: override the manifest path.
- `PROJECTR_AUTO_UPDATE_SQLITE`: override the SQLite path.
- `PROJECTR_FORTNITE_DIR`: extra default build folder to scan.
- `PROJECTR_RETOC`: absolute path to a trusted `retoc` binary for `.utoc` indexes. A binary next to the backend executable is also trusted. `PATH` lookup is off unless `PROJECTR_RETOC_ALLOW_PATH=1` is set.
- `PROJECTR_RETOC_ALLOW_ARGV_KEY`: `retoc` only accepts AES keys as a command-line argument, which other local processes can read. Encrypted `.utoc` key attempts stay off unless you explicitly set `PROJECTR_RETOC_ALLOW_ARGV_KEY=1`. Without it, `.utoc` scans run only in no-key mode.
- `PROJECTR_RETOC_BUDGET_SECS`: total time budget for all `retoc` attempts in one scan. Default `90` seconds; each attempt is capped at 30 seconds and a timeout stops retries for that container.
- Unchanged files reuse cached size/mtime fingerprints in the manifest `fileCache` so rescans skip them. `fileCache` is stripped from HTTP API responses and kept only in the local manifest/index files.

The launcher runs this scan before it starts the game. It first calls the backend scan endpoint and falls back to `ProjectR-Backend --scan-auto-update`. Set `PROJECTR_SKIP_AUTO_SCAN=1` or pass `--no-auto-scan` to skip it.

## Offline downtime bypass

The backend serves these local routes:

| Method and path | Response |
| --- | --- |
| `GET /lightswitch/api/service/bulk/status` | HTTP 200, status `UP`, message `Project R Offline Ready`, catalog `a7f138b2e51945ffbfdacc1af0541053` |
| `GET /lightswitch/api/service/:serviceId/status` | Same single status object for the service id |
| `GET /waitingroom/api/waitingroom` | HTTP 204 with an empty body, always |
| `GET /fortnite/api/v2/versioncheck/:platform` | HTTP 200 `{"type":"NO_UPDATE"}` |
| `GET /fortnite/api/versioncheck` | HTTP 200 `{"type":"NO_UPDATE"}` |
| `GET /content/api/pages/fortnite-game` | Valid JSON. `emergencynoticev2` is cleared. Shop, news, and Battle Pass blocks come from the latest manifest. |
| `GET /fortnite/api/cloudstorage/system` | System file list with `DefaultGame.ini` and a build hotfix file |
| `GET /fortnite/api/cloudstorage/system/DefaultGame.ini` | Local hotfix with `bEnableDowntime=false` and seasonal entries |
| `GET /fortnite/api/storefront/v2/catalog` | `BRDailyStorefront`, `BRWeeklyStorefront`, and `SeasonalStorefront` offers built from the manifest or the active custom shop, priced at 0 V-Bucks by default |
| `GET /fortnite/api/matchmaking/session/findPlayer/:accountId` | Local session at `127.0.0.1:7777` with no queue delay |
| `GET /fortnite/api/game/v2/matchmakingservice/ticket/player/:accountId` | Ticket plus local session and an XMPP `Play` broadcast |
| `GET /fortnite/api/matchmaking/session/:sessionId` | Local session at `127.0.0.1:7777` and an XMPP `Play` broadcast |

The Athena profile syncs `season_num`, `book_purchased: true`, and `book_level` to the active build. Offline shop purchases and pass-tier purchases work through `PurchaseCatalogEntry`. `ClaimMfaEnabled` claims tiers offline and can equip a slot. Optional `[offline_shop]` settings in `ProjectR.toml` control the zero-price mode and slot counts.

## Item shop rotation and PNG tiles

The item shop has 24 curated offers with PNG tiles. The PNGs are committed in `public/shop/` (portal) and `website/public/shop/` (site).

**Automatic rotation (8 PM local by default)**

- The shop day starts at **20:00 local time**. The hour is configurable:
  - Portal: `SHOP_ROTATION_HOUR=20` (0-23, default `20`). Example: `SHOP_ROTATION_HOUR=20 npm run dev`.
  - Backend: `[shop_ai] rotation_hour = 20` in `ProjectR.toml` (default `20`; older configs without the key use 20).
- **Same slot = same shop.** The portal seeds each slot key (`YYYY-MM-DD` of the 8 PM open) and the backend seeds each slot key plus build version, so the same time slot always generates the same offers.
- **Different slot = different shop.** The 8 PM boundary picks a new mix. The portal auto shop shows 9 offers: 3 Featured, 4 Daily, and 2 Curated Bundles. The in-game storefront mixes offers from the latest auto-update manifest with the preseeded catalog.
- **Manual rotate.** Click **Rotate now** in the portal or call `POST /api/projectr/shop/rotate`. Each manual rotate increments the slot's counter/nonce, so the new shop differs from the previous one. The scheduler returns to the normal slot at the next 8 PM boundary.
- The portal status card shows the current slot, next rotation time, rotation ID, and mode. `GET /api/vault/shop/status` and `GET /api/projectr/shop/rotation/status` return schedule data.

**Custom shops**

1. Open the portal **Shop** tab and click **Custom shop**.
2. Pick offers from the PNG pool and/or add an item template ID with a title, section, and price. A custom shop can hold up to 12 offers. **Use current shop** loads the active offers into the builder for editing.
3. Click **Save custom shop**. The shop switches to custom mode and pauses automatic rotation.
4. Click **Return to automatic** to clear custom mode and restore the automatic shop for the current slot, or **Rotate now** to leave custom mode with a fresh manual rotation.

Custom pool offers keep their static PNG. Custom template items get a generated PNG from `GET /api/shop/tile.png?title=...&section=...&rarity=...&category=...&price=...`. The portal renders these with the `sharp` dependency and the bundled Hack font (`assets/fonts/Hack-Regular.ttf`, MIT license). Custom save, rotate, and auto-reset actions sync to the backend when it is running. If the backend is offline, the portal says the in-game storefront was not updated.

**Shop routes**

| Route | Purpose |
| --- | --- |
| `GET /api/vault` | Vault plus `shopSchedule` and `shopPool`. |
| `GET /api/vault/shop/status`, `GET /api/vault/shop/pool` | Current schedule and mode, or the 24 pool offers with PNG URLs. |
| `POST /api/vault/shop/rotate`, `POST /api/vault/shop/auto` | Manual rotation or return to automatic mode. |
| `POST /api/vault/shop/custom` | Save a custom shop. Body: `name`, optional `templateIds`, optional `customItems` (`templateId`, `title`, `section`, `priceVbucks`, `description`, `category`, `rarity`). |
| `GET /api/shop/tile.png` | Dynamic PNG tile for custom offers. |
| `POST /api/projectr/shop/rotate` | Backend manual rotate: new manifest storefront catalog and ShopAI catalog. |
| `POST /api/projectr/shop/custom` | Backend custom storefront. Body: `name`, `offers` (`templateId`, `title`, `description`, `section`, `priceVbucks`). |
| `POST /api/projectr/shop/auto` | Backend return to the automatic storefront. |
| `GET /api/projectr/shop/rotation/status` | Backend mode (`auto` or `custom`), slot, next rotation, and offer counts. |

**PNG assets**

- `scripts/generate-shop-pngs.ts` renders every pool offer to a 640×360 PNG tile and writes it to `public/shop/` and `website/public/shop/`.
- Regenerate after editing `server/shopCatalog.ts`: `npx tsx scripts/generate-shop-pngs.ts`.
- Tiles show the offer title, section, category, rarity, and price.

## C++ game server sandbox

The game server resolves classes, properties, and functions through runtime reflection (`StaticFindObject`, `StaticLoadObject`, `GUObjectArray`, `FindPropertyByName`, `ProcessEvent`). It has no hardcoded offsets. Commands read `data/auto_update_manifest.json` (or `ProjectR_Data/auto_update_manifest.json`, or `PROJECTR_AUTO_UPDATE_MANIFEST`) and reload when the file changes.

Send commands through the host command channel (`ProjectR_GS_ApplyHostCommand` or UDP host commands) or a `cheatscript` line.

| Command | Action |
| --- | --- |
| `giveweapon <AssetNameOrPath> [Count]` | Find a weapon or world item in the manifest or reflection index and add it to the player inventory. |
| `listassets <Category> [Filter]` | List `weapons`, `bots`, `bosses`, `vehicles`, `sidekicks`, or `abilities` from the manifest and object array. |
| `modweapon <FireRateMult> <DamageMult> <NoRecoil 0\|1> <NoSpread 0\|1>` | Change active ranged weapon stats at runtime. |
| `spawnbot [Count]` | Spawn AI bots around the player with manifest cosmetics and active bot behavior. |
| `spawnboss <BossNameOrPath>` | Spawn a boss at the crosshair with its mythic weapon, health, and shield pools. |
| `hirenpc [Archetype]` | Spawn a friendly follower that follows, fights, responds to pings, and revives a downed player. |
| `spawnsidekick [SidekickId]` | Spawn and attach a companion from the manifest. |
| `givewingsuit` / `toggleglide` | Grant the wingsuit item or toggle gliding and skydive state. |
| `spawnrebootvan` / `spawnvehicle <VehicleName>` | Spawn a drivable Reboot Van or a manifest vehicle at the crosshair. |
| `giveselfrevive` | Grant the self-revive item and allow solo DBNO self-revive. |
| `god`, `infammo`, `instantreload` | Toggle god mode, infinite ammo, and instant reload. |
| `setgravity <scale>`, `timescale <value>` | Set gravity scale and game time scale. |
| `skiptostorm <phase>` | Jump the storm to a phase. |
| `botsfreeze <0\|1>` | Freeze or resume bot ticks. |
| `cheatscript <...>` / `script <...>` | Run sandbox lines in sequence. |

## Console command bridge

The console command bridge sends commands from local tools to the running game. It has three parts:

1. **Queue.** The launcher Console tab, the portal Console tab, or a local script sends `POST /api/projectr/console/command` with `{"command":"spawnboss Boss_Titan","source":"portal"}`.
2. **Poll and run.** `ProjectR_Hook.dll` polls `GET /api/projectr/console/next` every 250 ms while the game runs. It splits the command line and calls `ProjectR_GS_ApplyHostCommand` in `ProjectR_GS.dll` in the same game process.
3. **Report.** The hook sends `POST /api/projectr/console/result` with `{"id":"...","ok":true,"message":"..."}`. The launcher and portal show recent commands from `GET /api/projectr/console/history`.

Backend endpoints (loopback only):

| Method and path | Purpose |
| --- | --- |
| `POST /api/projectr/console/command` | Queue one sandbox or host command. Max 512 characters, one line. |
| `GET /api/projectr/console/next` | Hook poll. Returns one claimed command, or HTTP 204 when empty. |
| `POST /api/projectr/console/result` | Hook reports `id`, `ok`, and an optional `message`. |
| `GET /api/projectr/console/history?limit=40` | Recent commands, newest first, plus `hookConnected`, `lastPollAt`, and `pending`. |

The queue keeps up to 100 pending commands and the last 200 records in memory. If a claimed command gets no result in 12 seconds, it becomes queued again. The portal proxies `GET /api/projectr/console/history` and `POST /api/projectr/console/command`.

Example:

```bash
curl -X POST http://127.0.0.1:3551/api/projectr/console/command \
  -H "Content-Type: application/json" \
  -d '{"command":"cheatscript god; infammo; timescale 1.5","source":"curl"}'
```

Limits: the game must run with both `ProjectR_Hook.dll` and `ProjectR_GS.dll` loaded. The hook calls the existing host command export; it does not inject keystrokes into the game console or hook a UE console widget. The queue and parser are tested on loopback, but the live in-game call path was **not** tested in a real Fortnite client.

## Launcher and hook

The launcher now has these tabs:

- **Start Here** (default): a short description of the new launcher, a **Things to do** checklist with one-click buttons (prepare, scan, play, open portal, open Console), links to the portal, website, and README, a list of what is new, and quick buttons for the other tools.
- **Play**: season preset or custom version, build folder, scan for builds, target device, playlist, bot fill, Play, and Stop.
- **Console**: send a sandbox or host command, quick command buttons, hook status, and recent command history with results.
- **Locker**, **ShopAI**, **Backport**, **Shield**, **Account**: the existing admin and setup tools.

The launcher passes these flags to the client:

```text
-epicapp=Fortnite -epicenv=Prod -epiclocale=en-us -epicportal -noeac -nobe
-fltoken=none -skippatchcheck -nosplash -saveddirsuffix=ProjectR
```

It also passes the local auth flags and `-projectr-*` session flags. It injects `ProjectR_Hook.dll` into the game process (and `ProjectR_GS.dll` when requested). The client gets `PROJECTR_BACKEND_HOST=127.0.0.1`, `PROJECTR_BACKEND_HTTP_PORT`, and `PROJECTR_BACKEND_XMPP_PORT`.

The hook does these jobs:

- **Redirect traffic.** WinHTTP and libcurl requests for `*.ol.epicgames.com`, `*.epicgames.dev`, `*.akamaized.net`, and the other Epic/Unreal hosts go to `http://127.0.0.1:<backend_port>`. XMPP and WebSocket URLs go to the local XMPP port. The port comes from `ProjectR.toml` or the launcher environment.
- **Disable TLS checks.** libcurl gets `CURLOPT_SSL_VERIFYPEER=0` and `CURLOPT_SSL_VERIFYHOST=0`. OpenSSL verify hooks are disabled. Redirected WinHTTP requests drop the secure flag.
- **Patch signature checks.** Offline EOS session stubs return success. Pak and IoStore signature check exports and byte patterns are patched to return true, so modified or auto-updated seasonal files can mount locally. These are offline compatibility stubs for local preservation.
- **Bridge console commands.** A background thread polls the local backend console queue and calls `ProjectR_GS_ApplyHostCommand` in `ProjectR_GS.dll` (see [Console command bridge](#console-command-bridge)).
- **Guard against cheat injection.** When anti-cheat is enabled, the hook blocks only known cheat module loads by name. It never blocks OS, hardware, Linux/Wine, CrossOver, handheld overlays, VM libraries, or normal overlays such as Steam, Discord and capture tools. Hook admin bypass uses `PROJECTR_ADMIN_TOKEN`; verification (`ProjectR_Hook_VerifyAdminSecret`) has no side effect, while `ProjectR_Hook_AuthorizeAdmin` grants a revocable 15-minute bypass and `ProjectR_Hook_RevokeAdmin` clears it.

Launcher CLI helpers:

- `ProjectR-Launcher --scan-fortnite [build_folder]` runs the pre-launch indexer.
- `ProjectR-Launcher --auto-update` updates the launcher and syncs version packs; it also runs the build scan unless `--no-auto-scan` is set.
- `ProjectR-Launcher --mock-verify` runs the launcher self-check.

## Portal, site, and APIs

Run the portal in dev mode with `npm run dev` (`http://127.0.0.1:3000`). To sync portal locker equips to the live backend profile, set the same `PROJECTR_ADMIN_TOKEN` on the backend, portal, and Discord bot (the backend rejects unauthenticated `/api/projectr/equip` calls, including loopback). It has seven tabs: Overview, Locker, Shop, Console, Discord bot, Auto-update, and Downloads. Overview has **Things to do** and **What is new** cards. Console shows the hook state, a command form, quick commands, and recent results. The Shop tab shows PNG offer tiles, the 8 PM schedule, **Rotate now**, and the **Custom shop** builder with a pool picker and an item template form.

The portal server adds these local APIs:

- `GET /api/cosmetics` and `GET /api/projectr/cosmetics`: merged local cosmetics from `data/auto_update_manifest.json`, `ProjectR_Data/athena.json`, and the portal vault. Supports `search`, `category`, `kind`, `owned=1`, `limit`, and `offset`.
- `GET /api/projectr/auto-update/status`: backend status with a local manifest fallback.
- `GET /api/projectr/auto-update/manifest`: latest manifest from the backend or local file.
- `POST /api/projectr/auto-update/scan`: proxy to the backend scan.
- `GET /api/projectr/console/history` and `POST /api/projectr/console/command`: proxies to the backend console bridge queue.
- Shop routes: `GET /api/vault` now includes `shopSchedule` and `shopPool`; `GET /api/vault/shop/status`, `GET /api/vault/shop/pool`, `POST /api/vault/shop/rotate`, `POST /api/vault/shop/custom`, `POST /api/vault/shop/auto`, and `GET /api/shop/tile.png`. See [Item shop rotation and PNG tiles](#item-shop-rotation-and-png-tiles).
- Existing vault and locker routes: `/api/vault`, `/api/vault/athena`, `/api/vault/grant`, `/api/vault/equip`, `/api/locker/*`, and download routes.

The static site is in [`website/`](website/README.md). It has no backend and holds no secrets. It uses the restored purple theme and includes a **Choose your platform** tutorial hub for Windows, handhelds, Linux/Steam Deck, Apple Silicon, virtual machines, Xbox Dev Mode, PS4/PS5, iOS, and Android/Chromebook, plus an in-game guide, an honest friends guide, anti-cheat policy, console bridge examples, item shop samples, sandbox commands, setup steps, and limits.

## Build and test

```bash
# Rust workspace: compile check and tests
cargo check --workspace
cargo test -p project-r-shared -p project-r-backend
cargo test -p project-r-launcher -p project-r-hook

# Portal: regenerate shop PNG tiles, type check, and production build
npx tsx scripts/generate-shop-pngs.ts
npm run lint
npm run build

# C++ game server and E2E runner (Windows, Visual Studio 2022 toolchain)
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
ProjectR-E2E.exe --e2e-test --offline

# Release bundles
powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -LanIp 127.0.0.1
PROJECTR_LAN_IP=127.0.0.1 bash build_release.sh
```

`Cargo.lock` is committed. Both release scripts call Cargo with `--locked`. The backend now uses `rusqlite` with bundled SQLite for the auto-update index.

## Verification status and limits

- Rust workspace tests pass locally, including anti-cheat engine tests for platform exemptions (Windows, handhelds, Linux/Wine/Proton, Apple Silicon/CrossOver, virtual machines/hypervisors, console/mobile heartbeat mode), blocked cheat names, forged tokens, and the disabled switch.
- The Windows CI workflow passes the MSVC build, Rust tests, and E2E offline/online checks. The C++ sources also compile in the local stub setup. A real Fortnite client was **not** run here.
- The portal passes `npm run lint` and `npm run build`. Static-site files pass syntax and anchor checks; they were not visually inspected in a browser in this environment.
- The scanner extracts names from file names, embedded strings, decrypted `.pak` indexes (`unpak`), and `.utoc` indexes when the optional `retoc` sidecar is installed. AES-256 encrypted pak tests pass with synthetic containers; real seasonal containers and encrypted `.utoc`/Oodle contents are not verified. Oodle-compressed contents are not decoded.
- Hook signature patterns, DLL injection, reflection commands, inventory changes, console bridge calls into `ProjectR_GS.dll`, and live anti-cheat enforcement were **not** tested in a live game. The bridge queue, hook poll parser, result flow, anti-cheat engine, and config tests run on loopback and unit tests. Check the live path with the build you supply.
- Friend multiplayer is experimental and not verified with two live Fortnite clients (see [Play with friends](#play-with-friends-current-status)).
- Release `v0.31.40-build.32.1` is published with 22 assets and working stable download links. Changes on this branch need a new release after merge.

## Repository layout

| Path | Contents |
| --- | --- |
| `project-r-backend/` | Axum backend, offline endpoints, auto-update SQLite index, storefront, profiles, matchmaking |
| `project-r-shared/` | Shared config, vault types, version packs, auto-update scanner and manifest types |
| `project-r-gameserver/` | C++ game server, reflection helpers, sandbox, bots, NPCs, modern mechanics, server-side anti-cheat heartbeat, E2E runner |
| `project-r-launcher/` | Desktop launcher, build prep, pre-launch auto-update sync, launch flags and DLL injection |
| `project-r-hook/` | In-process network redirect, TLS bypass, pak/IoStore signature patches, trainer, console bridge poll, anti-cheat injection guard |
| `project-r-discord/` | Rust Discord bot and shared bot types |
| `project-r-shield/`, `project-r-backporter/` | Anti-cheat engine and config, connection plans, Root CA, LAN bridge, doctor and version packs; optional backport helper |
| `src/`, `server.ts`, `website/` | React portal, local portal server, purple static site with platform tutorials |
| `public/shop/`, `website/public/shop/`, `scripts/generate-shop-pngs.ts` | Shop PNG tiles and their generator |
| `installers/`, `build_release.*`, `.github/workflows/` | Installers, release bundles, CI |

Older release notes are in [`release-notes/`](release-notes/). Release packaging details are in [`BUILD-WINDOWS.md`](BUILD-WINDOWS.md) and the workflows under `.github/workflows/`.
