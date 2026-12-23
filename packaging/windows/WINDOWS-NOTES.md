# Project R — Windows PC & Handheld Bundle (x86_64)

Covers desktop PCs, gaming laptops, and Windows handhelds (ROG Ally, Legion Go,
MSI Claw).

## Files

- `Launch-ProjectR.bat` — sets `PROJECTR_PERF_PROFILE=auto`, starts
  `ProjectR-Backend.exe` in the background (when present), then starts
  `ProjectR-Launcher.exe`.
- `ProjectR-Backend.exe` — Rust backend (HTTP 3551, XMPP 3552, admin 3553).
- `ProjectR-Bot.exe` — optional Discord bot.
- `ProjectR-Launcher.exe` — desktop launcher (DLL injection, account login,
  build detection, updater).
- `ProjectR-Shield.exe` — config check, Root CA generator, connection plans.
- `ProjectR_Hook.dll`, `ProjectR_GS.dll` — native hook DLL and game server DLL.
  These are MSVC builds from `project-r-hook` and `project-r-gameserver`. If
  they are missing from the bundle, build them with Visual Studio (v143) or
  copy them into `release_bin/` and rerun the packaging script.
- `ProjectR.toml`, `projectr_anticheat.toml`, `connection-plan.json`,
  `ProjectR_RootCA.crt`.

## Run

1. Extract the zip to a writable folder.
2. Run `Launch-ProjectR.bat`.
3. The launcher starts the backend and injects `ProjectR_Hook.dll` and
   `ProjectR_GS.dll` into the game client when it starts a session.

## Handhelds

The launcher and game server auto-scale for low-power handhelds:

- `PROJECTR_PERF_PROFILE=auto` selects the profile from CPU count and connected
  client platforms.
- Dynamic UDP ports start at 7777 for custom matches.
- Vendor overlays (Armoury Crate, Legion Zone, MSI Center, Steam overlay, Xbox
  Game Bar) are whitelisted by ProjectR-Shield.

## Admin dashboard

Open `http://127.0.0.1:3553/admin`. The bearer token comes from the
`PROJECTR_ADMIN_TOKEN` environment variable, or from the backend's first-start
log line when the variable is not set.
