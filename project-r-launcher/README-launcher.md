# Project R Launcher (`ProjectR-Launcher`)

Desktop launcher for Project R. Built with Rust and `eframe`/`egui`.

## Tabs

| Tab | Purpose |
| --- | --- |
| Play & Setup | Pick a season preset (OT1 – v44.10), build folder, target device, playlist, bot fill, launch a session, and check for launcher updates. |
| Account | Register or log in a local account on the Rust backend, and update your custom display name. |
| Admin Locker | Progression mode, Golden Peely / 8-Ball levels, V-Bucks, refund tickets and cosmetic grants (uses the admin API on `127.0.0.1:3553`). |
| ProjectR-ShopAI | Load today's Item Shop catalog and force a rotation (automatic shop changes daily at 8 PM local time). |
| Backport Studio | Runs `project-r-backporter` against a retail `Paks` folder. |
| Security (Shield) | Admin token check, loopback/port status, and cross-platform anti-cheat. Only cheat signals flag; no platform or hardware blocks. |

## Build folder detection

`Scan for Builds` scans the folder currently typed in **Build Folder**, plus the default roots:

- `C:\Games` and `C:\Fortnite` on Windows
- `./builds`, the current folder, and `~/Games` when they exist

It checks the direct children of each root (one level). A folder is a build when it contains `FortniteGame/FortniteGame.uproject`, `FortniteGame/Content/Paks`, `FortniteGame/Binaries/Mac`, or a `FortniteGame/Binaries/Win64/*Fortnite*Shipping*.exe` file. The version is read from the folder path or folder name (`Fortnite_44.10`, `Fortnite OT6.5`, `v12.61`, `Fortnite_3.5_Ch1S3`, ...) and must be in the supported range (`OT1` through `44.10`). Pick a detected build from the list to set **Build Folder**, **Target Season** and **Version**.

## Session launch

`Play Offline Session` starts the backend (`ProjectR-Backend`), the Discord bot (`ProjectR-Bot`), and the client executable. Client launch arguments include:

- `-AUTH_LOGIN=<account ID>` when an account is logged in (otherwise the default offline login)
- `-saveddirsuffix=ProjectR` (isolated save profile)
- `-projectr-playlist=<playlist>`, `-projectr-bots=<n>`, `-projectr-tickrate=<hz>`, `-projectr-version=<version>`
- `-AUTH_TYPE=epic`, `-epicportal`, `-skippatchcheck`, `-nossl`, `-NOSSLPINNING`

On Windows the launcher injects `ProjectR_Hook.dll` and, when enabled, `ProjectR_GS.dll` into the client process. The status bar reports each DLL as injected, missing, or failed. On other operating systems the injection step is skipped and the status says so.

If an account is logged in, the launcher passes its account ID as `-AUTH_LOGIN=<account ID>` so the backend maps that client to the matching account and vault. `PROJECTR_ACCOUNT_ID` is also set for compatibility. Without a login, the default offline login is used. Each account stores its own custom display name; the same 3–32 ASCII character rule applies in offline and online multiplayer, and brackets such as `[EPIC]` are rejected for every account.

## Account API contract

The Account tab sends JSON over HTTP to the backend URL (default `http://127.0.0.1:3551`, only `http://` is supported by the launcher's local client).

`POST /api/projectr/accounts/register`

```json
{ "accountId": "PlayerOne", "displayName": "Player One", "password": "secret" }
```

Response (200): JSON with `accountId` and `displayName`.

`POST /api/projectr/accounts/login`

```json
{ "accountId": "PlayerOne", "password": "secret" }
```

Response (200): JSON with `accountId`, `displayName`, `sessionToken` and `vbucks`.

`POST /api/projectr/accounts/display-name`

```json
{ "accountId": "PlayerOne", "password": "secret", "displayName": "Player One" }
```

The launcher can also send `Authorization: Bearer <sessionToken>` with `{ "displayName": "Player One" }`. Display names use 3–32 ASCII letters, digits, spaces, `_`, `-`, and `.`; brackets and `[EPIC]` tags are rejected for all accounts. Legacy tags are removed. The updated name is sent to the game server roster and XMPP profile refresh.

The password field is masked in the UI. The password is sent only to the configured backend URL and is never stored by the launcher.

## Auto-updater

The **Updates** section in Play & Setup reads the manifest URL from `PROJECTR_UPDATE_MANIFEST_URL` (default `http://127.0.0.1:3551/api/projectr/updates/manifest`). The field can be edited before checking.

Manifest JSON:

```json
{
  "version": "0.32.0",
  "notes": "Release notes",
  "url": "https://example.invalid/ProjectR-Launcher.exe",
  "sha256": "<hex sha256 of the file>"
}
```

- Versions are compared as dotted numbers (`0.32.0` is newer than `0.31.40`).
- Manifest and download URLs may be `http://` or `https://`.
- `Download & Install` saves the file as `ProjectR-Launcher.update` next to the launcher and verifies SHA-256 when the manifest provides one. A mismatch deletes nothing and returns an error.
- On Windows, a `cmd` helper waits for the launcher process to exit, replaces the executable and restarts it. On other platforms the file is staged and the message shows its path.

## Standalone verification

```
ProjectR-Launcher --mock-verify
```

Runs `verify.rs` against the backend (starts `ProjectR-Backend` from the same folder when it is not already running). It checks profiles, Locker V4, ShopAI purchase + refund, admin API, match reward, seasons and boot endpoints. The GUI is not started in this mode.
