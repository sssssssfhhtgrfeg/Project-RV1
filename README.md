> ### Legal Disclaimer & Non-Commercial Educational Notice
>
> **Project R** is an independent, fan-made, non-commercial, open-source project for **educational research and offline local preservation**. It is **not** affiliated with, endorsed by, sponsored by, or approved by Epic Games, any console vendor, or any IP holder.
>
> - **No proprietary assets, game binaries, leaked code, or keys** are hosted or distributed in this repository. You must supply your own legally obtained files.
> - **Commercial monetization, paywalls, piracy, and attacks on live services or anti-cheat systems are prohibited.**
> - See [`DISCLAIMER.md`](DISCLAIMER.md), [`LICENSE`](LICENSE), [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), [Contributing](.github/CONTRIBUTING.md), and [Security](.github/SECURITY.md).

# Project R

Project R runs local Fortnite builds offline. It has a Rust backend, a C++ game server, a desktop launcher, a hook DLL, a local web portal, and a static site. The supported presets cover **OT1 through v44.10**.

**Links:** [Website](https://project-r-b6qqdc.freebuff.site) · [Discord](https://discord.gg/EU5dTS8aTf) · [GitHub](https://github.com/sssssssfhhtgrfeg/Project-RV1) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

**Local-only boundary:** The backend, portal, and admin API bind to `127.0.0.1` by default. Do not expose their ports to the public internet. The private-LAN bridge is for local devices only and must stay on a private IPv4 network.

## Quick start

1. Get a bundle from [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases), or build one with `build_release.ps1` on Windows or `build_release.sh` on Linux/macOS. See [`BUILD-WINDOWS.md`](BUILD-WINDOWS.md) for full Windows build steps.
2. Start `ProjectR-Launcher`, pick your legally obtained Fortnite build folder, select a target device, and click **Prepare & Clone Client**.
3. Click **Play Offline Session**. The launcher starts the backend, runs the pre-launch auto-update scan, starts the client with the required flags, and injects `ProjectR_Hook.dll` (and `ProjectR_GS.dll` when selected).
4. Optional local portal: run `npm install`, then `npm run dev` and open `http://127.0.0.1:3000`. Copy `.env.example` to `.env` only if you use the Discord bot or OAuth features.

The launcher and backend stay on loopback unless you enable the private-LAN bridge in `ProjectR.toml` for a console or mobile device.

## Auto-update pipeline

New build files are indexed automatically. The scanner runs from the backend watcher, from the launcher before each session, from the portal, or by hand.

**What it scans**

- `.pak`, `.utoc`, and `.ucas` files in `PROJECTR_FORTNITE_DIR`, `ProjectR_Data/builds`, `ProjectR_Data/paks`, `data/fortnite`, and any folder you pass explicitly.
- AES key files such as `aes_keys.json`, `AESKeys.json`, and `*.aes`. Only the count and file names are stored; key values are never written to the manifest.

The scanner reads file names and bounded printable ASCII/UTF-16LE strings inside the files. It does **not** decrypt encrypted containers. Provide key files with your build when the game needs them.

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

- `PROJECTR_AUTO_UPDATE_WATCH_SECS`: watcher interval in seconds. Default `20`. Set `0` to disable.
- `PROJECTR_AUTO_UPDATE_MANIFEST`: override the manifest path.
- `PROJECTR_AUTO_UPDATE_SQLITE`: override the SQLite path.
- `PROJECTR_FORTNITE_DIR`: extra default build folder to scan.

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
| `GET /fortnite/api/storefront/v2/catalog` | `BRDailyStorefront`, `BRWeeklyStorefront`, and `SeasonalStorefront` offers built from the manifest, priced at 0 V-Bucks by default |
| `GET /fortnite/api/matchmaking/session/findPlayer/:accountId` | Local session at `127.0.0.1:7777` with no queue delay |
| `GET /fortnite/api/game/v2/matchmakingservice/ticket/player/:accountId` | Ticket plus local session and an XMPP `Play` broadcast |
| `GET /fortnite/api/matchmaking/session/:sessionId` | Local session at `127.0.0.1:7777` and an XMPP `Play` broadcast |

The Athena profile syncs `season_num`, `book_purchased: true`, and `book_level` to the active build. Offline shop purchases and pass-tier purchases work through `PurchaseCatalogEntry`. `ClaimMfaEnabled` claims tiers offline and can equip a slot. Optional `[offline_shop]` settings in `ProjectR.toml` control the zero-price mode and slot counts.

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

## Launcher and hook

The launcher passes these flags to the client:

```text
-epicapp=Fortnite -epicenv=Prod -epiclocale=en-us -epicportal -noeac -nobe
-fltoken=none -skippatchcheck -nosplash -saveddirsuffix=ProjectR
```

It also passes the local auth flags and `-projectr-*` session flags. It injects `ProjectR_Hook.dll` into the game process (and `ProjectR_GS.dll` when requested). The client gets `PROJECTR_BACKEND_HOST=127.0.0.1`, `PROJECTR_BACKEND_HTTP_PORT`, and `PROJECTR_BACKEND_XMPP_PORT`.

The hook does three jobs:

- **Redirect traffic.** WinHTTP and libcurl requests for `*.ol.epicgames.com`, `*.epicgames.dev`, `*.akamaized.net`, and the other Epic/Unreal hosts go to `http://127.0.0.1:<backend_port>`. XMPP and WebSocket URLs go to the local XMPP port. The port comes from `ProjectR.toml` or the launcher environment.
- **Disable TLS checks.** libcurl gets `CURLOPT_SSL_VERIFYPEER=0` and `CURLOPT_SSL_VERIFYHOST=0`. OpenSSL verify hooks are disabled. Redirected WinHTTP requests drop the secure flag.
- **Patch signature checks.** EOS anti-cheat session hooks return success. Pak and IoStore signature check exports and byte patterns are patched to return true, so modified or auto-updated seasonal files can mount locally.

Launcher CLI helpers:

- `ProjectR-Launcher --scan-fortnite [build_folder]` runs the pre-launch indexer.
- `ProjectR-Launcher --auto-update` updates the launcher and syncs version packs; it also runs the build scan unless `--no-auto-scan` is set.
- `ProjectR-Launcher --mock-verify` runs the launcher self-check.

## Portal, site, and APIs

Run the portal in dev mode with `npm run dev` (`http://127.0.0.1:3000`). It has six tabs: Overview, Locker, Shop, Discord bot, Auto-update, and Downloads.

The portal server adds these local APIs:

- `GET /api/cosmetics` and `GET /api/projectr/cosmetics`: merged local cosmetics from `data/auto_update_manifest.json`, `ProjectR_Data/athena.json`, and the portal vault. Supports `search`, `category`, `kind`, `owned=1`, `limit`, and `offset`.
- `GET /api/projectr/auto-update/status`: backend status with a local manifest fallback.
- `GET /api/projectr/auto-update/manifest`: latest manifest from the backend or local file.
- `POST /api/projectr/auto-update/scan`: proxy to the backend scan.
- Existing vault and locker routes: `/api/vault`, `/api/vault/athena`, `/api/vault/grant`, `/api/vault/equip`, `/api/vault/shop/*`, `/api/locker/*`, and download routes.

The static site is in [`website/`](website/README.md). It has no backend and holds no secrets.

## Build and test

```bash
# Rust workspace: compile check and tests
cargo check --workspace
cargo test -p project-r-shared -p project-r-backend
cargo test -p project-r-launcher -p project-r-hook

# Portal: type check and production build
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

- Rust workspace check and backend/shared tests pass locally. Launcher and hook tests pass locally.
- The portal passes `npm run lint` and `npm run build`.
- The C++ sources compile and link in the local cross-compile and stub test setup, and the E2E runner passes its offline checks. A real Windows MSVC build and a real Fortnite client were **not** run here.
- The scanner extracts names from file names and embedded strings. It does not decrypt encrypted `.pak`, `.utoc`, or `.ucas` files.
- Hook signature patterns, DLL injection, reflection commands, and inventory changes were **not** tested in a live game. Check them with the build you supply.
- The static site and portal were checked with local builds. No public release upload or signing step was run from this environment.

## Repository layout

| Path | Contents |
| --- | --- |
| `project-r-backend/` | Axum backend, offline endpoints, auto-update SQLite index, storefront, profiles, matchmaking |
| `project-r-shared/` | Shared config, vault types, version packs, auto-update scanner and manifest types |
| `project-r-gameserver/` | C++ game server, reflection helpers, sandbox, bots, NPCs, modern mechanics, E2E runner |
| `project-r-launcher/` | Desktop launcher, build prep, pre-launch auto-update sync, launch flags and DLL injection |
| `project-r-hook/` | In-process network redirect, TLS bypass, pak/IoStore signature patches, trainer |
| `project-r-bot/`, `project-r-discord/` | Rust Discord bot and shared bot types |
| `project-r-shield/`, `project-r-backporter/` | Shield checks and optional backport helper |
| `src/`, `server.ts`, `website/` | React portal, local portal server, static site |
| `installers/`, `build_release.*`, `.github/workflows/` | Installers, release bundles, CI |

Older release notes are in [`release-notes/`](release-notes/). Release packaging details are in [`BUILD-WINDOWS.md`](BUILD-WINDOWS.md) and the workflows under `.github/workflows/`.
