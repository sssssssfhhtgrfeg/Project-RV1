<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0f6b43,50:d9a326,100:b91c1c&height=190&section=header&text=Project%20R&fontSize=72&fontColor=fff7dd&animation=fadeIn&fontAlignY=38&desc=Offline%20Fortnite%20preservation%20%E2%80%A2%20OT1%20%E2%86%92%20v44.10%2B&descAlignY=60&descSize=17" alt="Project R" />

[![Typing SVG](https://readme-typing-svg.demolab.com?font=JetBrains+Mono&weight=700&size=22&duration=2600&pause=900&color=F6C453&center=true&vCenter=true&width=760&lines=Run+old+Fortnite+builds+offline.;Locker+studio.+Item+shop.+Sandbox+commands.;OT1+to+v44.10%2C+era-aware+lockers.;12.41+Multiplayer+%E2%80%94+Late+January+2027.)](https://project-r-b6qqdc.freebuff.site)

[![Site](https://img.shields.io/badge/Site-Project%20R%20Holiday-0f6b43?style=for-the-badge&logo=googlechrome&logoColor=white)](https://project-r-b6qqdc.freebuff.site)
[![Releases](https://img.shields.io/badge/Releases-Download-d9a326?style=for-the-badge&logo=github&logoColor=white)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.gg/EU5dTS8aTf)
[![FortForge](https://img.shields.io/badge/Built%20with-FortForge-b91c1c?style=for-the-badge&logo=forgejo&logoColor=white)](https://fortforge.co.uk)

![Windows](https://img.shields.io/badge/Windows-Visual%20Studio%20MSVC-0078D6?style=for-the-badge&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-Steam%20Deck%20%2F%20Proton-FCC624?style=for-the-badge&logo=linux&logoColor=black)
![macOS](https://img.shields.io/badge/macOS-Intel%20%2B%20Apple%20Silicon%20M1--M6%2B-000000?style=for-the-badge&logo=apple&logoColor=white)
![Vibes](https://img.shields.io/badge/vibes-festive%20%26%20immaculate-34d399?style=for-the-badge&logo=christmas%20tree&logoColor=white)

</div>

> **Fan-made, non-commercial, educational preservation project.** Not affiliated with or endorsed by Epic Games or any console vendor. No game files, keys, binaries, or proprietary assets are hosted here — bring your own legally obtained build. No live-service attacks or live anti-cheat bypass. See [DISCLAIMER.md](DISCLAIMER.md).

## ⚠️ Read this first — current readiness

**Project R is not yet 100% ready for a friend to test both editions as a live co-op game.**

- **Alpha/beta online multiplayer is available to test now:** use the separate Multiplayer edition and its local/LAN server. Treat it as an early test build; a live two-client match is still not verified in this environment.

- **Ready to try now:** a solo offline session and the local backend APIs. The Rust workspace builds and tests pass locally, including the archive tests. CI runs the Linux tests, the Windows cross-compile, and the Windows bundle + E2E check. The macOS matrix (`macos-14` Apple Silicon and `macos-13` Intel) caches Rust builds per target with `Swatinem/rust-cache` and runs the cross-platform workspace tests as non-blocking jobs with a 25-minute timeout.
- **Not verified on a real Fortnite client here:** launching a real build, DLL injection, runtime reflection, XMPP lobby refresh, equipped cosmetics rendering in the lobby or in game, cosmetic or banner icons in the friends view, and two-client friend play.
- **Not tested on real hardware here:** a Windows install, a Linux/Steam Deck install, a Mac install, a cloud PC run, a console or mobile LAN bridge, or a real Linux systemd multiplayer server.
- **Multiplayer edition:** installers, separate data, separate ports, progression-only rules, and local APIs are implemented. A live two-client match is not verified. The 12.41 multiplayer date (**Late January 2027**) is a roadmap target, not a promise.
- Use the [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) to record results from OT1 through v44.10+ before calling a build live-ready.

## 🎄 Holiday update — what's new

- **Safe archive pipeline** — bounded `.pak` readers (wire v1–v12), `.utoc/.ucas` IoStore readers (TOC v1–v10), Zen/FName header parsing, and pure-Rust Oodle decoding with optional native Oodle acceleration. Zlib, Gzip and LZ4 are also supported. Stripped UE4.25+ and UE5 `.pak` indexes (v10/v11+) are resolved through their 64-bit `PathHashIndex`: FNV-1a-64 path hashing (v10 legacy constant swap, v11+ fixed) over normalized UTF-16LE mount-relative paths, plus UE CityHash64 `HashString` helpers for IoStore chunk IDs. A deterministic candidate dictionary is seeded from known cosmetic/content prefixes, `config/eras.toml`, JSON asset manifests and sibling `.utoc/.ucas` containers; unresolved hashes are counted in `unmapped_hashed_entries`. Corrupt entries or blocks are skipped with a warning. Tests build legacy v8/v9, stripped v11 and paired IoStore archives; `project-r-shared/tests/pak_path_hash_tests.rs` also scans real archives when `PROJECT_R_REAL_PAKS_DIR` points at them. Real encrypted Fortnite archives are not verified here.
- **Accounts and per-player profiles** — register or log in from the launcher to keep separate accounts and vaults. Registration accepts a custom display name, and the same clean name is used in offline and online multiplayer. A logged-in launch now passes that account ID as `-AUTH_LOGIN`, so two launchers can use two accounts on one backend. With no login, requests with no login identifier still use `ProjectR_OfflineUser`; the launcher's legacy default login maps there too.
- **12.41 Multiplayer teaser** on the [Christmas-themed site](https://project-r-b6qqdc.freebuff.site) — target window **Late January 2027**, built with [FortForge](https://fortforge.co.uk). Not live-tested yet; treat it as a roadmap date.
- **Era-aware locker** — builds from OT1 to v44.10 only get cosmetics that fit their era. Kicks start at v32.10, Sparks and vehicle cosmetics start at v28.00, and v44.10+ stays open-ended.
- **Universal hardware auto-tuning** — detects CPU, GPU, RAM, and storage, then picks a low, standard, high, or workstation profile. Try `ProjectR-Launcher.exe --hardware-report`.
- **Real shop art** — all 24 shop tiles use real fetched Fortnite cosmetic artwork, with a daily 8:00 PM rotation and custom shops.
- **Browser Locker Studio** — on the [site](https://project-r-b6qqdc.freebuff.site/#locker-studio), pick an outfit, back bling, pickaxe, glider, emote, wrap, kicks, and vehicle. Choose a style finish, set your pass level and wins, save presets in your browser, and share a code with friends. No game launch or backend needed.
- **Full cosmetic catalog, styles, and sprites** — 20,835 indexed items (20,259 released, 576 unreleased) across Outfits, Back Blings, Pickaxes, Gliders, Emotes, Wraps, Kicks, Instruments, Jam Tracks, Vehicles, and Extras. `ProjectR-Released-Sprites.zip` ships 16,717 released cosmetic sprites, and the portal Sync button can fetch missing ones later.
- **Seasonal special packs and New Year site** — free First-Time Join Pack for new accounts (three classic cosmetics and 1,000 V-Bucks), the Christmas/Winterfest Pack (Dec 1–30 UTC, 600 V-Bucks back), and the New Year's Pack (Dec 28–Jan 7 UTC, 1,500 V-Bucks back). Packs appear in Special Offers. The site switches to the New Year theme on January 1, 2027 UTC.
- **Creative 1v1 creator, Winterfest Cabin, tournaments, and gifts** — create and share 12-digit `XXXX-XXXX-XXXX` creative island codes, claim 14 Winterfest Cabin presents, join four tournaments with leaderboards, and send gifts from the item shop catalog.
- **Discord bot** — 28 slash commands, including `/link`, `/profile`, `/pack`, `/devname` (sets your custom display name), `/news`, `/play`, and `/platform`.
- **Cloud gaming PCs** — Shadow PC, Stim.io, AirGPU, Paperspace, and other Windows cloud VMs use the VM preset. Guide: [packaging/cloud/CLOUD-GAMING-PCS.md](packaging/cloud/CLOUD-GAMING-PCS.md). Not live-tested on a cloud subscription.
- **Separate Multiplayer edition (progression only)** — own Windows installer, own Linux server installer, own data folder, own ports, and [own site](https://project-r-multiplayer-42pxnu.freebuff.site). Unlock All is disabled and old unlock-all saves convert to fresh progression saves. Offline files and saves never sync with it. See [packaging/multiplayer/MULTIPLAYER.md](packaging/multiplayer/MULTIPLAYER.md). Live two-client play is not tested yet.

## 🚀 How setup-to-play works now

### Offline session (single player)

1. **Install the bundle.** Windows: extract `ProjectR-Windows-PC-Handheld.zip`, run `Install-ProjectR-Prereqs.ps1` if needed, then `Install-ProjectR.bat` (or run in place with `Launch-ProjectR.bat`). Linux/macOS bundles have their own install scripts and launch scripts.
2. **Choose your build.** Open the launcher, pick your legally obtained Fortnite build folder, auto-detect the version (OT1 through v44.10), pick a target device, and pick a playlist.
3. **Prepare & Clone Client.** For Win64 builds, the launcher copies `FortniteClient-Win64-Shipping.exe` to `ProjectRClient-Win64-Shipping.exe` in the same `FortniteGame/Binaries/Win64` folder if the clone does not exist yet. It also writes a generated `GameUserSettings.ini` for the selected device. For Apple Silicon native Mac builds, it detects the existing Mac client instead of cloning a Win64 exe. LAN-bridge targets (consoles, mobile) get a config bundle instead. Use **Export Device Config** for those.
4. **Scan (automatic before each launch).** The launcher calls the backend scan endpoint, or runs `ProjectR-Backend --scan-auto-update` if the backend is not up yet. The scan indexes `.pak` / `.utoc` / `.ucas` files, AES keys, and seasonal assets, then writes the manifest and SQLite index.
5. **Play Offline Session.** The launcher starts the backend if it is not already answering, runs the pre-launch scan, starts `ProjectR-Bot` if Discord is enabled and the bot binary is present, and starts the client with offline flags (`-AUTH_LOGIN=...`, `-noeac`, `-epicportal`, `-skippatchcheck`, `-saveddirsuffix=ProjectR`, playlist, bot count, tick rate, version). On Windows it injects `ProjectR_Hook.dll` and, when enabled, `ProjectR_GS.dll`. Other hosts skip DLL injection. LAN-bridge targets start the backend/bot and do not start a local client; launch the game on the device.
6. **Use the tools.** The launcher has Account, Play, Console, Locker, ShopAI, Backport, Shield, and FortForge areas. Local APIs listen on loopback by default. The optional Node portal is at `http://127.0.0.1:3000` when you run it; the built-in backend admin page is at `http://127.0.0.1:3553/admin`.

### What launch reads and writes (where saves go)

| Item | Location | Notes |
| --- | --- | --- |
| Client clone | `<build>/FortniteGame/Binaries/Win64/ProjectRClient-Win64-Shipping.exe` | Only new file written into the Fortnite build folder by Prepare & Clone. Reused if already present. |
| Generated settings | `%LOCALAPPDATA%\FortniteGame\Saved_ProjectR_<version>\Config\WindowsClient\GameUserSettings.ini` | Fallback `./FortniteGame/...` when `LOCALAPPDATA` is unset. Not inside the build folder. |
| Game saves and caches | Isolated Project R save profile under `%LOCALAPPDATA%\FortniteGame\` | Launched with `-saveddirsuffix=ProjectR`; on Windows the hook redirects `FortniteGame\Saved` paths to `Saved_ProjectR_<version>`. Your build's normal `Saved` folder is not used. |
| Accounts, profiles, social data | `<working folder>/ProjectR_Data/project_r.sqlite` (SQLite WAL) | Backend state. An old `projectr_vault.redb` is imported once and renamed `.migrated`. Nothing is saved into the Fortnite build folder. |
| Auto-update manifest and index | `data/auto_update_manifest.json` and `data/auto_update_index.sqlite` by default, mirrored to `ProjectR_Data/auto_update_manifest.json` and `auto_update_index.sqlite` | Override with `PROJECTR_AUTO_UPDATE_MANIFEST` / `PROJECTR_AUTO_UPDATE_SQLITE`. Pak, utoc, and ucas files are read only and never changed. |
| Device bridge configs | `ProjectR_Data/Devices/<device>/` | `DefaultEngine.ini`, `GameUserSettings.ini`, and platform guides from Export Device Config. |

**Short answer:** launching does **not** save your account or profiles into the Fortnite build files. Prepare & Clone adds the cloned `ProjectRClient-Win64-Shipping.exe` inside the build folder; generated settings, game saves, backend data, and scan results live outside it.

## 🧭 Offline vs multiplayer boot-up

| Step | Offline edition | Multiplayer edition |
| --- | --- | --- |
| Install | Windows zip, Linux tar, or Mac zip | Separate `ProjectR-Multiplayer-Windows.zip` or `ProjectR-Multiplayer-Linux-Server.tar.gz` |
| Data folder | `ProjectR_Data/` | `multiplayer_data/` (or `/opt/projectr-multiplayer/multiplayer_data` on Linux server) |
| Ports | Portal 3000, HTTP 3551, XMPP 3552, admin 3553, game UDP 7777 | Portal 3100, HTTP 3651, XMPP 3652, admin 3653, game UDP 7778, orchestrator UDP base 7780 |
| Mode | Unlock All or progression; offline overrides allowed | Progression only; Unlock All is rejected; old Unlock All saves convert to progression |
| Start | Launcher **Play Offline Session** | Windows: `Launch-ProjectR-Multiplayer.bat`. Linux: `setup-multiplayer-server.sh` installs a systemd service |
| Friends | Experimental local/LAN bridge on a private network or Tailscale | Private server on LAN or Tailscale; separate accounts per player |
| Sync | Nothing syncs between editions | Nothing syncs between editions |

- Both editions can run on one PC because their folders, configs, and ports are separate.
- Offline connected friends and multiplayer friend sessions are **not live-verified**. For a private test, put host and clients on the same LAN or Tailscale network, never on public ports. Each player must register and log in their own launcher account. Without a login, clients share the default offline account.
- The C++ LAN UDP relay shares party teams for connected relay players. It is not a substitute for Fortnite replication. Read [packaging/multiplayer/MULTIPLAYER.md](packaging/multiplayer/MULTIPLAYER.md).

## 🎭 Cosmetics, friends, and display names — what is actually true now

- **Locker/profile side (implemented):** equipping an outfit or other item updates the Athena profile's `favorite_*` stats, the legacy `CosmeticLocker` item, and the active Locker V4 loadout, then queues an XMPP `com.epicgames.mcp.profile_updated` refresh. Unlock All starts with a full cosmetic catalog; progression starts with the default outfit and 0 V-Bucks. The default banner fields are `StandardBanner1` / `DefaultColor1`.
- **Lobby and in-game display (not verified):** no live Fortnite client was run here. Do not promise that equipping an item visibly changes your lobby, your in-game character, or what another player sees until the live checklist passes.
- **Friends view (not implemented for cosmetic icons):** the friends API returns `accountId`, `displayName`, alias, favorite flag, online flag, presence (`status`, `playlistId`, `partyId`, `region`), and `lastSeen`. It has no equipped-cosmetic icon or custom banner-icon field. Treat cosmetic icons in the friends list as unverified and not supported by the current API.
- **Display names (custom names for both editions):** every account chooses a custom name of **3–32 ASCII characters**: letters, digits, spaces, `_`, `-`, `.`. Brackets and `[EPIC]` tags are rejected for all accounts, including dev and bot-owner accounts (HTTP 403). Legacy stored tags such as `[EPIC] carmiela` are cleaned to `carmiela` when read or updated. Local registration, the launcher **Update Display Name** button, the backend `POST /api/projectr/accounts/display-name` route, and Discord `/devname` all enforce the same rule. The same custom name is stored per account for offline and online multiplayer (separate databases). Whether every live client surface (lobby, scoreboard, friends list) shows the stored name correctly is unverified.

## 🚀 Pick your platform

| Platform | Bundle / path | Notes |
| --- | --- | --- |
| 🪟 **Windows PC, laptop, gaming desktop** | `ProjectR-Windows-PC-Handheld.zip` | Full bundle with launcher, backend, hook, game server, configs, and install scripts. Run `Install-ProjectR-Prereqs.ps1`, then `Install-ProjectR.bat` / `Launch-ProjectR.bat`. |
| 🎮 **Handheld PCs** | Same Windows zip | ROG Ally, Legion Go, MSI Claw, Steam Deck Windows. |
| 🐧 **Linux / Steam Deck (Proton/Wine)** | `ProjectR-Linux-SteamDeck.tar.gz` | Run `install-projectr.sh` or `./launch-steamdeck.sh`; start the Win64 client through Proton/Wine with the documented `WINEDLLOVERRIDES` launch options. |
| 🍎 **Mac — Apple Silicon (M1–M6+)** | `ProjectR-Mac-AppleSilicon.zip` | CrossOver / GPTK / Rosetta 2, or native Mac build up to v13.40; native backend and launcher included when built on macOS. |
| 🍎 **Mac — Intel** | `ProjectR-Mac-Intel.zip` | CrossOver / Wine; native backend and launcher included when built on macOS. |
| ☁️ **Cloud gaming PCs** | Windows zip inside Shadow PC, Stim.io, AirGPU, Paperspace, or another Windows cloud VM | Uses the VM preset. Keep data on the cloud PC and back up before a session reset. Guide: [packaging/cloud/CLOUD-GAMING-PCS.md](packaging/cloud/CLOUD-GAMING-PCS.md). Not live-tested. |
| 🧊 **Virtual machines** | Windows zip in guest, or host backend + guest client | Anti-cheat never blocks VMs or hypervisors. |
| 🌐 **Multiplayer edition (separate)** | `ProjectR-Multiplayer-Windows.zip` / `ProjectR-Multiplayer-Linux-Server.tar.gz` | Progression mode only. Own installer, server, data folder, ports, and [site](https://project-r-multiplayer-42pxnu.freebuff.site). Nothing syncs with offline. |
| 🕹️ **Xbox Dev Mode** | `ProjectR-Xbox-DevMode.zip` | LAN bridge config and scripts only; no native DLL injection claimed. |
| 🎮 **PlayStation 4 / 5 (jailbroken)** | `ProjectR-PS4-PS5-JB.zip` | LAN bridge config and platform guides; separate payload architecture, not Windows DLLs. |
| 🎮 **Nintendo Switch (homebrew)** | Setup guide and bridge config | LAN bridge scripts and guide only; no native injection claimed. |
| 📱 **iPhone / iPad** | `ProjectR-iOS-iPhone-iPad.zip` | LAN bridge, config package, and IPA patch helper; you supply a decrypted IPA and signing. |
| 🤖 **Android / Chromebook** | `ProjectR-Android-APK.zip` | APK patch helper and LAN bridge config; no signed APK included. |

⚡ **Windows fastest path:** extract the zip → run `Install-ProjectR-Prereqs.ps1` (VC++ / DirectX / .NET) → `Install-ProjectR.bat` → open `ProjectR-Launcher.exe` → pick your build folder → **Prepare & Clone Client** → **Play Offline Session**. For console, phone, and Mac/Linux through-proton setups, use **Export Device Config** and follow the guide in `ProjectR_Data/Devices/<device>/` and `packaging/`. Step-by-step guides for every platform live on the [site](https://project-r-b6qqdc.freebuff.site/#platforms) and in `packaging/`.

## ✨ What you can do

| Area | What works today | Honest limit |
| --- | --- | --- |
| 🔐 Accounts | Separate local accounts and profiles stored in SQLite WAL; custom display names without brackets or `[EPIC]` tags; launcher login passes `-AUTH_LOGIN`; offline and online profiles kept apart | Real Discord network login, live XMPP profile refresh, and live two-client party flow not verified here |
| 📦 Archive scan | Safe `.pak` v1–v12 and `.utoc/.ucas` TOC v1–v10 readers, Zen/FName headers, v10+/v11+ stripped `PathHashIndex` candidate lookup (FNV-1a-64 + CityHash64 helpers), sibling `.utoc/.ucas` seeding, Oodle/Zlib/Gzip/LZ4 block decoding, corrupt-entry skip with warning, `unmapped_hashed_entries` scan metric | Synthetic legacy v8/v9, stripped v11, full-directory v11 and paired IoStore tests pass; real archive hook runs when `PROJECT_R_REAL_PAKS_DIR` is set; real encrypted Fortnite archives not verified; encrypted `.utoc` names still need the optional `retoc` sidecar |
| 🧥 Locker | Grant, revoke, and equip outfits, back blings, pickaxes, gliders, emotes, wraps, kicks, vehicles, and instruments; style changes; era filtering; browser Locker Studio on the site | Backported cosmetics need matching cooked game files; live lobby/in-game rendering not verified |
| 🛒 Shop | Daily 8 PM rotation, custom shops, real Fortnite artwork, V-Bucks purchases in your vault | Art comes from public Fortnite databases; refresh with the helper script |
| 🎮 Game server sandbox | Bots, bosses, NPCs, vehicles, weapons, god mode, gravity, time scale, storm skip, and runtime helpers | Runtime hooks are **not** verified inside a live Fortnite binary |
| 🪝 Hook | Sends game traffic to your local backend, isolates saves and mutexes, and collects console commands | Live injection and pattern matching untested here |
| 💻 Hardware | Detects CPU, GPU, RAM, and storage, picks safe performance budgets, prints a hardware report | Test on your machine |
| 🖥️ Portal and site | Local control panel plus a holiday site with platform guides, Locker Studio, and Fortnite art | Node portal is optional; the launcher and built-in `/admin` page cover local use |
| 🧱 FortForge | Launcher tab searches the public FortForge catalog, sets the target version, and imports partner metadata when keys are set | Partner imports need your own FortForge partner key and are not tested here |
| 🛡️ Shield | Signal-only anti-cheat for every OS, hardware, VM, console, and mobile heartbeat | Never blocks platform or hardware; live enforcement not tested |
| 🤖 Discord bot | 28 slash commands including `/link`, `/profile`, `/pack`, `/news`, and `/platform` | Needs a bot token; real gateway login not tested here |

## 🍎 Mac notes (Intel and Apple Silicon M1–M6+)

Both Mac bundles include `Install-ProjectR.command`, `launch-crossover.sh`, `patch-crossover-bottle.sh`, and the full macOS notes. Use **ProjectR-Mac-AppleSilicon.zip** on M1–M6+ Macs (CrossOver, GPTK, or Rosetta 2) and **ProjectR-Mac-Intel.zip** on Intel Macs (CrossOver or Wine). Native Mac backend and launcher builds are included when the zip is built on macOS. For a Win64 build, prepare the bottle, start the backend, and run `./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/ProjectRClient-Win64-Shipping.exe"` (Prepare & Clone creates that clone first). For a native Mac build up to v13.40, the launcher starts the Mac binary directly. Full details: [packaging/mac/CROSSOVER-NOTES.md](packaging/mac/CROSSOVER-NOTES.md).

## 🧪 Honest limits

- Real Fortnite client behavior, DLL injection, live runtime reflection, XMPP lobby refresh, equipped-cosmetic rendering, and two-player sessions were **not** run in this environment. Test them with the build you supply.
- The archive pipeline passes fixture and synthetic tests, but real encrypted Fortnite `.pak` / `.utoc` / `.ucas` files were not decoded here. Real scanning and AES decryption depend on your build and its key files. Encrypted `.utoc` names still need the optional trusted `retoc` sidecar (absolute `PROJECTR_RETOC` path or next to the backend); `retoc` keys on argv stay off until `PROJECTR_RETOC_ALLOW_ARGV_KEY=1`, and scans run no-key only with a 90 second default budget.
- The macOS CI jobs (`macos-14` `aarch64-apple-darwin`, `macos-13` `x86_64-apple-darwin`) use per-target Rust caching, a 25-minute timeout and `continue-on-error: true`; they were not executed in this environment. The real archive hook scans only files present in `PROJECT_R_REAL_PAKS_DIR` (CI can download an optional `PROJECT_R_TEST_PAK_URL` fixture into `$RUNNER_TEMP/real_paks`); it skips with a log message when the variable is unset.
- Display names use 3–32 safe ASCII characters; brackets and `[EPIC]` tags are rejected for every account, and legacy tags are removed. Custom names are stored in the backend and sent to the game server roster, OAuth responses, and XMPP profile refresh messages. Live client name display on every surface is still unverified.
- Friends API data does not include cosmetic icons or a custom banner icon. Cosmetic icons in the friends list are not implemented.
- A real Windows install, Linux/Steam Deck install, Mac install, console/mobile bridge, cloud PC run, Linux systemd server install, and live two-client multiplayer match were **not** tested here.
- Use the [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) to record results from OT1 through v44.10+ before calling a build live-ready.

## 📚 Guides and links

- [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) · [Windows Notes](packaging/windows/WINDOWS-NOTES.md) · [Linux/Steam Deck Notes](packaging/linux/STEAM-DECK-NOTES.md) · [Mac/CrossOver Notes](packaging/mac/CROSSOVER-NOTES.md) · [VM Install](packaging/vm/INSTALL-VM.md) · [Cloud Gaming PCs](packaging/cloud/CLOUD-GAMING-PCS.md) · [Multiplayer Edition](packaging/multiplayer/MULTIPLAYER.md) · [Launcher Notes](project-r-launcher/README-launcher.md)
- [Website](https://project-r-b6qqdc.freebuff.site) · [Multiplayer site](https://project-r-multiplayer-42pxnu.freebuff.site) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases) · [Discord](https://discord.gg/EU5dTS8aTf) · [FortForge](https://fortforge.co.uk)

<div align="center">

**🎁 Happy holidays from Project R & [FortForge](https://fortforge.co.uk) — 12.41 Multiplayer, Late January 2027.**

</div>
