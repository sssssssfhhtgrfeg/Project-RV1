# Project R — Shield Hardening Update (v1.2.0)

## What's new

- **Live shield checks wired** — `gameserver_net.cpp` now runs both the legacy `ServerShield` and the new `ProjectR::Shield::ServerValidator` on live movement and fire packets. The first movement packet after Hello sets the join baseline, rejected movement keeps the last valid position, and rejected fire is never broadcast.
- **Respawn bypass closed** — removed the `dist > 20000` auto-allow rule from `ServerShield::ValidatePlayerMovement`. `ReplicateRespawn` now requires a connected and authorized player, ignores client-supplied coordinates, spawns at the server location `(0, 0, 2500)`, and syncs the live validator. `ApproveRespawn` is a one-shot, short-lived approval for legitimate respawn teleports.
- **Anticheat host tests** — new `project-r-gameserver/tests/anticheat_test.cpp` covers platform detection, translation-layer whitelists, frame normalization, normal/speed/NaN/>20k movement rejection, one-shot respawn approvals, fire rate, admin whitelist/revoke, signed session tokens, heartbeat flags, and `PROJECTR_ANTICHEAT_ENABLED=0`. Added to CMake and Linux CI.
- **Windows C++ CI** — new `.github/workflows/windows-cpp.yml` runs MSVC host tests, builds `ProjectR_GS.dll` and `ProjectR-E2E.exe` with MSBuild, and checks all 47 `ProjectR_GS_*` exports. Existing `windows-build.yml` and Linux cross-compile checks now match 47 exports.
- **README and sites refresh** — full README rewrite with every platform, hardware type, system, endpoint, check command, and release note. Landing pages, multiplayer site, and portal badge updated to v1.2.
- **Follow-up ideas** — see `docs/FOLLOW-UPS.md` for gameserver integration tests, signed respawn tickets, admin shield feed, translation-layer regression matrix, and more.
- **Version** — workspace bumped to `1.2.0`.

## Easy Windows install

1. Download **ProjectR-Windows-PC-Handheld.zip** below.
2. Extract the zip to a folder you can write to.
3. Run `Install-ProjectR-Prereqs.ps1` once (VC++ / DirectX / .NET), then double-click **Install-ProjectR.bat** (or **Launch-ProjectR.bat** to run in place).
4. Open **ProjectR-Launcher.exe**, select **Windows Desktop (x64)** or **Windows Handheld**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, then click **Play Offline Session**.

## Direct downloads

- [Windows bundle (zip)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- [Windows setup exe](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Setup-Windows-x64.exe)
- [Linux / Steam Deck bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz)
- [macOS Apple Silicon bundle (M1–M6+)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip)
- [macOS Intel bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-Intel.zip)
- [Install-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat)
- [Launch-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Launch-ProjectR.bat)
- [ProjectR.toml](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR.toml)
- [WINDOWS-NOTES.md](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/WINDOWS-NOTES.md)
- [Install-ProjectR-Prereqs.ps1](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Prereqs.ps1)
- [Multiplayer Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Multiplayer-Windows.zip) — progression mode only, separate data and ports
