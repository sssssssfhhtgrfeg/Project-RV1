# Project R — Holiday Update (Download and Play)

## 🎄 What's new in this holiday release

- **12.41 Multiplayer teaser** — target window **Late January 2027** on the [Christmas-themed site](https://project-r-b6qqdc.freebuff.site), built with [FortForge](https://fortforge.co.uk). Live two-player play is not verified yet.
- **Account system** — launcher register/login and per-login OAuth mapping so two local/LAN clients can keep separate profiles and vaults.
- **Era-aware locker gating** — `config/eras.toml`; legacy builds such as v12.41 never receive Kicks, Jam Tracks, Instruments, or Vehicle cosmetics; Kicks start at v32.10; modern builds through v44.10+ stay open-ended.
- **Hardware auto-tuning** — new CPU/NUMA, GPU/VRAM, RAM, and storage probe (`ProjectR-Launcher.exe --hardware-report`, `GET /api/system/hardware`) picks low/standard/high/workstation profiles.
- **Real shop artwork** — all 24 shop tiles rebuilt from real fetched Fortnite cosmetic images.
- **Discord `/news`** — previews or posts the holiday / 12.41 teaser to your news channel.
- **MSVC + .NET + DirectX packaging** — Windows CI builds Release|x64 with MSVC, publishes the Backport Studio helper self-contained, ships `Install-ProjectR-Prereqs.ps1`, and CI no longer builds duplicate bundles on Linux/macOS.
- **Docs** — slim visual README, zero-to-MSVC tutorial in `BUILD-WINDOWS.md`, and the new [Live Era Test Checklist](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/docs/LIVE-ERA-TEST-CHECKLIST.md).
- **Cloud gaming PCs** — Shadow PC, Stim.io, AirGPU, Paperspace, and other Windows cloud VMs use the VM preset. Cloud aliases (`cloud_pc`, `shadow`, `stim`, `stim.io`, `airgpu`, `paperspace`) map to `virtual_machine`. Guide: [packaging/cloud/CLOUD-GAMING-PCS.md](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/packaging/cloud/CLOUD-GAMING-PCS.md).
- **All released cosmetics and styles** — the portal catalog now merges the full Fortnite-API `/v2/cosmetics` dataset with Fortnite.GG `/api/items.json` and `/api/bundles.json`: 20,835 indexed items, 20,259 released (576 unreleased), including Outfits, Back Blings, Pickaxes, Gliders, Emotes, Wraps, Kicks, Instruments, Jam Tracks, Vehicles and Extras. Styles include 4,394 Fortnite-API variant entries plus 2,573 LEGO and 1,748 Fall Guys channels; 19,986 items have Fortnite.GG sprite fallbacks.
- **Admin auth + progression split** — admin, diagnostics, telemetry and partner routes require `PROJECTR_ADMIN_API_KEY` or an admin JWT from `POST /api/admin/session`; offline overrides and online profiles are separate redb stores; online rewards require the HMAC-SHA256 signed `POST /api/projectr/match/reward`.
- **FortForge launcher tab + 1v1 creator** — search the public FortForge catalog across all platforms, receive 12-digit `XXXX-XXXX-XXXX` creative 1v1 codes in the portal, claim Winterfest Cabin presents, join tournaments, and send gifts via `GiftCatalogEntry`.
- **Released sprite pack** — `ProjectR-Released-Sprites.zip` contains 16,717 released cosmetic PNGs and `released-sprites.json`. Windows and Linux installers copy the sprites into the local cache on install; the portal Sync button can fetch missing sprites later.
- **Site security** — the offline and multiplayer sites send CSP, HSTS, no-referrer, frame-deny, COOP/CORP, and permissions headers, allow only GET/HEAD, block common scanner paths, and serve `/.well-known/security.txt`.
- **Separate Multiplayer edition (progression only)** — own Windows installer and `multiplayer_data/` folder, own Linux server installer (`projectr-multiplayer` service), own ports (portal 3100, backend 3651, XMPP 3652, admin 3653, UDP 7778), and separate site: [project-r-multiplayer-42pxnu.freebuff.site](https://project-r-multiplayer-42pxnu.freebuff.site). Unlock All is rejected by the portal and the Rust backend, and Discord `/locker` forces progression in this edition. Nothing syncs with offline Project R. Separate Windows and Linux bundles are built for each release. Live two-client play is not verified yet.

## Easy Windows install

1. Download **ProjectR-Windows-PC-Handheld.zip** below.
2. Extract the zip to a folder you can write to.
3. Run `Install-ProjectR-Prereqs.ps1` once (VC++ / DirectX / .NET), then double-click **Install-ProjectR.bat** (or **Launch-ProjectR.bat** to run in place).
4. Open **ProjectR-Launcher.exe**. Select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, then click **Play Offline Session**.

## Direct downloads

- [Windows bundle (zip)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- [Windows setup exe](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Setup-Windows-x64.exe)
- [Linux / Steam Deck bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz)
- [macOS Apple Silicon bundle (M1–M6+)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip)
- [macOS Intel bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-Intel.zip)
- [Install-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat)
- [Launch-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Launch-ProjectR.bat)
- [ProjectR.toml](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR.toml)
- [WINDOWS-NOTES.md](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/WINDOWS-NOTES.md)
- [Install-ProjectR-Prereqs.ps1](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Prereqs.ps1)
- [Multiplayer Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Multiplayer-Windows.zip) — progression mode only, separate data and ports
- [Multiplayer Linux server](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Multiplayer-Linux-Server.tar.gz) — `setup-multiplayer-server.sh`, `projectr-multiplayer` service
- [Released sprite pack](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Released-Sprites.zip) — 16,717 released cosmetic sprites (previous pack; rebuild with `node scripts/build-sprite-pack.mjs` for the new 20,259-item catalog)
- [Multiplayer site](https://project-r-multiplayer-42pxnu.freebuff.site) — setup tutorials, host guide, downloads, and limits
- [All releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

### Optional Root CA for the LAN HTTPS bridge

Local loopback play on a normal Windows PC does not need a certificate. Use these only for the LAN HTTPS bridge, a console or phone through this PC, or browser trust:

- [Install-ProjectR-Cert.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Cert.bat)
- [install-root-ca.ps1](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/install-root-ca.ps1)

Double-click `Install-ProjectR-Cert.bat`. It installs the certificate for the current Windows user with **no Administrator prompt**. Keep `ProjectR_RootCA.key` private on the host PC.

## Platform guides

Every platform tutorial is in the [website platform hub](https://project-r-b6qqdc.freebuff.site/#platforms) and the [README](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md):

- **Windows PC / laptop** — extract the zip, run `Install-ProjectR.bat` (it also installs the released sprite pack), then Play Offline Session in the launcher.
- **Cloud gaming PC** (Shadow PC, Stim.io, AirGPU, Paperspace, other Windows cloud VMs) — use the same Windows zip inside the cloud PC, pick Virtual Machine, and keep the backend on loopback. Back up `portal_vault.json`, `athena.json`, and `cache/cosmetics` before a provider reset.
- **Windows handheld** (ROG Ally, Legion Go, MSI Claw) — same zip; choose Windows Handheld for the 30 Hz tier.
- **Linux / Steam Deck** — extract the `.tar.gz`, run `./install-projectr.sh`, then launch through Proton/Wine.
- **Mac (Intel and Apple Silicon M1–M6+)** — extract the zip for your Mac (`ProjectR-Mac-AppleSilicon.zip` or `ProjectR-Mac-Intel.zip`), run `./Install-ProjectR.command`, patch the bottle, then `./launch-crossover.sh`.
- **Virtual machine** — give the VM 3D acceleration and 4 GB RAM, choose Virtual Machine, and use a bridged/host-only private adapter.
- **Xbox Dev Mode, PS4/PS5, iOS, Android/Chromebook** — use the console/mobile bundle on the private LAN bridge and follow its guide.

**Play with friends:** solo offline play works now. Real two-player Fortnite sessions are experimental and not verified yet. See the README friends section for the private-LAN setup, ports, and limits.

## Notes

- **Anti-cheat is enabled by default for every platform and hardware**, including Linux/Steam Deck, macOS (Intel and Apple Silicon), virtual machines, consoles, and mobile. It checks injected cheat modules, impossible movement/fire-rate/packet/inventory changes, forged session tokens, and bans. It **never blocks** an OS, hardware, platform, handheld overlay, Wine/Proton, CrossOver/GPTK, jailbreak, or VM/hypervisor. Configure it in `ProjectR.toml` `[anticheat]` and `projectr_anticheat.toml`; disable with `enabled = false` or `PROJECTR_ANTICHEAT_ENABLED=0`. Live in-game enforcement is not tested yet.
- No game files, keys, or proprietary assets are included. Supply your own legally obtained build.
- The backend and portal bind to `127.0.0.1` by default. Keep the LAN bridge on a private network.
- Setup help: [README](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md) and [Windows build guide](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/BUILD-WINDOWS.md).
