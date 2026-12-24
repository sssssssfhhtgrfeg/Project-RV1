# Project R (RV1) ⚡🎮

> **Your builds. Your hardware. Your lobby.**
> A fan-made, non-commercial preservation project for running old Fortnite builds on your own machine.

[![Version](https://img.shields.io/badge/version-v1.2.0-7c3aed?style=for-the-badge&logo=github)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/sssssssfhhtgrfeg/Project-RV1/ci.yml?branch=main&label=CI&style=for-the-badge)](https://github.com/sssssssfhhtgrfeg/Project-RV1/actions/workflows/ci.yml)
[![Windows C++ CI](https://img.shields.io/github/actions/workflow/status/sssssssfhhtgrfeg/Project-RV1/windows-cpp.yml?branch=main&label=Windows%20C%2B%2B&style=for-the-badge)](https://github.com/sssssssfhhtgrfeg/Project-RV1/actions/workflows/windows-cpp.yml)
[![Windows Bundle](https://img.shields.io/github/actions/workflow/status/sssssssfhhtgrfeg/Project-RV1/windows-build.yml?branch=main&label=Windows%20Bundle&style=for-the-badge)](https://github.com/sssssssfhhtgrfeg/Project-RV1/actions/workflows/windows-build.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-22c55e?style=for-the-badge)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-orange?style=for-the-badge&logo=rust)](Cargo.toml)
[![C++](https://img.shields.io/badge/C%2B%2B-20-00599c?style=for-the-badge&logo=cplusplus)](project-r-gameserver/CMakeLists.txt)

**Bring your own legally obtained game files.** No game files, keys, binaries, or proprietary assets are included or hosted here.

**Found a bug or need more?** Open a [GitHub issue](https://github.com/sssssssfhhtgrfeg/Project-RV1/issues) or join the [Project R Discord](https://discord.gg/EU5dTS8aTf).

---

## 🚀 What's new in v1.2.0 — Shield Hardening

| Area | What changed |
| --- | --- |
| 🛡️ **Live shield checks** | `gameserver_net.cpp` now runs **both** the legacy `ServerShield` and the new `ProjectR::Shield::ServerValidator` on live movement and fire packets. The first movement packet after Hello sets the join baseline. Rejected movement keeps the last valid position; rejected fire is not broadcast. |
| 🚫 **Respawn bypass closed** | Removed the `distance > 20000` auto-allow rule from `ServerShield::ValidatePlayerMovement`. `ReplicateRespawn` now requires a connected and authorized player, **ignores client-supplied coordinates**, places the player at the server spawn `(0, 0, 2500)`, and syncs the live validator. `ApproveRespawn` is a one-shot, short-lived approval for legitimate teleports. |
| 🧪 **Anticheat host tests** | Added `project-r-gameserver/tests/anticheat_test.cpp` with host tests for platform detection, translation-layer whitelists, frame-time normalization, normal/hacked/NaN/>20k movement, respawn approvals, fire rate, admin bypass/revoke, signed session tokens, heartbeat flags, and `PROJECTR_ANTICHEAT_ENABLED=0`. |
| 🪟 **Windows C++ CI** | Added `.github/workflows/windows-cpp.yml`: MSVC host tests + full MSBuild build of `ProjectR_GS.dll` / `ProjectR-E2E.exe`, with an export check for all **47** `ProjectR_GS_*` symbols. Existing `windows-build.yml` runs the anticheat host test and uses the same 47-export expectation; Linux cross-compile check updated too. |
| 📚 **Docs and sites** | This README got a full glow-up: every platform, hardware type, system, endpoint, test command, and release note is in one place. Landing pages, multiplayer site, and the portal badge now show v1.2. |
| 🔎 **Follow-up ideas** | See [docs/FOLLOW-UPS.md](docs/FOLLOW-UPS.md) for the next round of ideas, from live integration tests to richer admin views. |

Workspace version is now **`1.2.0`**. Release notes are in [`.github/RELEASE-BODY.md`](.github/RELEASE-BODY.md).

---

## 🌍 Platforms and hardware

Project R ships native bundles for Windows, Linux, and macOS, plus LAN-bridge guides, scripts, and payloads for consoles, mobile, virtual machines, handhelds, and cloud PCs. **You supply your own legally obtained Fortnite build.**

| Platform / hardware | How Project R runs | Bundle, guide, or notes |
| --- | --- | --- |
| **Windows PC / laptop (x64)** | Full native bundle: launcher, hook DLL, game server DLL, backend, portal, Backport Studio helper | `ProjectR-Windows-PC-Handheld.zip` · `ProjectR-Setup-Windows-x64.exe` · [Windows notes](packaging/windows/WINDOWS-NOTES.md) |
| **Windows handheld** (ROG Ally, Legion Go, MSI Claw, similar) | Same Windows bundle with the **Windows Handheld** preset; 30 Hz server tier, shorter cull distance, lower AI rate | [Windows notes](packaging/windows/WINDOWS-NOTES.md) |
| **Linux desktop** (x64) | Native Rust backend + launcher; Windows game client runs through Proton/Wine with `WINEDLLOVERRIDES` | `ProjectR-Linux-SteamDeck.tar.gz` · [Linux notes](packaging/linux/STEAM-DECK-NOTES.md) |
| **Steam Deck** | Linux bundle with the Steam Deck preset; Wine/Proton, DXVK, VKD3D-Proton, gamescope, MangoHud, vkBasalt, gamemode, and Steam runtime are allowed | `ProjectR-Linux-SteamDeck.tar.gz` · [Steam Deck notes](packaging/linux/STEAM-DECK-NOTES.md) |
| **Mac — Apple Silicon (M1–M6+)** | Apple Silicon bundle + CrossOver/GPTK bottle patcher; Rosetta 2, MoltenVK, D3DMetal, and Wine layers are allowed | `ProjectR-Mac-AppleSilicon.zip` · [CrossOver notes](packaging/mac/CROSSOVER-NOTES.md) |
| **Mac — Intel** | Intel bundle with the same CrossOver/GPTK path | `ProjectR-Mac-Intel.zip` · [CrossOver notes](packaging/mac/CROSSOVER-NOTES.md) |
| **Virtual machines / hypervisors** | Windows guest runs the Windows bundle; select **Virtual Machine** for DX11, 1280×720, dynamic resolution, 60 FPS, 45 Hz server tier, 12 Hz AI, 8 Hz NPCs. VMware, VirtualBox, Hyper-V, KVM/QEMU, Proxmox, Parallels, virtio, SVGA3D, and virtual audio/network drivers are allowed. | [packaging/](packaging/) · site VM guide |
| **Cloud gaming PCs** (Shadow PC, Stim.io, AirGPU, Paperspace, other Windows cloud VMs) | Windows bundle inside the cloud PC with the VM preset; keep the backend on loopback and never expose it publicly | [Cloud gaming notes](packaging/cloud/CLOUD-GAMING-PCS.md) |
| **Xbox Dev Mode** (Xbox One / Series X\|S) | LAN bridge + Root CA + Dev Mode config; server-side signed tokens and heartbeat, no Windows module scan | `ProjectR-Xbox-DevMode.zip` · [Xbox guide](packaging/xbox/DEV-MODE-GUIDE.md) |
| **PS4 / PS5 (jailbroken)** | LAN bridge + Orbis/Prospero URL redirector reference payload; no firmware offsets or PSN/Epic bypass included | `ProjectR-PS4-PS5-JB.zip` · [PS4/PS5 guide](packaging/ps/INSTALL-PS4-PS5-JB.md) |
| **iOS (iPhone / iPad)** | Chapter 1 LAN-bridge path, last released Chapter 1 build **v10.40**; patch your own decrypted `.ipa` and sign it yourself | `ProjectR-iOS-iPhone-iPad.zip` · [iOS guide](packaging/ios/INSTALL-IOS.md) |
| **Android / Chromebook** | Patch your own `.apk`, sign it yourself, and use the LAN bridge; Chromebook can also act as a Linux host | `ProjectR-Android-APK.zip` · [Android guide](packaging/android/INSTALL-ANDROID.md) |

> **Honesty check:** the Windows x64, Linux x64, and macOS bundles are built by the release workflow. Console, mobile, VM, and cloud paths provide guides, bridge tooling, and packaging; they have not all been verified on live retail hardware or subscriptions. No game packages, signed apps, or keys are included.

### Performance presets and server tiers

The launcher, portal, and Discord `/platform` command pick a device preset. The C++ game server includes a hardware scaler and adaptive server tiers.

- **Desktop:** full server rate and default cull/AI rates.
- **Windows Handheld:** 30 Hz server tier, shorter cull distance, lower AI rate.
- **Virtual Machine / Cloud PC:** 45 Hz server tier, 200000 cull distance, 12 Hz AI, 8 Hz NPCs, DX11 1280×720 with dynamic resolution and 60 FPS target.

---

## 🕹️ Supported build versions and eras

Project R supports multi-era play from **OT1 through v44.10+**, backed by **24 version packs** in `version-packs/`. Exact boundaries live in `config/eras.toml` (packaged as `eras.toml`). Version ranges are `[min, max)`.

| Build family | `eras.toml` rule(s) and exact range | Capabilities |
| --- | --- | --- |
| **Chapter 1** (`v1.7.2` – `v10.40`; e.g. `v3.5`, `v7.40`, `v8.51`) | `legacy`: `min = "0.0"`, `max = "14.0"` | Classic UE4 era: lobby, locker, building, and core match flow. Base cosmetic categories. |
| **Chapter 2** (`v11.00` – `v18.40`; benchmark `v12.41`) | `legacy` up to `< 14.0` (includes `v12.41`); `mid`: `min = "14.0"`, `max = "28.0"` | Gold-standard stability: match loop, AI bots/NPCs, building, multiplayer. `mid` adds Emoji/Spray/Toy, locker slot, IoStore, SSL-pin bypass, and `FNamePool`. |
| **Chapter 3 & Chapter 4** (`v19.00` – `v26.30`) | `mid`: `min = "14.0"`, `max = "28.0"` | Early UE5 transition: dynamic reflection, locker, and lobby/match support via `eras.toml`. |
| **Chapter 5, Chapter 6 & Chapter 7+** (`v27.00` – `v44.10+`) | `mid` for `27.00–< 28.0`; `modern`: `min = "28.0"`, `max = "32.10"`; `modern_kicks`: `min = "32.10"` (open-ended) | Modern UE5 builds: dynamic `UObject`/`UFunction` resolution, modern locker/shop parity, crash-trace diagnostics, `FProperty`, LWC vectors, and shoes. |

All rules share `default_playlist = "Playlist_DefaultSolo"`. To verify a build, parse its version against `config/eras.toml` (or the packaged `eras.toml`) before launching.

---

## 🧱 The systems

Project R is one local stack with clear parts. Offline and online multiplayer share the same backend and game-server code.

| System | What it does |
| --- | --- |
| **Backend** (`project-r-backend`) | Rust/Axum API on loopback, account vaults, single-writer SQLite WAL storage, migrations, shop rotations, match rewards, cosmetics, sprites, FNCS/Arena, replays, Discord linking, XMPP, and season calendar. |
| **Game server** (`project-r-gameserver`) | C++20 DLL (`ProjectR_GS.dll`) with dynamic UE4/UE5 reflection, signature scanning, gameplay systems, bots/NPCs, 100-player Late Game, network loop, crash handler, safety hooks, and anticheat. |
| **Hook** (`project-r-hook`) | Rust Windows DLL for traffic redirection, HTTP/XMPP bridging, console bridge, isolation guards, and replay streamer routing. |
| **Launcher** (`project-r-launcher`) | Rust GUI launcher with Start Here checklist, Play, Console, Locker/ShopAI/Backport/Shield/Account tools, build detection, pre-flight checks, DLL staging/hash checks, auto-update manifest checks, and launch orchestration. |
| **Shared** (`project-r-shared`) | Shared config, era parsing, archive readers, vault and catalog types. |
| **Shield** (`project-r-shield`) | Rust anticheat config, version packs, `doctor`, `verify-config`, and platform plans. |
| **Discord bot** (`project-r-discord`) | Account linking and 28 slash commands, including `/play` and `/platform`. |
| **Portal** (React/TypeScript) | Local web portal and admin views: locker studio, shop tools, season controls, anti-cheat tab, crash reports, and command bridge. |
| **Sites** (`website/`, `website-multiplayer/`, `admin-site/`) | Static landing pages and guides for every platform and hardware type. |
| **Backport Studio** (`project-r-backporter`) | .NET 10 helper for build backport workflows. |

### 🛡️ Anticheat and safety stack

- **Legacy `ServerShield`** (`anticheat.h/.cpp`): platform detection, signed session tokens, heartbeat scoring, translation-layer/hardware exemptions, movement speed validation, fire-rate validation, admin whitelist, and violation counters.
- **New `ProjectR::Shield::ServerValidator`** (`include/ProjectRShield.hpp`): server-authoritative movement baselines, weapon fire checks, ammo/range/LOS checks, suspicion score with decay, and enforcement actions (`Allow`, `CorrectPosition`, `RejectAction`, `FlagForReview`, `KickPlayer`).
- **Wired live in `gameserver_net.cpp`:**
  - `HandleHello` registers the account, resets the position baseline, and sets the client platform.
  - The first `State` packet sets the join baseline; later packets must pass both the legacy movement check and the live `ServerValidator`.
  - `ReplicateFire` enforces fire rate through both layers before broadcasting.
  - `ReplicateRespawn` trusts the server spawn point, not the client, and requires a connected + authorized player.
  - `HandleDisconnect` unregisters the account; `RebootMatch`, possession, and engine transform refreshes sync validator positions.
- **Respawn approvals:** `ServerShield::ApproveRespawn(player_id, location)` allows one matching teleport within a 5-second window and 100-unit tolerance. The old unconditional `> 20000` units bypass is gone.
- **Platform-aware, never hardware-punishing:** Wine, Proton, DXVK, VKD3D-Proton, gamescope, MangoHud, vkBasalt, gamemode, Steam runtime, MoltenVK, D3DMetal, wine64-preloader, CrossOver, GPTK, Rosetta 2, vendor overlays, VM/hypervisor modules, and cloud GPUs are allowed. Anticheat reacts to cheat signals only, not to your OS, hardware, handheld, Mac, VM, console, or phone.
- **Kill switch:** automatic anticheat can be disabled with `PROJECTR_ANTICHEAT_ENABLED=0`, `enabled = false` in `ProjectR.toml` `[anticheat]`, or the settings in `projectr_anticheat.toml`. Manual moderation bans stay separate.
- **C++ safety hooks:** `RpcGuard` pointer/buffer/rate-limit/cosmetic checks, SEH-protected `SafeProcessEvent`, and `GlobalSafetyHooks().shield` are wired through `src/security/SafetyHooks.hpp`, the ProcessEvent RPC bridge, `ue_reflection.cpp`, and `ProjectR_GS_*` DLL exports.

---

## ✨ Feature highlights

### 🛒 Permanent 26-section Mega-Shop
- **260 offers** across **26 sections**, all released catalog items, with `expiration = "2099-12-31T23:59:59.999Z"`.
- Legacy clients before v15 never receive `DAv2_` display asset IDs.
- **454 real PNG icons** from cached cosmetic artwork, served by `GET /api/cdn/shop-icons/:id.png`, with a real `fallback.png`.
- Routes: `GET /api/projectr/shop/mega`, `/api/projectr/shop/mega/offers`, `/api/projectr/shop/mega/section/:section`, `/api/projectr/shop/mega/offer/:offer_id` (plus `/api/shop/mega*` aliases).

### 📅 Season calendar and Cups
- One active Chapter Finale build online and a **365-day chapter rotation** anchored to first boot (`LAUNCH_TIMESTAMP_UTC` overrides it).
- **Inaugural December 2026 Winter Cup** with a 7-day shop release delay, monthly 2027 Cups, quarterly FNCS/Arena splits, and **Winterfest Dec 24 – Jan 7**.
- Admins can run `/season advance` / `/season extend <days>` or call `POST /api/projectr/season/advance` and `POST /api/projectr/season/extend`.

### 🔒 Offline vs online isolation
- Cosmetic locks are enforced in **Online Multiplayer** and bypassed in **Offline Local**.
- Shared `CosmeticLockTable`, Rust equip paths, `GET /api/cosmetics/locks`, and C++ `CosmeticLockPolicy` are wired together. `PROJECTR_ENFORCE_COSMETIC_LOCKS=0` is available for diagnostics.

### 🎨 Cosmetic sprite pipeline
- `POST /api/sprites/extract` is the only collection write path.
- Duplicate L5 extraction grants **10,000 Dust** times `server_xp_rate`, plus the Gummy/Gold bonus.
- Mastery cosmetics and signed pack verification are included. The C++ `SpriteSystem` runtime uses SEH guards.
- The released pack contains **16,717 sprites** (`ProjectR-Released-Sprites.zip`).

### 🎬 Career → Replays
- Records Fortnite `.replay` matches on the game server, uploads streamer chunks to the local backend, and plays them back from **Career → Replays**.
- Supports UE4 builds from `OT1` / `v12.41` through UE5 builds `v31.40` / `v44.10+`.
- Recording is on by default when replay support is enabled:
  - `ProjectR.toml`: `[replays] enabled = true`, `record_replays = true`.
  - `config/eras.toml`: per-era `record_replays = true`.
  - Environment overrides: `PROJECTR_RECORD_REPLAYS=1/0`, `PROJECTR_REPLAY_BASE_URL`, `PROJECTR_REPLAY_DIR`, `PROJECTR_REPLAY_MAX_PER_ACCOUNT`, `PROJECTR_REPLAY_MAX_BYTES_PER_ACCOUNT`.
- 100-player Late Game playlists with 99 bots get randomized cosmetics and replicated weapon/loadout swaps.
- Replays live under `data/replays/<account_id>/<replay_id>/`; atomic writes, path-traversal checks, a 25-replay / 2 GiB quota per account, and automatic pruning of oldest unpinned replays.
- Rename with `PATCH /fortnite/api/game/v2/replays/<replay_id>`, pin with `{"isPinned":true}`, delete with `DELETE /fortnite/api/game/v2/replays/<replay_id>`. Summary: `GET /api/projectr/replays/summary`.
- Recording is never blocked in Offline or Online progression and does not depend on MCP profile flags or anti-cheat checks.

### 🏆 FNCS, Arena, Monthly Cup, and delayed shop rotation
- Dynamic future-proof build parsing up to `v45.00+` / Chapter 8+.
- All-Chapter FNCS and competitive catalog, seeded with real item IDs and optional sync from `fortnite-api.com` or local `.utoc`/`.pak` scans.
- Monthly `fncs_major_YYYY_MM` and `monthly_cup_YYYY_MM`: Open Qualifiers → Semifinals → 6-Game Grand Finals, human-only leaderboards, Top-15 scoring, and 50,000 V-Bucks plus the Axe/Blade of Champions for 1st place.
- 7-day bundle exclusivity (`604800` seconds), then bundles rotate into the Item Shop; Axe/Blade of Champions stay permanently exclusive to FNCS Grand Finals winners.
- Arena tracks, Hype progress, and human-only chapter leaderboards.
- Endpoints: `/api/projectr/fncs/*` and `/api/projectr/arena/*` (with `/api/projectr/ranked/tracks` alias).

### 👤 Display names
- Regular accounts: **3–32 ASCII characters** (letters, digits, spaces, `_ - .`). Brackets are rejected for regular users.
- The normalized `[EPIC] ` prefix is allowed only for the auto-detected bot owner or a `dev` role account.

### 🔄 Launcher updates
- `ProjectR-Launcher` checks on startup and from **Check for updates**.
- Reads `latest.json` from the latest GitHub release first, then the local backend manifest.
- Every `v*` tag release builds Windows x64, Linux x64, macOS Apple Silicon, and macOS Intel launchers and bundles. The manifest format supports `windows-arm64` and `linux-arm64` entries when those builds are provided.
- Set `PROJECTR_UPDATE_MANIFEST_URL` to use another host or fork.

---

## ⬇️ Download and install

Latest release assets:

- **Windows bundle (zip):** [ProjectR-Windows-PC-Handheld.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- **Windows setup exe:** [ProjectR-Setup-Windows-x64.exe](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Setup-Windows-x64.exe)
- **Linux / Steam Deck:** [ProjectR-Linux-SteamDeck.tar.gz](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz)
- **macOS Apple Silicon (M1–M6+):** [ProjectR-Mac-AppleSilicon.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip)
- **macOS Intel:** [ProjectR-Mac-Intel.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-Intel.zip)
- **Console / mobile bundles:** `ProjectR-Xbox-DevMode.zip`, `ProjectR-PS4-PS5-JB.zip`, `ProjectR-iOS-iPhone-iPad.zip`, `ProjectR-Android-APK.zip`
- **Released sprites:** `ProjectR-Released-Sprites.zip`
- **Multiplayer Windows bundle:** [ProjectR-Multiplayer-Windows.zip](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Multiplayer-Windows.zip) (progression mode only, separate data and ports)
- **Utilities:** `Install-ProjectR.bat`, `Launch-ProjectR.bat`, `ProjectR.toml`, `WINDOWS-NOTES.md`, `Install-ProjectR-Prereqs.ps1`

### Windows quickstart

1. Extract `ProjectR-Windows-PC-Handheld.zip` (or run `ProjectR-Setup-Windows-x64.exe`) to a writable folder such as `C:\ProjectR\`.
2. Add a Windows Security / Defender folder exclusion for the `ProjectR` folder so `ProjectR_Hook.dll` and `ProjectR_GS.dll` are not quarantined.
3. Copy `ProjectR.example.toml` to `ProjectR.toml` and set your Fortnite build folder.
4. Confirm your build version in `eras.toml`.
5. Run `project-r-launcher.exe`, choose **Windows Desktop (x64)** or **Windows Handheld**, click **Prepare & Clone Client**, pick a playlist, then click **Play Offline Session**.
6. Open `http://127.0.0.1:3000` for the portal or use the Launcher **Console** tab.

### Linux / Steam Deck quickstart

```bash
tar -xzf ProjectR-Linux-SteamDeck.tar.gz
cd ProjectR-Linux-SteamDeck
chmod +x *.sh ProjectR-* 2>/dev/null || true
./install-projectr.sh   # or run in place: ./launch-steamdeck.sh
```

Run the Windows Fortnite client through Proton or Wine with:

```text
WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b" PROJECTR_PLATFORM=linux_steam_deck PROJECTR_PERF_PROFILE=auto %command% -saveddirsuffix=ProjectR -epicportal -skippatchcheck
```

### macOS quickstart

1. Download `ProjectR-Mac-AppleSilicon.zip` or `ProjectR-Mac-Intel.zip`, extract it, and run `./Install-ProjectR.command`.
2. Patch your CrossOver/GPTK bottle with `./patch-crossover-bottle.sh --bottle "$HOME/Library/Application Support/CrossOver/Bottles/ProjectR"`.
3. Start the backend and launch with `./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/ProjectRClient-Win64-Shipping.exe"`.

Keep live local config and databases out of shared uploads. Keep the backend on loopback or a private LAN; never expose Project R ports to the public internet.

---

## 🧪 Build, test, and CI

### Host checks (Linux or macOS)

```bash
# Rust workspace
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all --locked

# Version packs and doctor
cargo run -q --locked -p project-r-shield -- versions --dir version-packs --version 44.10
cargo run -q --locked -p project-r-shield -- verify-config projectr_anticheat.toml
cargo run -q --locked -p project-r-shield -- doctor --no-port-probe --json

# C++ host tests
g++ -std=c++20 -Wall -Wextra -Werror -DPROJECTR_SYNTAX_CHECK \
  -Iproject-r-gameserver/tests/windows_stub -Iproject-r-gameserver \
  project-r-gameserver/tests/anticheat_test.cpp project-r-gameserver/anticheat.cpp \
  -o /tmp/anticheat_test && /tmp/anticheat_test

g++ -std=c++20 -Wall -Wextra -Werror -Iproject-r-gameserver/src -Iproject-r-gameserver/include \
  project-r-gameserver/tests/safety_hooks_test.cpp -o /tmp/safety_hooks_test && /tmp/safety_hooks_test

# Portal
bun run lint
bun run build
```

### C++ host tests in the repo

- `tests/anticheat_test.cpp` — platform detection, translation-layer whitelists, frame-time normalization, movement speed, **unapproved >20k teleport rejection**, one-shot respawn approval, fire rate, admin whitelist/revoke, signed session tokens, heartbeat flags, and disabled-autocheat mode.
- `tests/safety_hooks_test.cpp` — pointer/buffer validation, rate limits, cosmetic policy, `SafeInvoker`, and `ServerValidator`.
- `tests/sprite_system_test.cpp` — sprite pipeline and runtime checks.
- `tests/reflection_probe_test.cpp`, `tests/display_name_roster_test.cpp` — reflection probe and display-name rules.

CMake exposes `anticheat_test`, `safety_hooks_test`, and `sprite_system_test` when `BUILD_TESTING=ON`.

### GitHub Actions

| Workflow | What it checks |
| --- | --- |
| [`ci.yml`](.github/workflows/ci.yml) | Rust fmt/clippy/tests, version packs, doctor, C++ host tests (including anticheat), script checks, macOS tests, and a MinGW Windows cross-compile with **47** export verification. |
| [`windows-cpp.yml`](.github/workflows/windows-cpp.yml) | Windows MSVC host tests (anticheat, safety hooks, sprites, display names), full MSBuild build of `ProjectR_GS.dll` + `ProjectR-E2E.exe`, and **47** `ProjectR_GS_*` export check. |
| [`windows-build.yml`](.github/workflows/windows-build.yml) | Full Windows Rust + .NET + MSVC build, anticheat host test, DLL export check, offline/online E2E, bundle verification, and installer build. |
| [`release.yml`](.github/workflows/release.yml) | Tag-driven Windows, Linux, and macOS bundles plus launcher `latest.json` manifest. |

---

## 📡 Useful local endpoints

| Endpoint | Purpose |
| --- | --- |
| `GET /api/projectr/shop/mega` and `/api/shop/mega*` | Permanent Mega-Shop sections and offers |
| `GET /api/cdn/shop-icons/:id.png` | Real Mega-Shop icon PNGs + fallback |
| `GET /api/cosmetics/locks` | Shared offline/online cosmetic lock table |
| `POST /api/sprites/extract` | Only collection write path for sprites |
| `POST /api/projectr/season/advance`, `/extend` | Season calendar admin controls |
| `GET /api/projectr/fncs/events`, `/catalog`, `/arena/*` | FNCS, Cups, Arena, and leaderboards |
| `GET /api/projectr/replays/summary` | Read-only replay summary |
| `/fortnite/api/game/v2/replays/*` | Local replay API |
| `/api/projectr/bridge/plan/<target>` | LAN bridge plan for a target platform |
| `http://127.0.0.1:3000` | Local portal |
| `http://127.0.0.1:3551` | Local backend API |

For full setup help, read [TROUBLESHOOTING.md](TROUBLESHOOTING.md), [HOW_TO_PLAY.txt](HOW_TO_PLAY.txt), [BUILD-WINDOWS.md](BUILD-WINDOWS.md), and [packaging/](packaging/).

---

## 🗺️ Follow-up ideas

Short list (full version in [docs/FOLLOW-UPS.md](docs/FOLLOW-UPS.md)):

1. **Gameserver integration tests** for movement/fire/respawn handlers, not only validator unit tests.
2. **Signed respawn tickets** bound to tick, player, and location instead of a one-shot matching coordinate.
3. **Admin live shield feed** in the portal: suspicion score, recent flags, and corrected movement.
4. **Translation-layer regression matrix** for Wine/Proton, CrossOver/GPTK, Rosetta, and VM frame spikes.
5. **Replay-start event wiring** on match transition and a replay metadata backfill.
6. **Live console/mobile smoke test scripts** so bridge guides move from "documented" to "verified".
7. **Signed `latest.json`** and launcher rollback channel.
8. **More sprite pack previews** in the portal and admin views.

---

## 📜 Release notes

### v1.2.0 — Shield Hardening

- Live `ServerShield` + `ServerValidator` checks on movement and fire packets in `gameserver_net.cpp`.
- Closed the respawn teleport bypass: removed the `> 20000` auto-allow rule, added one-shot `ApproveRespawn`, made `ReplicateRespawn` server-authoritative and connected/authorized-only.
- Added `tests/anticheat_test.cpp`, CMake target, Linux CI step, and Windows MSVC test run.
- Added `.github/workflows/windows-cpp.yml`; updated export checks to 47; updated Linux cross-compile expectation.
- Full README rewrite with platforms, hardware, systems, checks, endpoints, and follow-ups.
- Updated site/portal copy and workspace version `1.2.0`.

### v1.1.0 — Launch Readiness

- Permanent 26-section Mega-Shop with 260 offers, 2099 expiration, legacy-safe display assets, and 454 real PNG icons.
- 365-day chapter timer and season schedule with Winterfest, monthly Cups, quarterly FNCS/Arena splits, one active Chapter Finale build online, and `/season advance` / `/season extend <days>`.
- Cosmetic lock enforcement in Online Multiplayer with Offline Local bypass, shared between Rust and C++.
- Cosmetic sprite pipeline with extraction rewards, mastery cosmetics, signed pack verification, and the C++ `SpriteSystem` runtime.
- Wired C++ safety hooks and host tests for pointer checks, rate limits, cosmetic policy, SafeInvoker, and ServerValidator.

### v1.0.0

- Offline and online multiplayer parity with locker persistence.
- Deterministic UTC Item Shop rotations and profile vaults.
- XMPP presence, friends, parties, and profile refresh notifications.
- Reflected RPC argument parsing and hub-connected XMPP sessions.
- Per-platform launcher auto-updates from GitHub releases.
- AI bots, NPCs, and multi-era gameplay support.
- Zero-dependency static `/MT` Windows binaries for clean machines.
- Versioned SQLite migrations with automatic pre-migration backups.
- Clean-machine startup creates `ProjectR.toml`, `config/eras.toml`, and `ProjectR_Data/projectr.db` on first run.

---

## ⚖️ Disclaimer

Project R is an unofficial fan-made preservation project. It is **not affiliated with, endorsed by, or sponsored by Epic Games**. It does not host game binaries, assets, or keys, does not connect to live game services, and does not bypass live anti-cheat. It is non-commercial and intended for educational research and offline preservation. See [DISCLAIMER.md](DISCLAIMER.md), [LICENSE](LICENSE), and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
