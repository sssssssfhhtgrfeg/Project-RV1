# Project R — Download and Play

## Easy Windows install

1. Download **ProjectR-Windows-PC-Handheld.zip** below.
2. Extract the zip to a folder you can write to.
3. Double-click **Install-ProjectR.bat** (or **Launch-ProjectR.bat** to run in place).
4. Open **ProjectR-Launcher.exe**. Select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, then click **Play Offline Session**.

## Direct downloads

- [Windows bundle (zip)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- [Install-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat)
- [Launch-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Launch-ProjectR.bat)
- [ProjectR.toml](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR.toml)
- [WINDOWS-NOTES.md](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/WINDOWS-NOTES.md)
- [All releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)

### Optional Root CA for the LAN HTTPS bridge

Local loopback play on a normal Windows PC does not need a certificate. Use these only for the LAN HTTPS bridge, a console or phone through this PC, or browser trust:

- [Install-ProjectR-Cert.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Cert.bat)
- [install-root-ca.ps1](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/install-root-ca.ps1)

Double-click `Install-ProjectR-Cert.bat`. It installs the certificate for the current Windows user with **no Administrator prompt**. Keep `ProjectR_RootCA.key` private on the host PC.

## Notes

- Project R has no anti-cheat. Anti-cheat enforcement and scans are removed.
- No game files, keys, or proprietary assets are included. Supply your own legally obtained build.
- The backend and portal bind to `127.0.0.1` by default. Keep the LAN bridge on a private network.
- Setup help: [README](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md) and [Windows build guide](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/BUILD-WINDOWS.md).
