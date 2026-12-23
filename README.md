> ### Legal Disclaimer & Non-Commercial Educational Notice
>
> **Project R** is an independent, fan-made, non-commercial, open-source project for **educational research and offline local preservation**. It is **not** affiliated with, endorsed by, sponsored by, or approved by Epic Games, any console vendor, or any IP holder.
>
> - **No proprietary assets, game binaries, leaked code, or keys** are hosted or distributed in this repository. You must supply your own legally obtained files.
> - **Commercial monetization, paywalls, piracy, and attacks on live services or anti-cheat systems are prohibited.**
> - See [`DISCLAIMER.md`](DISCLAIMER.md), [`LICENSE`](LICENSE), [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), [Contributing](.github/CONTRIBUTING.md), and [Security](.github/SECURITY.md).

# Project R

Project R runs local Fortnite builds offline. It has a Rust backend, a C++ game server, a desktop launcher, a hook DLL, a local web portal, and a static site. The supported presets cover **OT1 through v44.10**.

## Easy install on Windows

1. Download the [Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip). You can also get all files from [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases).
2. Extract the zip to a folder you can write to.
3. Double-click `Install-ProjectR.bat` (or `Launch-ProjectR.bat` to run in place).
4. Open `ProjectR-Launcher.exe`. Select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, pick a playlist, then click **Play Offline Session**.
5. Optional: double-click `Install-ProjectR-Cert.bat` only if you use the LAN HTTPS bridge, a console or phone through this PC, or browser trust. It installs for the current Windows user with no Administrator prompt.

No anti-cheat runs. Keep the backend on `127.0.0.1` unless you use the private-LAN bridge.

## What to do in game

1. Wait for the lobby. The launcher has already started the backend and injected `ProjectR_Hook.dll` and `ProjectR_GS.dll`.
2. Open **Console** in the launcher, or open `http://127.0.0.1:3000` and select **Console**.
3. Check the badge. **Hook polling** means the hook is connected. **Hook waiting** means start a Play session with both DLLs.
4. Send `listassets weapons`. A `done` row with `Applied in ProjectR_GS: listassets weapons` means the command bridge works.
5. Start or join a match. Try `god`, `infammo`, `spawnbot 10`, `spawnboss Boss_Titan`, `hirenpc`, `spawnvehicle <VehicleName>`, or `cheatscript god; infammo; timescale 1.5`.
6. Read each result. A failed command shows `error`. Check the arguments and make sure both DLLs are loaded.
7. Locker and shop edits send an XMPP `com.epicgames.mcp.profile_updated` refresh to the open lobby. If the lobby does not change, restart the session.

See [When you load into Fortnite](#when-you-load-into-fortnite) for the full tutorial and [Console command bridge](#console-command-bridge) for the command list.

**Links:** [Website](https://project-r-b6qqdc.freebuff.site) · [Discord](https://discord.gg/EU5dTS8aTf) · [GitHub](https://github.com/sssssssfhhtgrfeg/Project-RV1) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

**Easy download:** [Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip) · [One-click installer](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat) · [Optional Root CA installer](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Cert.bat) · [All releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

**Local-only boundary:** The backend, portal, and admin API bind to `127.0.0.1` by default. Do not expose their ports to the public internet. The private-LAN bridge is for local devices only and must stay on a private IPv4 network.

## Quick start

1. Download the [Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip), or get all files from [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases). You can also build one with `build_release.ps1` on Windows or `build_release.sh` on Linux/macOS. See [`BUILD-WINDOWS.md`](BUILD-WINDOWS.md) for full Windows build steps.
2. Start `ProjectR-Launcher`. The **Start Here** tab shows the task list and the new tools. Pick your legally obtained Fortnite build folder in **Play**, select a target device, and click **Prepare & Clone Client**.
3. Click **Play Offline Session**. The launcher starts the backend, runs the pre-launch auto-update scan, starts the client with the required flags, and injects `ProjectR_Hook.dll` (and `ProjectR_GS.dll` when selected).
4. Optional local portal: run `npm install`, then `npm run dev` and open `http://127.0.0.1:3000`. Copy `.env.example` to `.env` only if you use the Discord bot or OAuth features.
5. Open **Console** in the launcher or portal and queue a command such as `god` or `spawnbot 10`. See [Console command bridge](#console-command-bridge) and [When you load into Fortnite](#when-you-load-into-fortnite).

The launcher and backend stay on loopback unless you enable the private-LAN bridge in `ProjectR.toml` for a console or mobile device.

## No anti-cheat

Project R has **no anti-cheat**. The anti-cheat engine, module scans, heartbeats, session tokens, suspicion scores, movement rejection, speed/teleport checks and automatic kick/ban logic are removed from the game server, hook, backend, launcher and `ProjectR-Shield`.

- There is no `projectr_anticheat.toml` and no `[anticheat]` section in `ProjectR.toml`.
- `ProjectR-Shield` keeps the connection plans, Root CA, LAN bridge, doctor and version packs. The `verify-config` command is a compatibility no-op.
- The admin dashboard keeps manual moderation bans (stored in redb) and crash reports. It has no Anti-Cheat tab, no heartbeat player list and no suspicion view.
- Old endpoints `POST /api/projectr/shield/session`, `POST /api/projectr/shield/heartbeat` and `GET /api/projectr/shield/scores` are removed. Manual moderation endpoints `POST /api/projectr/shield/ban`, `DELETE /api/projectr/shield/ban/:account_id`, `POST /api/projectr/shield/crash` and `GET /api/projectr/shield/crashes` remain.
- The hook keeps the offline redirect, TLS and EOS session stubs and Pak/IoStore signature bypass. It does not block DLL loads or threads.
- The admin bearer token comes from `PROJECTR_ADMIN_TOKEN` or a generated `pr_admin_*` token printed in the backend log. There is no default secret.

## Multiplayer with friends (current status)

**Not yet verified for a real two-player Fortnite session. Do not advertise friend multiplayer as finished.**

What exists now:

- Local friends, presence, party, invite, matchmaking ticket/session, and custom-match routes in the backend.
- A C++ LAN UDP relay (`GameServerNet`) that shares party teams for connected relay players and test tools.

Current limits:

- `POST /account/api/oauth/token` always signs in as `ProjectR_OfflineUser`. Two clients on the same backend share one account. Separate backends do not share parties, friends, or matchmaking tickets.
- No live test has joined two Fortnite clients through the backend, EOS party, or matchmaking. The C++ LAN relay is not a substitute for Fortnite replication.
- Real friend sessions need per-client account mapping, shared session routing, and a live two-client test per Fortnite era. Until then, treat multiplayer as experimental and local-test only.

## Virtual machine support

Select **Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)** as the target device in the launcher, portal/Discord `/platform`, or `GET /api/projectr/platforms`. Platform id and aliases: `virtual_machine`, `vm`, `vmware`, `virtualbox`, `hyper_v`, `hyperv`, `qemu`, `kvm`, `proxmox`, `parallels`, `cloud_vm`.

- The VM profile writes `PreferredRHI=DX11`, dynamic resolution, 1280×720, 60 FPS and fullscreen to `GameUserSettings.ini`.
- The game server has a `vm` hardware tier between handheld and legacy console: 45 Hz tick, 200000 cull distance, 12 Hz AI, 8 Hz NPC, 120 replicated actors. `PROJECTR_PERF_PROFILE=vm` selects it; `virtual_machine` clients also select it automatically.
- The launcher sets `PROJECTR_PLATFORM=virtual_machine` and `PROJECTR_PERF_PROFILE=vm` for a VM session, even if an `auto` value was inherited.
- `ProjectR-Shield plan virtual_machine` (or `/api/projectr/bridge/plan/virtual_machine`) returns a plan with transport `native_dll_vm` and env `PROJECTR_PLATFORM=virtual_machine`, `PROJECTR_PERF_PROFILE=vm`, `PROJECTR_BACKEND_URL`.
- Give the VM 3D acceleration and at least 4 GB RAM. For host-to-VM play, use a bridged or host-only adapter on a private network.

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

The scanner reads file names, bounded printable ASCII/UTF-16LE strings, and decrypted directory indexes. Encrypted `.pak` indexes open with keys loaded from `aes_keys.json` / `*.aes` through the `unpak` reader. Encrypted `.utoc` directory indexes open when the optional [retoc](https://github.com/trumank/retoc) binary is on `PATH`, next to the backend, or set with `PROJECTR_RETOC`. Keys stay in memory only. Oodle-compressed chunk contents are not decoded for extra strings; asset names from the directory index are still indexed.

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

The hook does three jobs:

- **Redirect traffic.** WinHTTP and libcurl requests for `*.ol.epicgames.com`, `*.epicgames.dev`, `*.akamaized.net`, and the other Epic/Unreal hosts go to `http://127.0.0.1:<backend_port>`. XMPP and WebSocket URLs go to the local XMPP port. The port comes from `ProjectR.toml` or the launcher environment.
- **Disable TLS checks.** libcurl gets `CURLOPT_SSL_VERIFYPEER=0` and `CURLOPT_SSL_VERIFYHOST=0`. OpenSSL verify hooks are disabled. Redirected WinHTTP requests drop the secure flag.
- **Patch signature checks.** Offline EOS session stubs return success. Pak and IoStore signature check exports and byte patterns are patched to return true, so modified or auto-updated seasonal files can mount locally. These are offline compatibility stubs, not an anti-cheat system.
- **Bridge console commands.** A background thread polls the local backend console queue and calls `ProjectR_GS_ApplyHostCommand` in `ProjectR_GS.dll` (see [Console command bridge](#console-command-bridge)).

Launcher CLI helpers:

- `ProjectR-Launcher --scan-fortnite [build_folder]` runs the pre-launch indexer.
- `ProjectR-Launcher --auto-update` updates the launcher and syncs version packs; it also runs the build scan unless `--no-auto-scan` is set.
- `ProjectR-Launcher --mock-verify` runs the launcher self-check.

## Portal, site, and APIs

Run the portal in dev mode with `npm run dev` (`http://127.0.0.1:3000`). It has seven tabs: Overview, Locker, Shop, Console, Discord bot, Auto-update, and Downloads. Overview has **Things to do** and **What is new** cards. Console shows the hook state, a command form, quick commands, and recent results. The Shop tab shows PNG offer tiles, the 8 PM schedule, **Rotate now**, and the **Custom shop** builder with a pool picker and an item template form.

The portal server adds these local APIs:

- `GET /api/cosmetics` and `GET /api/projectr/cosmetics`: merged local cosmetics from `data/auto_update_manifest.json`, `ProjectR_Data/athena.json`, and the portal vault. Supports `search`, `category`, `kind`, `owned=1`, `limit`, and `offset`.
- `GET /api/projectr/auto-update/status`: backend status with a local manifest fallback.
- `GET /api/projectr/auto-update/manifest`: latest manifest from the backend or local file.
- `POST /api/projectr/auto-update/scan`: proxy to the backend scan.
- `GET /api/projectr/console/history` and `POST /api/projectr/console/command`: proxies to the backend console bridge queue.
- Shop routes: `GET /api/vault` now includes `shopSchedule` and `shopPool`; `GET /api/vault/shop/status`, `GET /api/vault/shop/pool`, `POST /api/vault/shop/rotate`, `POST /api/vault/shop/custom`, `POST /api/vault/shop/auto`, and `GET /api/shop/tile.png`. See [Item shop rotation and PNG tiles](#item-shop-rotation-and-png-tiles).
- Existing vault and locker routes: `/api/vault`, `/api/vault/athena`, `/api/vault/grant`, `/api/vault/equip`, `/api/locker/*`, and download routes.

The static site is in [`website/`](website/README.md). It has no backend and holds no secrets. The page describes the new launcher, a **Things to do** list, the console command bridge with queue examples, the **Item shop** section with PNG samples, sandbox commands, setup steps, and limits.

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

- Rust workspace check and backend/shared tests pass locally. Launcher and hook tests pass locally.
- The portal passes `npm run lint` and `npm run build`.
- The C++ sources compile and link in the local cross-compile and stub test setup, and the E2E runner passes its offline checks. A real Windows MSVC build and a real Fortnite client were **not** run here.
- The scanner extracts names from file names, embedded strings, decrypted `.pak` indexes (`unpak`), and `.utoc` indexes when the optional `retoc` sidecar is installed. Oodle-compressed contents are not decoded; add `retoc` when you need encrypted IoStore names.
- Hook signature patterns, DLL injection, reflection commands, inventory changes, and the console bridge call into `ProjectR_GS.dll` were **not** tested in a live game. The bridge queue, hook poll parser, and result flow were tested on loopback. Check the live path with the build you supply.
- The static site and portal were checked with local builds. No public release upload or signing step was run from this environment.

## Repository layout

| Path | Contents |
| --- | --- |
| `project-r-backend/` | Axum backend, offline endpoints, auto-update SQLite index, storefront, profiles, matchmaking |
| `project-r-shared/` | Shared config, vault types, version packs, auto-update scanner and manifest types |
| `project-r-gameserver/` | C++ game server, reflection helpers, sandbox, bots, NPCs, modern mechanics, E2E runner |
| `project-r-launcher/` | Desktop launcher, build prep, pre-launch auto-update sync, launch flags and DLL injection |
| `project-r-hook/` | In-process network redirect, TLS bypass, pak/IoStore signature patches, trainer, console bridge poll |
| `project-r-discord/` | Rust Discord bot and shared bot types |
| `project-r-shield/`, `project-r-backporter/` | Connection plans, Root CA, LAN bridge, doctor and version packs (no anti-cheat); optional backport helper |
| `src/`, `server.ts`, `website/` | React portal, local portal server, static site |
| `public/shop/`, `website/public/shop/`, `scripts/generate-shop-pngs.ts` | Shop PNG tiles and their generator |
| `installers/`, `build_release.*`, `.github/workflows/` | Installers, release bundles, CI |

Older release notes are in [`release-notes/`](release-notes/). Release packaging details are in [`BUILD-WINDOWS.md`](BUILD-WINDOWS.md) and the workflows under `.github/workflows/`.
