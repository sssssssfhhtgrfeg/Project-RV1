# Project R v1.0 Troubleshooting

## Issue 1: "DLL Missing" or blocked injection on launch

Windows Defender may quarantine `ProjectR_Hook.dll` or `ProjectR_GS.dll`.

1. Open **Windows Security > Virus & threat protection > Protection history**.
2. Restore the quarantined DLL if it is listed.
3. Open **Manage settings > Exclusions > Add or remove exclusions > Add an
   exclusion > Folder** and add your Project R folder (for example
   `C:\ProjectR`).
4. Re-extract `ProjectR-v1.0-win64.zip` into that folder and launch again.

If a DLL disappears before injection, the launcher reports that it is likely
quarantined. Do not use UPX or packed replacements; use the clean release
binaries.

## Issue 2: Crash on startup or missing `oo2core`

Project R does not bundle proprietary Oodle DLLs. Copy the matching
`oo2core_*_win64.dll` from your own game installation into:

`FortniteGame\Binaries\Win64\`

Make sure the DLL matches your Fortnite build version. Check that no
`oo2core` file was renamed or blocked by security software.

## Issue 3: Port conflicts and multiplayer hosting

Project R uses local HTTP/WebSocket ports. If hosting LAN or online games,
check that these ports are free and allowed through Windows Firewall on
Private networks:

- `80` and `443`: optional LAN DNS/HTTPS bridge only when enabled.
- `3551`: backend HTTP/EOS API.
- `3552`: XMPP WebSocket.
- `3553`: loopback admin API (do not expose to the internet).
- `8443`: optional HTTPS bridge/listener when configured.
- `7777` and `7777-7787` UDP: game server and match instances.

Stop other web servers or change the ports in `ProjectR.toml` if there is a
conflict. Allow only trusted networks; never expose the admin API publicly.

## Issue 4: Build-specific and era quirks

- Chapter 1 and Chapter 2 builds are the recommended baseline for full
  bot/match stability. **`v12.41` (C2S3)** is the flagship benchmark and uses
  the `legacy` rule (`min = "0.0"`, `max = "14.0"`).
- Chapter 2 builds from `v14.00` use the `mid` rule (`14.0–28.0`), which adds
  `FNamePool`, locker slots, IoStore, and extra cosmetic categories.
- Modern UE5 builds (`v31.40+`): `modern` covers `28.0–32.10` (`FProperty` and
  LWC vectors); `modern_kicks` covers `32.10+` with shoes and open-ended
  future builds. Check `config/eras.toml` (or packaged `eras.toml`) and match
  your exact client version before reporting an issue.
- If reflection fails on a new build, check the launcher/backend log for the
  `ProcessEvent` hook state. It logs `VERIFIED` after three distinct
  `UFunction` names, or a warning after the startup window.

## Bug & Crash Reporting Guide

When reporting a bug or crash, include:

1. Exact Fortnite build version (for example `v8.51`, `v12.41`, or `v31.40`).
2. Mode: **Offline** or **Online Multiplayer**.
3. Steps to reproduce and what you expected to happen.
4. The crash bundle from `ProjectR/crashes/`. The bundle contains the minidump
   and the ordered trace of the last 32 `UFunction` calls. If your build also
   wrote logs under `logs/`, attach the newest `crash_*.txt` and `.dmp` files.
5. Do not attach `ProjectR.toml` with live tokens, wallet keys, or private IPs.
   Remove credentials before sharing.

Attach one archive per report. Reports without build version, mode, and crash
bundle are much harder to diagnose.
