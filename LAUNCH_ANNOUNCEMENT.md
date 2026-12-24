# Project R v1.0 is LIVE!

Project R (RV1) v1.0 is officially live. After a long preservation build, the
first public release is ready for testers.

## Play across eras

Project R v1.0 supports **Chapter 1 (`v1.7.2+`) through Chapter 6/7+
(`v31.40+`)**, with **`v12.41` / Chapter 2 Season 3** as the flagship
full-match benchmark. Dynamic UE4/UE5 runtime reflection adapts to each build
era, with exact ranges defined in `eras.toml`.

## What is in v1.0

- **Offline & Online Multiplayer** with shared gameplay code and locker
  persistence.
- **Deterministic UTC Item Shop rotations** and persistent profiles.
- **XMPP presence**, friends, parties, and live profile refresh.
- **AI bots and NPCs** for fuller matches.
- **Dynamic UE4/UE5 reflection** across legacy and modern builds.
- **Zero-dependency static `/MT` Windows binaries** for clean machines.
- **SQLite WAL backend** with versioned migrations and pre-migration backups.
- **Crash diagnostics** with minidump and last-32 `UFunction` traces.

## Quickstart (3 steps)

1. **Extract** `ProjectR-v1.0-win64.zip` to a clean folder (for example
   `C:\ProjectR\`).
2. **Add a Windows Defender exclusion** for that folder before running so
   `ProjectR_Hook.dll` and `ProjectR_GS.dll` are not quarantined.
3. **Configure and run:** copy `ProjectR.example.toml` to `ProjectR.toml`, set
   your Fortnite build folder and options, check your era in `eras.toml`, then
   run `project-r-launcher.exe`.

Bring your own legally obtained game files. Project R is a free, non-commercial
preservation project and is not affiliated with Epic Games.

## Bug reports

Post in **#bug-reports** with:

- Exact Fortnite build version (for example `v8.51`, `v12.41`, `v31.40`)
- Mode: Offline or Online Multiplayer
- Steps to reproduce
- Your crash bundle from `ProjectR/crashes/` (minidump + last-32 `UFunction`
  trace)

Remove tokens, IPs, and personal paths from logs before posting. Let's make
v1.0 a strong baseline. Happy testing!
