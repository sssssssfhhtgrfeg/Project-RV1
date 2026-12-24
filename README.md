# Project R v1.1

> **Found a bug or need more?** Comment on or open a [GitHub issue](https://github.com/sssssssfhhtgrfeg/Project-RV1/issues), or join the [Project R Discord](https://discord.gg/EU5dTS8aTf).

Project R (RV1) is a fan-made, non-commercial preservation project for running
old Fortnite builds on your own machine. Bring your own legally obtained game
files. No game files, keys, binaries, or proprietary assets are included.

## Overview

Project R v1.1 supports multi-era play from Chapter 1 through Chapter 6/7+
builds (configurable up to v44.10+). Offline and online multiplayer share the
same backend and game-server code. The backend uses a single-writer SQLite WAL
database. The game server and hook use dynamic UE4/UE5 runtime reflection,
signature scanning, guarded pointer checks, and crash-trace diagnostics.

The v1.1 launch update adds the permanent 26-section Mega-Shop with real PNG
artwork, the 365-day season calendar, strict online/offline cosmetic locks, the
cosmetic sprite pipeline, and wired C++ safety hooks.

## Supported Build Versions & Eras

The table lists the build families and the exact rule boundaries in
`config/eras.toml` (packaged as `eras.toml`). Version ranges are `[min, max)`.
The overall supported version string is OT1 through v44.10.
The last released Chapter 1 season/version is **v10.40**. Builds after `v10.40` are Chapter 2 or later.

| Build family | `eras.toml` rule(s) and exact range | Capabilities |
| --- | --- | --- |
| **Chapter 1** (`v1.7.2` – `v10.40`; e.g. `v3.5`, `v7.40`, `v8.51`) | `legacy`: `min = "0.0"`, `max = "14.0"` | Classic UE4 era: lobby, locker, building, and core match flow. Base cosmetic categories. |
| **Chapter 2** (`v11.00` – `v18.40`; benchmark `v12.41` / C2S3) | `legacy` up to `< 14.0` (including `v12.41`); `mid`: `min = "14.0"`, `max = "28.0"` | Gold-standard stability: full match loop, AI bots/NPCs, building, and multiplayer. `mid` adds Emoji/Spray/Toy, locker slot, IoStore, SSL-pin bypass, and `FNamePool`. |
| **Chapter 3 & Chapter 4** (`v19.00` – `v26.30`) | `mid`: `min = "14.0"`, `max = "28.0"` | Early UE5 transition: dynamic reflection, locker, and lobby/match support via `eras.toml`. |
| **Chapter 5, Chapter 6 & Chapter 7+** (`v27.00` – `v31.40+`, up to `v44.10+`) | `mid` for `27.00–< 28.0`; `modern`: `min = "28.0"`, `max = "32.10"`; `modern_kicks`: `min = "32.10"` (open-ended) | Modern UE5 builds: dynamic `UObject`/`UFunction` resolution, modern locker/shop parity, crash-trace diagnostics. `modern` adds `FProperty` and LWC vectors; `modern_kicks` adds shoes and remains open for future builds. |

All rules share `default_playlist = "Playlist_DefaultSolo"`. To verify a build,
parse its version against `config/eras.toml` (or the packaged `eras.toml`) before
launching.

## Launch Readiness (v1.1)

- **Permanent Mega-Shop:** 26 sections with 260 offers, all released catalog
  items, and `expiration = "2099-12-31T23:59:59.999Z"`. Legacy clients before
  v15 never receive `DAv2_` display asset IDs. Routes include
  `GET /api/projectr/shop/mega`, `/api/projectr/shop/mega/offers`,
  `/api/projectr/shop/mega/section/:section`, and `/api/projectr/shop/mega/offer/:offer_id`
  (with `/api/shop/mega*` aliases). Every offer and bundle tile has a real PNG
  in `data/assets/icons/` served by `GET /api/cdn/shop-icons/:id.png`, with a
  real fallback image.
- **Season calendar:** one active Chapter Finale build online, 365-day chapter
  rotation anchored to first boot (`LAUNCH_TIMESTAMP_UTC` can override it),
  inaugural December 2026 Winter Cup with the shop release delayed 7 days,
  monthly 2027 Cups, quarterly FNCS/Arena splits, and Winterfest from Dec 24 to
  Jan 7. Admins can run `/season advance` and `/season extend <days>` or call
  `POST /api/projectr/season/advance` and `POST /api/projectr/season/extend`.
- **Offline vs online isolation:** cosmetic locks are enforced in Online
  Multiplayer and bypassed in Offline Local. The shared lock table is available
  from `GET /api/cosmetics/locks`.
- **Sprites:** `POST /api/sprites/extract` is the only collection write path.
  Duplicate L5 extraction grants `10,000` Dust times `server_xp_rate` and the
  Gummy/Gold bonus; mastery cosmetics and signed pack verification are included.
  The C++ `SpriteSystem` runtime uses SEH guards. The released pack contains
  16,717 sprites (`ProjectR-Released-Sprites.zip`).
- **C++ safety hooks:** `RpcGuard` pointer/buffer/rate-limit/cosmetic checks,
  SEH-safe `SafeProcessEvent`, and `ProjectRShield` movement/weapon/RPC
  validation are wired through `src/security/SafetyHooks.hpp`, the ProcessEvent
  RPC bridge, `ue_reflection.cpp`, and `ProjectR_GS_*` DLL exports.
- **Display names:** regular accounts use 3–32 ASCII characters (letters,
  digits, spaces, `_ - .`). Brackets are rejected for regular users. The
  normalized `[EPIC] ` prefix is allowed only for the auto-detected bot owner
  or a `dev` role account.

## Windows Quickstart

1. Extract `ProjectR-Windows-PC-Handheld.zip` (or run `ProjectR-Setup-Windows-x64.exe`) to a clean directory, for example
   `C:\ProjectR\`.
2. Before running, add a Windows Security / Defender folder exclusion for the
   `ProjectR` folder. This stops `ProjectR_Hook.dll` and `ProjectR_GS.dll` from
   being quarantined.
3. Copy `ProjectR.example.toml` to `ProjectR.toml`. Set your Fortnite build
   folder path and options, confirm your build version in `eras.toml`, then
   run `project-r-launcher.exe` and choose your Fortnite build folder
   (`FortniteGame\Binaries\Win64` or the folder that contains it).

Bring your own game files. Keep live local config and databases out of shared
uploads.

## Launcher Updates

ProjectR-Launcher checks for updates on startup and from **Check for updates**.
It reads `latest.json` from the latest GitHub release first, then falls back to
the local backend manifest. Every `v*` tag release builds Windows x64, Linux
x64, macOS Apple Silicon, and macOS Intel launchers and bundles. The manifest
format also supports `windows-arm64` and `linux-arm64` entries when those
builds are provided. To use another host or fork, set
`PROJECTR_UPDATE_MANIFEST_URL` to its `latest.json` URL.

## Career -> Replays (match recording & playback)

Project R records Fortnite `.replay` matches on the game server, uploads the
streamer chunks to the local backend, and plays them back from the in-game
**Career -> Replays** browser. The same flow supports UE4 builds from `OT1` /
`v12.41` through UE5 builds `v31.40` / `v44.10+`.

### Enable recording

Recording is on by default when replay support is enabled. To turn it on or off:

- **`ProjectR.toml` (launcher settings):** copy `ProjectR.example.toml` and use:

  ```toml
  [replays]
  enabled = true
  record_replays = true
  ```

- **`config/eras.toml`:** each era has `record_replays = true`. Set it to `false`
  for an era that should not record replays.
- **Environment override:** `PROJECTR_RECORD_REPLAYS=1` forces recording on and
  `PROJECTR_RECORD_REPLAYS=0` forces it off. Optional overrides:
  `PROJECTR_REPLAY_BASE_URL`, `PROJECTR_REPLAY_DIR`,
  `PROJECTR_REPLAY_MAX_PER_ACCOUNT`, and `PROJECTR_REPLAY_MAX_BYTES_PER_ACCOUNT`.

`ProjectR_Hook.dll` checks the effective policy at startup (and refreshes it
when `ProjectR_Hook_RefreshReplayConfig` is called). When recording is enabled it
requests `bEnableReplays` and `demo.ClientRecordAsyncEndOfFrame` through
`ProjectR_GS.dll`, routes local-backend and HTTP `FNetworkReplayStreamer`
requests (including legacy `/replay/...` paths) to the local replay API at
`http://127.0.0.1:3551/fortnite/api/game/v2/replays`, and forwards replay
CVars/console commands to the game server.
`StartRecordingReplay` and `StopRecordingReplay` are never blocked in Offline or
Online progression and do not depend on MCP profile flags or anti-cheat checks.

### Recording and 100-player Late Game

When a match enters `InProgress` from `Warmup`, the game server resolves
`UGameInstance::StartRecordingReplay` and `UDemoNetDriver` helpers through
runtime reflection and records a replay named `<Playlist> - <BuildVersion>`
(for example `Playlist_DefaultSolo - 44.10`). This includes Late Game playlists
that drop directly at Storm Phase 4/5 with 100 players (99 bots). Elimination
events are written with `AddEvent` so killfeed/timeline markers appear in the
replay scrubber.

All 99 bots (`FortAthenaAIBotController` + `FortPlayerStateAthena`) get
randomized per-match Outfit, Back Bling, Pickaxe, Glider, and Wrap cosmetics.
Their cosmetics and mid-match weapon/loadout switches are replicated to every
client through the network relevancy channel, so playback shows each bot's real
skin and weapon swaps. The recorder flushes and finalizes cleanly on Victory
Royale, player elimination/match end, and graceful server shutdown so files are
not left truncated. If a specific build strips server-side `DemoNetDriver`, the
recorder stays in safe fallback mode and writes match metadata locally instead
of crashing.

### View and manage replays

1. Start the backend and launch the game with `ProjectR_Hook.dll` and
   `ProjectR_GS.dll` loaded.
2. Play or spectate a match; the replay uploads when the match ends.
3. Open **Career -> Replays** in the game client. The list is filtered by the
   client's `build_version` / network compatibility, and selecting a replay
   streams the header, checkpoints, events, and stream chunks for 3D playback.
4. Rename a replay with `PATCH /fortnite/api/game/v2/replays/<replay_id>`
   (`{"friendlyName":"..."}`), pin it with `{"isPinned":true}`, or delete it
   with `DELETE /fortnite/api/game/v2/replays/<replay_id>`. The legacy
   `.prdemo` admin list remains at `/api/projectr/replays`.

Replay payloads are stored under `data/replays/<account_id>/<replay_id>/`
(`replay.header`, `checkpoint.*`, `stream.*`, `event.*`). Writes use a temporary
file followed by an atomic rename; replay IDs and filenames are validated to
reject path traversal. Each account keeps at most 25 completed replays or 2 GiB
by default (configurable in `[replays]`); when over quota, the oldest unpinned
replays are pruned automatically. Pinned replays are never pruned.

A read-only JSON summary for the portal and admins is available at
`GET /api/projectr/replays/summary` (optional `accountId`, `replayId`, `limit`
query parameters). It returns playlist, bot count, placement, eliminations, and
size without opening SQLite directly.

### Troubleshooting

- **No replay appears in Career -> Replays:** confirm recording is enabled,
  `ProjectR-Backend` is listening on port 3551, `ProjectR_GS.dll` is loaded in
  the game process, and the replay was recorded for the same `build_version`
  (the browser hides replays from other network versions).
- **Replay marked corrupted:** the upload finished without a valid
  `replay.header` and stream chunks. Delete it and record a new match; make sure
  the server shuts down gracefully with `ProjectR_GS_Shutdown` instead of being
  killed.
- **Server build has no `DemoNetDriver`:** recording falls back to safe metadata
  mode; in-game playback requires a build with DemoNetDriver support.

## FNCS, Arena, Monthly Cup and Delayed Item Shop

- **Dynamic future-proof builds:** `project-r-shared/src/era.rs` parses any
  `User-Agent` / `BuildVersion` (`++Fortnite+Release-{major}.{minor}-CL-{cl}`,
  `Cert-*`, `OT*`) with no maximum chapter/build ceiling. `major < 8` maps to
  `PreArenaEra`, `8..24` to `ClassicArenaEra`, and `major >= 25` to
  `ModernRankedHabaneroEra`, covering Chapter 4 through 7, Infinite `v44.10+`,
  and all future `v45.00+` / Chapter 8+ releases automatically. Chapters map
  dynamically (Ch1 `<=10`, Ch2 `11-18`, Ch3 `19-22`, Ch4 `23-26`, Ch5
  `27-32`, Ch6 `33-39`, Ch7 `40-44`, future `8 + (major - 45) / 6`).
- **All-Chapter FNCS & competitive catalog:** `cosmetics_seed.json` pre-seeds
  historical Chapter 1-7 FNCS, World Cup, Champion, Seeker, Ranked and
  competitive sets using real item IDs. `cosmetics_sync.rs` also discovers new
  items from `https://fortnite-api.com/v2/cosmetics/br` (optional
  `PROJECTR_FORTNITE_API_KEY`, override URL with
  `PROJECTR_COSMETICS_API_URL`) or local `.utoc`/`.pak` drops
  (`PROJECTR_COSMETICS_SCAN_DIR`), matching `FNCS`/`Competitive`/`Ranked`/
  `Tournament` sets, tournament/ranked/promo gameplay tags, and FNCS/Champion/
  Axe of Champions/Blade of Champions/Ranked names, then auto-grouping complete
  bundles into `fncs_major_bundles` / `cup_exclusive_bundles`.
- **FNCS Majors & Monthly Cup:** monthly `fncs_major_YYYY_MM` and
  `monthly_cup_YYYY_MM` events run Open Qualifiers -> Semifinals -> 6-Game
  Grand Finals. Placement scoring is Top-15 only (`+65` win down to `+22` for
  13th-15th, `0` for 16th-100th, `+2` per elimination). Grand Finals 1st place
  awards 50,000 V-Bucks and the exclusive Axe/Blade of Champions; leaderboards
  are human-only (`is_bot = 0`). Players can choose a chapter track with
  `POST /api/projectr/fncs/select-chapter` (`/fncs select-chapter <1..7|auto>`)
  or let the server pick the matching chapter for their build. Rewards grant
  real item IDs into the SQLite `UnifiedAccountVault`.
- **Arena / Ranked:** `arena.rs` exposes chapter tracks
  (`GET /api/projectr/arena/tracks`), Hype progress
  (`POST /api/projectr/arena/match`, `GET /api/projectr/arena/progress/:account_id`)
  and human-only chapter leaderboards (`GET /api/projectr/arena/leaderboard/:chapter`).
- **7-day exclusivity -> shop rotation:** FNCS Champion and Monthly Cup bundles
  are locked out of `shop.rs` for `604800` seconds (7 days) after tournament
  conclusion, then rotate into the Item Shop for V-Bucks with dynamic bundle
  discounting. Axe of Champions / Blade of Champions stay permanently exclusive
  to 1st-place FNCS Grand Finals Champions.
- **C++20 zero-crash reflection:** `project-r-gameserver/fncs.cpp` resolves
  `AFortGameModeAthena`, `AFortPlayerStateAthena`, `UFortPlaylistAthena`, Siphon
  (`25%`), material caps (`500/500/500`) and Storm Surge through runtime
  `UObject`/`FProperty` reflection with safe fallbacks (`ProjectR_GS_ApplyCompetitiveRules`
  and `ProjectR_GS_CompetitiveReflectionJson` exports).
- **Focused endpoints:**
  `GET /api/projectr/fncs/events`, `GET /api/projectr/fncs/events/:event_id/leaderboard`,
  `POST /api/projectr/fncs/events/:event_id/submit`, `POST /api/projectr/fncs/events/:event_id/finalize`,
  `GET /api/projectr/fncs/events/:event_id/prize`, `GET /api/projectr/fncs/catalog`,
  `POST /api/projectr/fncs/sync`, `GET /api/projectr/fncs/sync/status`,
  and Arena routes at `/api/projectr/arena/*` (`/api/projectr/ranked/tracks` alias).

## Workspace Modules

- **backend** (`project-r-backend`): Rust/Axum API, account vaults, SQLite WAL
  storage, migrations, shop rotations, match rewards, Discord linking, XMPP.
- **gameserver** (`project-r-gameserver`): C++20 reflection layer, gameplay
  systems, AI bots/NPCs, network loop, crash handler.
- **hook** (`project-r-hook`): Rust Windows DLL for traffic redirection, HTTP
  and XMPP bridging, console bridge, and isolation guards.
- **launcher** (`project-r-launcher`): Rust GUI launcher, build detection,
  pre-flight checks, DLL staging/hash checks, launch orchestration.
- **shared** (`project-r-shared`): shared config, era rules, archive readers,
  vault and catalog types.
- **discord** (`project-r-discord`): Discord bot commands and account linking.
- **shield** (`project-r-shield`): Rust anti-cheat config, version packs, doctor, and platform plans.
- **portal**: React/TypeScript local web portal and admin views.
- **sites**: static landing pages in `website/`, `website-multiplayer/`, and `admin-site/`.

## Release Notes for v1.1

- Permanent 26-section Mega-Shop with 260 released offers, 2099 expiration,
  legacy-safe display assets, and 454 real precomputed PNG tile icons.
- 365-day chapter timer and season schedule with Winterfest, monthly Cups,
  quarterly FNCS/Arena splits, one active Chapter Finale build online, and
  `/season advance` / `/season extend <days>`.
- Cosmetic lock enforcement in Online Multiplayer with Offline Local bypass,
  shared between Rust and C++.
- Cosmetic sprite pipeline with extraction rewards, mastery cosmetics, signed
  pack verification, and the C++ `SpriteSystem` runtime.
- Wired C++ safety hooks and host tests for pointer checks, rate limits,
  cosmetic policy, SafeInvoker, and ServerValidator.
- Workspace version `1.1.0`, refreshed site pages, and new release notes.

### v1.0

- Offline and online multiplayer parity with locker persistence.
- Deterministic UTC Item Shop rotations and profile vaults.
- XMPP presence, friends, parties, and profile refresh notifications.
- Reflected RPC argument parsing and hub-connected XMPP sessions.
- Per-platform launcher auto-updates from GitHub releases.
- AI bots, NPCs, and multi-era gameplay support.
- Zero-dependency static `/MT` Windows binaries for clean machines.
- Versioned SQLite migrations with automatic pre-migration backups.
- Clean-machine startup creates `ProjectR.toml`, `config/eras.toml`, and
  `ProjectR_Data/projectr.db` on first run.

See `TROUBLESHOOTING.md` for setup help and `LAUNCH_ANNOUNCEMENT.md` for the
public launch post.
