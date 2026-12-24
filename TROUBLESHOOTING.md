# Project Rv1 — Troubleshooting & Setup Guide (`V.01.20`)

Having a hiccup? Here are the quick fixes for the most common issues on Windows, Mac, Linux, Chromebook, and consoles.

---

## 1. Windows Defender / SmartScreen Warning (`ProjectR_Hook.dll` & `ProjectR_GS.dll`)

Custom in-process DLL hooks are routinely flagged as false positives by antivirus software on first download.

### Verify File Integrity (SHA-256)
Before launching, compare your downloaded files against `SHA256SUMS.txt` from the official GitHub Release:
```powershell
Get-FileHash .\ProjectR-Windows-x64.zip -Algorithm SHA256
Get-FileHash .\ProjectR_Hook.dll -Algorithm SHA256
Get-FileHash .\ProjectR_GS.dll -Algorithm SHA256
```

### Add a Folder Exclusion in Windows Security
1. Open **Start** -> **Windows Security** -> **Virus & threat protection**.
2. Click **Manage settings** under *Virus & threat protection settings*.
3. Scroll to **Exclusions** -> **Add or remove exclusions**.
4. Click **Add an exclusion** -> **Folder** and select your Project Rv1 folder (e.g. `C:\ProjectR\`).

### Static Runtime (`/MT`)
`ProjectR_GS.dll` is configured for static CRT linking (`/MT` in Release, `/MTd` in Debug) so clean Windows installs do not need a separate Visual C++ Redistributable download. If `runtime_diagnostics.json` cannot be written next to the game executable, it automatically falls back to `%LOCALAPPDATA%\ProjectR\runtime_diagnostics.json`.

---

## 2. Offline vs. Online Multiplayer Database Isolation

Project Rv1 stores account data in an embedded single-writer ACID database (`redb`), never opened directly by the web portal:
- **Offline Single-Player** (`mode = "offline_single_player"`): writes to `ProjectR_Data/offline_vault.redb`.
- **Online Multiplayer / LAN** (`mode = "online_multiplayer"`): writes to `ProjectR_Data/online_vault.redb`.

Switching modes in `ProjectR.toml` automatically keeps both vaults strictly separated.

---

## 3. Chromebook (ChromeOS Linux / Crostini) & Linux / Steam Deck

1. On Chromebook: open **Settings** -> **Advanced** -> **Developers** -> turn on **Linux development environment (Crostini)**.
2. Extract `ProjectR-Linux-x64.tar.gz` and run:
   ```bash
   chmod +x install-projectr.sh
   ./install-projectr.sh
   ```
3. To run Windows (`.exe`) Fortnite builds on Linux or x86_64 Chromebooks, install Wine or Proton:
   ```bash
   sudo apt update && sudo apt install -y wine
   ```
   The launcher detects `proton` / `wine` / `wine64` automatically and sets `WINEDLLOVERRIDES="winhttp=n,b"`.
4. On ARM Chromebooks, use the Android client or connect to a host PC/Mac over LAN bridge.

---

## 4. Jailbroken PS5 (`CE-100028-1` `.pkg` Error)

Native PS5 builds fail if repacked as `.pkg`. Use the loose-folder method instead:
1. Enable `etaHEN` + `kstuff` on your PS5.
2. Copy your unpacked build + exported `DefaultEngine.ini` to `/data/games/ProjectR/` (FTP) or `/mnt/usb0/ProjectR/` (exFAT USB).
3. Scan and launch via **Itemzflow** while your host PC/Mac runs the backend on your private LAN IP.

---

## 5. Discord OAuth2 Redirect URIs & Environment Variables

Copy `.env.example` to `.env` and `ProjectR.example.toml` to `ProjectR.toml` (never commit either file — both are ignored by `.gitignore`).

If you rotate your Discord OAuth2 secret or change domains/ports, add the exact matching Redirect URI in the **Discord Developer Portal -> OAuth2 -> Redirects**:
- **Local Portal:** `http://127.0.0.1:3000/api/auth/discord/callback`
- **Production Portal:** `<YOUR_APP_URL>/api/auth/discord/callback`

Optional environment variables:
- `DISCORD_BOT_TOKEN` — enables slash commands and live Gateway presence.
- `PROJECTR_ADMIN_SECRET` — enables shared-secret verification on protected backend operations.
- `PROJECTR_HOST` / `PROJECTR_HTTP_PORT` / `PROJECTR_XMPP_PORT` — overrides default loopback endpoints (`127.0.0.1`, `3551`, `3552`).
- `PROJECTR_AES_KEY` — optional AES key for `project-r-backporter` (or pass `--aes-key`).

---

## 6. Scrubbing Old Git History (If You Ever Committed Secrets)

If you have a local `.git` repository where `ProjectR.toml`, `.env`, `*.db*`, tokens, or AES keys were committed in the past, adding them to `.gitignore` only stops *future* commits. Scrub history with:
```bash
pip install git-filter-repo
git filter-repo --invert-paths --path ProjectR.toml --path .env --path-glob '*.db*'
git push --force --all
git push --force --tags
```
Then rotate any Discord tokens or OAuth2 client secrets that were previously exposed.
