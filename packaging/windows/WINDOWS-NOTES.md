# Project R — Windows PC & Handheld Bundle (x86_64)

Covers desktop PCs, gaming laptops, and Windows handhelds (ROG Ally, Legion Go,
MSI Claw).

## Quick start

1. Extract `ProjectR-Windows-PC-Handheld.zip` to a writable folder.
2. Double-click **`Install-ProjectR.bat`**. It copies Project R to
   `%LOCALAPPDATA%\Programs\Project R`, adds Desktop and Start Menu shortcuts,
   and starts the launcher. To run without installing, double-click
   **`Launch-ProjectR.bat`** instead.
3. In the launcher: click **Browse** and pick your Fortnite build folder →
   **Auto-Detect Version** → keep Target Device **Windows Desktop (x64)** (or
   **Windows Handheld**) → **Prepare & Clone Client** → pick a playlist →
   **Play Offline Session**. Right-click the launcher and choose **Run as
   administrator** if DLL injection or port binding fails.

## Check the bundle first

- Open `README-BUNDLE.txt`. Every `NOT INCLUDED` line names a file that is
  missing from this zip.
- A zip built on Linux has **no `.exe` or `.dll` files**. `Launch-ProjectR.bat`
  then stops and tells you what is missing.
- Build the Windows files on Windows from the repository root:
  ```powershell
  cargo build --release --workspace
  msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
  powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust -LanIp 192.168.1.50
  ```
  Then extract the new `dist\ProjectR-Windows-PC-Handheld.zip`.
- Files the bundle should contain: `ProjectR-Launcher.exe`,
  `ProjectR-Backend.exe`, `ProjectR-Bot.exe`, `ProjectR-Shield.exe`,
  `ProjectR_Hook.dll` (Rust cdylib from `project-r-hook`),
  `ProjectR_GS.dll` (MSVC, from `project-r-gameserver`), `ProjectR-E2E.exe`
  (optional test runner), `project-r-backporter.exe` (optional Backport Studio
  helper), `ProjectR.toml`, `projectr_anticheat.toml`, `ProjectR_RootCA.crt`, and
  `connection-plan.json`.

## Files

- `Install-ProjectR.bat` — installs the folder to your user profile, makes
  shortcuts, and starts the launcher.
- `Launch-ProjectR.bat` — sets `PROJECTR_PERF_PROFILE=auto`, checks for
  `ProjectR-Backend.exe`, starts it in the background, waits one second, then
  starts `ProjectR-Launcher.exe`.
- `Install-ProjectR-Cert.bat` and `install-root-ca.ps1` — optional one-click
  installer that trusts `ProjectR_RootCA.crt` for the LAN HTTPS bridge.
- `ProjectR-Backend.exe` — Rust backend (HTTP 3551, XMPP 3552, admin 3553).
- `ProjectR-Bot.exe` — optional Discord bot. Set `DISCORD_BOT_TOKEN` before
  starting it to enable the 20 slash commands.
- `ProjectR-Launcher.exe` — desktop launcher (build prep, DLL injection,
  account login, admin tools, updater).
- `ProjectR-Shield.exe` — Root CA generator, connection plans, diagnostics.
- `ProjectR_Hook.dll`, `ProjectR_GS.dll` — native hook DLL (Rust) and game
  server DLL (C++). The launcher injects both into `ProjectRClient-Win64-Shipping.exe`
  when a session starts.
- `ProjectR.toml`, `projectr_anticheat.toml`, `connection-plan.json`, `ProjectR_RootCA.crt`.
- `README-BUNDLE.txt` — exact list of what this zip contains.

## Self-test (optional)

From the folder that holds the `.exe` files:

```powershell
.\ProjectR-E2E.exe --e2e-test --offline
.\ProjectR-Launcher.exe --mock-verify
```

`--mock-verify` loads `ProjectR_Hook.dll` (checks `ProjectR_Hook_VerifyExports`
and `ProjectR_Hook_GetTargetUrl`), starts `ProjectR-Backend.exe`, checks the
profile, shop, admin, reward, season, and bot endpoints, then stops the backend.

## Optional: install the Root CA on Windows

Local loopback play does not need the Root CA. Install it only if you use the
LAN HTTPS bridge, a console or phone through this PC, or a browser with the
local certificate.

1. Double-click `Install-ProjectR-Cert.bat` in the bundle folder. It installs
   for the current Windows user with **no Administrator prompt**.
2. The script uses `ProjectR_RootCA.crt` from the bundle. If it is missing, it
   generates one with `ProjectR-Shield.exe gen-ca ProjectR_Data\bridge`.
3. It imports the certificate into `Cert:\CurrentUser\Root` and prints the
   subject, thumbprint and expiry date.

Manual install for the current user:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-root-ca.ps1
```

For all users, run this in a PowerShell window that is already Administrator:

```powershell
Import-Certificate -FilePath .\ProjectR_RootCA.crt -CertStoreLocation Cert:\LocalMachine\Root
```

Check or remove the certificate later (use `Cert:\LocalMachine\Root` for all users):

```powershell
Get-ChildItem Cert:\CurrentUser\Root | Where-Object { $_.Subject -like '*ProjectR*' }
Get-ChildItem Cert:\CurrentUser\Root | Where-Object { $_.Subject -like '*ProjectR*' } | Remove-Item
```

Keep `ProjectR_RootCA.key` private on the host PC. Never copy that key to
another PC or include it in a zip.

## Handhelds

The launcher and game server auto-scale for low-power handhelds:

- `PROJECTR_PERF_PROFILE=auto` selects the profile from CPU count and connected
  client platforms.
- Dynamic UDP ports start at 7777 for custom matches.
- Anti-cheat never blocks handheld hardware or vendor overlays (Armoury Crate,
  Legion Zone, MSI Center, Steam overlay, Xbox Game Bar). It only checks cheat
  signals: injected cheat modules, impossible movement/fire-rate/packet or
  inventory changes, forged session tokens, and bans. Disable it with
  `enabled = false` in `projectr_anticheat.toml` or `PROJECTR_ANTICHEAT_ENABLED=0`.

## Anti-cheat and admin dashboard

Anti-cheat is enabled by default in `ProjectR.toml` `[anticheat]` and `projectr_anticheat.toml`. It works on Windows PC, handhelds, Linux/Wine, Apple Silicon, virtual machines, consoles, and mobile. It never blocks a platform, OS, hardware, VM/hypervisor, or translation layer; it only flags cheat modules and server-side cheat signals. Check the rules with `ProjectR-Shield.exe verify-config projectr_anticheat.toml`. The admin dashboard at `http://127.0.0.1:3553/admin` has the Anti-Cheat tab (heartbeats and suspicion scores), manual bans, crash reports, replays, grants, events, shop, and quests.

Open `http://127.0.0.1:3553/admin`. The bearer token comes from the
`PROJECTR_ADMIN_TOKEN` environment variable, or from the backend's first-start
log line (`pr_admin_...`) when the variable is not set.

## MSVC build, DirectX, and .NET

- Build the C++ DLLs on Windows with Visual Studio Build Tools 2022 (`Desktop development with C++`, MSVC v143, Windows 10/11 SDK): open **Developer PowerShell for VS 2022**, then run `msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64`. `ProjectR_Hook.dll` and the launcher/backend/bot/shield are Rust crates; build them with `cargo build --release --workspace`.
- Full copy-paste steps are in `BUILD-WINDOWS.md` section 9.
- `Install-ProjectR-Prereqs.ps1` checks or installs the Microsoft VC++ x64 runtime, .NET Desktop Runtime 10, and DirectX End-User Runtime through `winget`. Pass `-CheckOnly` to inspect without installing.
- `project-r-backporter.exe` is published as a self-contained single-file .NET app, so Backport Studio runs without a separate .NET install. Older Fortnite builds may still need the legacy DirectX runtime DLLs.
- GitHub Actions builds the Windows MSVC binaries on `windows-latest`; Linux and macOS runners now build only their own bundles (`PROJECTR_BUNDLES_ONLY=linux` / `macos`), so the same bundle is not built three times.
