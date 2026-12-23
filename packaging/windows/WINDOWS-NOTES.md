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
  helper), `ProjectR.toml`, `ProjectR_RootCA.crt`, and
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
- `ProjectR.toml`, `connection-plan.json`, `ProjectR_RootCA.crt`.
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

1. Double-click `Install-ProjectR-Cert.bat` in the bundle folder.
2. Click **Yes** on the UAC prompt. The script asks for Administrator rights
   because it writes to the machine certificate store.
3. The script uses `ProjectR_RootCA.crt` from the bundle. If it is missing, it
   generates one with `ProjectR-Shield.exe gen-ca ProjectR_Data\bridge`.
4. It imports the certificate into `Cert:\LocalMachine\Root` and prints the
   subject, thumbprint and expiry date.

Manual install in an Administrator PowerShell:

```powershell
Import-Certificate -FilePath .\ProjectR_RootCA.crt -CertStoreLocation Cert:\LocalMachine\Root
```

Install for the current user only (no UAC prompt):

```powershell
powershell -ExecutionPolicy Bypass -File .\install-root-ca.ps1 -Scope CurrentUser
```

Check or remove the certificate later:

```powershell
Get-ChildItem Cert:\LocalMachine\Root | Where-Object { $_.Subject -like '*ProjectR*' }
Get-ChildItem Cert:\LocalMachine\Root | Where-Object { $_.Subject -like '*ProjectR*' } | Remove-Item
```

Keep `ProjectR_RootCA.key` private on the host PC. Never copy that key to
another PC or include it in a zip.

## Handhelds

The launcher and game server auto-scale for low-power handhelds:

- `PROJECTR_PERF_PROFILE=auto` selects the profile from CPU count and connected
  client platforms.
- Dynamic UDP ports start at 7777 for custom matches.
- No anti-cheat checks run, so vendor overlays (Armoury Crate, Legion Zone,
  MSI Center, Steam overlay, Xbox Game Bar) work without restrictions.

## Admin dashboard

Project R has no anti-cheat engine. The admin dashboard has manual moderation bans, crash reports, replays, grants, events, shop and quests.

Open `http://127.0.0.1:3553/admin`. The bearer token comes from the
`PROJECTR_ADMIN_TOKEN` environment variable, or from the backend's first-start
log line (`pr_admin_...`) when the variable is not set.
