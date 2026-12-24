# Project R v1.0

Project R (RV1) is a fan-made, non-commercial preservation project for running
old Fortnite builds on your own machine. Bring your own legally obtained game
files. No game files, keys, binaries, or proprietary assets are included.

## Overview

Project R v1.0 supports multi-era play from Chapter 1 through Chapter 6/7+
builds (configurable up to v44.10+). Offline and online multiplayer share the
same backend and game-server code. The backend uses a single-writer SQLite WAL
database. The game server and hook use dynamic UE4/UE5 runtime reflection,
signature scanning, guarded pointer checks, and crash-trace diagnostics.

## Supported Build Versions & Eras

The table lists the build families and the exact rule boundaries in
`config/eras.toml` (packaged as `eras.toml`). Version ranges are `[min, max)`.
The overall supported version string is OT1 through v44.10.

| Build family | `eras.toml` rule(s) and exact range | Capabilities |
| --- | --- | --- |
| **Chapter 1** (`v1.7.2` – `v10.40`; e.g. `v3.5`, `v7.40`, `v8.51`) | `legacy`: `min = "0.0"`, `max = "14.0"` | Classic UE4 era: lobby, locker, building, and core match flow. Base cosmetic categories. |
| **Chapter 2** (`v11.00` – `v18.40`; benchmark `v12.41` / C2S3) | `legacy` up to `< 14.0` (including `v12.41`); `mid`: `min = "14.0"`, `max = "28.0"` | Gold-standard stability: full match loop, AI bots/NPCs, building, and multiplayer. `mid` adds Emoji/Spray/Toy, locker slot, IoStore, SSL-pin bypass, and `FNamePool`. |
| **Chapter 3 & Chapter 4** (`v19.00` – `v26.30`) | `mid`: `min = "14.0"`, `max = "28.0"` | Early UE5 transition: dynamic reflection, locker, and lobby/match support via `eras.toml`. |
| **Chapter 5, Chapter 6 & Chapter 7+** (`v27.00` – `v31.40+`, up to `v44.10+`) | `mid` for `27.00–< 28.0`; `modern`: `min = "28.0"`, `max = "32.10"`; `modern_kicks`: `min = "32.10"` (open-ended) | Modern UE5 builds: dynamic `UObject`/`UFunction` resolution, modern locker/shop parity, crash-trace diagnostics. `modern` adds `FProperty` and LWC vectors; `modern_kicks` adds shoes and remains open for future builds. |

All rules share `default_playlist = "Playlist_DefaultSolo"`. To verify a build,
parse its version against `config/eras.toml` (or the packaged `eras.toml`) before
launching.

## Windows Quickstart

1. Extract `ProjectR-v1.0-win64.zip` to a clean directory, for example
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
- **portal**: React/TypeScript local web portal and admin views.

## Release Notes for v1.0

- Offline and online multiplayer parity with locker persistence.
- Deterministic UTC Item Shop rotations and profile vaults.
- XMPP presence, friends, parties, and profile refresh notifications.
- AI bots, NPCs, and multi-era gameplay support.
- Zero-dependency static `/MT` Windows binaries for clean machines.
- Versioned SQLite migrations with automatic pre-migration backups.
- Clean-machine startup creates `ProjectR.toml`, `config/eras.toml`, and
  `ProjectR_Data/projectr.db` on first run.

See `TROUBLESHOOTING.md` for setup help and `LAUNCH_ANNOUNCEMENT.md` for the
public launch post.
