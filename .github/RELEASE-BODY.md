# Project R — Download and Play

## Easy Windows install

1. Download **ProjectR-Windows-PC-Handheld.zip** below.
2. Extract the zip to a folder you can write to.
3. Double-click **Install-ProjectR.bat** (or **Launch-ProjectR.bat** to run in place).
4. Open **ProjectR-Launcher.exe**. Select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, then click **Play Offline Session**.

## Direct downloads

- [Windows bundle (zip)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- [Windows setup exe](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Setup-Windows-x64.exe)
- [Linux / Steam Deck bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz)
- [macOS Apple Silicon bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip)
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

## Platform guides

Every platform tutorial is in the [website platform hub](https://project-r-b6qqdc.freebuff.site/#platforms) and the [README](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md#platform-tutorials):

- **Windows PC / laptop** — extract the zip, run `Install-ProjectR.bat`, then Play Offline Session in the launcher.
- **Windows handheld** (ROG Ally, Legion Go, MSI Claw) — same zip; choose Windows Handheld for the 30 Hz tier.
- **Linux / Steam Deck** — extract the `.tar.gz`, run `./install-projectr.sh`, then launch through Proton/Wine.
- **Apple Silicon Mac** — extract the zip, run `./Install-ProjectR.command`, patch the bottle, then `./launch-crossover.sh`.
- **Virtual machine** — give the VM 3D acceleration and 4 GB RAM, choose Virtual Machine, and use a bridged/host-only private adapter.
- **Xbox Dev Mode, PS4/PS5, iOS, Android/Chromebook** — use the console/mobile bundle on the private LAN bridge and follow its guide.

**Play with friends:** solo offline play works now. Real two-player Fortnite sessions are experimental and not verified yet. See the README friends section for the private-LAN setup, ports, and limits.

## Notes

- **Anti-cheat is enabled by default for every platform and hardware**, including Linux/Steam Deck, Apple Silicon, virtual machines, consoles, and mobile. It checks injected cheat modules, impossible movement/fire-rate/packet/inventory changes, forged session tokens, and bans. It **never blocks** an OS, hardware, platform, handheld overlay, Wine/Proton, CrossOver/GPTK, jailbreak, or VM/hypervisor. Configure it in `ProjectR.toml` `[anticheat]` and `projectr_anticheat.toml`; disable with `enabled = false` or `PROJECTR_ANTICHEAT_ENABLED=0`. Live in-game enforcement is not tested yet.
- No game files, keys, or proprietary assets are included. Supply your own legally obtained build.
- The backend and portal bind to `127.0.0.1` by default. Keep the LAN bridge on a private network.
- Setup help: [README](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md) and [Windows build guide](https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/BUILD-WINDOWS.md).
