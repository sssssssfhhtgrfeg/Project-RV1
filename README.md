<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0f6b43,50:d9a326,100:b91c1c&height=190&section=header&text=Project%20R&fontSize=72&fontColor=fff7dd&animation=fadeIn&fontAlignY=38&desc=Offline%20Fortnite%20preservation%20%E2%80%A2%20OT1%20%E2%86%92%20v44.10%2B&descAlignY=60&descSize=17" alt="Project R" />

[![Typing SVG](https://readme-typing-svg.demolab.com?font=JetBrains+Mono&weight=700&size=22&duration=2600&pause=900&color=F6C453&center=true&vCenter=true&width=760&lines=Run+old+Fortnite+builds+offline.;Locker+studio.+Item+shop.+Sandbox+commands.;OT1+to+v44.10%2C+era-aware+lockers.;12.41+Multiplayer+%E2%80%94+Late+January+2027.)](https://project-r-b6qqdc.freebuff.site)

[![Site](https://img.shields.io/badge/Site-Project%20R%20Holiday-0f6b43?style=for-the-badge&logo=googlechrome&logoColor=white)](https://project-r-b6qqdc.freebuff.site)
[![Releases](https://img.shields.io/badge/Releases-Download-d9a326?style=for-the-badge&logo=github&logoColor=white)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.gg/EU5dTS8aTf)
[![FortForge](https://img.shields.io/badge/Built%20with-FortForge-b91c1c?style=for-the-badge&logo=forgejo&logoColor=white)](https://fortforge.co.uk)

![Windows](https://img.shields.io/badge/Windows-Visual%20Studio%20MSVC-0078D6?style=for-the-badge&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-Steam%20Deck%20%2F%20Proton-FCC624?style=for-the-badge&logo=linux&logoColor=black)
![macOS](https://img.shields.io/badge/macOS-Intel%20%2B%20Apple%20Silicon%20M1--M6%2B-000000?style=for-the-badge&logo=apple&logoColor=white)
![Vibes](https://img.shields.io/badge/vibes-festive%20%26%20immaculate-34d399?style=for-the-badge&logo=christmas%20tree&logoColor=white)

</div>

> **Fan-made, non-commercial, educational preservation project.** Not affiliated with or endorsed by Epic Games or any console vendor. No game files, keys, binaries, or proprietary assets are hosted here — bring your own legally obtained build. No live-service attacks or live anti-cheat bypass. See [DISCLAIMER.md](DISCLAIMER.md).

## 🎄 Holiday update — what's new

- **12.41 Multiplayer teaser** on the [Christmas-themed site](https://project-r-b6qqdc.freebuff.site) — target window **Late January 2027**, built with [FortForge](https://fortforge.co.uk). Not live-tested yet; treat it as a roadmap date.
- **Accounts and per-player profiles** — register or log in from the launcher to keep separate accounts and vaults. No login supplied still uses `ProjectR_OfflineUser`.
- **Era-aware locker** — builds from OT1 to v44.10 only get cosmetics that fit their era. Kicks start at v32.10, Sparks and vehicle cosmetics start at v28.00, and v44.10+ stays open-ended.
- **Universal hardware auto-tuning** — detects CPU, GPU, RAM, and storage, then picks a low, standard, high, or workstation profile. Try `ProjectR-Launcher.exe --hardware-report`.
- **Real shop art** — all 24 shop tiles use real fetched Fortnite cosmetic artwork, with a daily 8:00 PM rotation and custom shops.
- **Browser Locker Studio** — on the [site](https://project-r-b6qqdc.freebuff.site/#locker-studio), pick an outfit, back bling, pickaxe, glider, emote, wrap, kicks, and vehicle. Choose a style finish, set your pass level and wins, save presets in your browser, and share a code with friends. No game launch or backend needed.
- **Full cosmetic catalog, styles, and sprites** — 20,835 indexed items (20,259 released, 576 unreleased) across Outfits, Back Blings, Pickaxes, Gliders, Emotes, Wraps, Kicks, Instruments, Jam Tracks, Vehicles, and Extras. Styles include Fortnite-API variant entries plus LEGO and Fall Guys channels on matching outfits. `ProjectR-Released-Sprites.zip` ships 16,717 released cosmetic sprites, and the portal Sync button can fetch missing ones later.
- **Seasonal special packs and New Year site** — free First-Time Join Pack for new accounts (three classic cosmetics and 1,000 V-Bucks), the Christmas/Winterfest Pack (Dec 1–30 UTC, 600 V-Bucks back), and the New Year's Pack (Dec 28–Jan 7 UTC, 1,500 V-Bucks back). Packs appear in Special Offers. The site switches to the New Year theme on January 1, 2027 UTC.
- **Creative 1v1 creator, Winterfest Cabin, tournaments, and gifts** — create and share 12-digit `XXXX-XXXX-XXXX` creative island codes, claim 14 Winterfest Cabin presents, join four tournaments with leaderboards, and send gifts from the item shop catalog.
- **Discord bot** — 28 slash commands, including `/link`, `/profile`, `/pack`, `/devname`, `/news`, `/play`, and `/platform`.
- **Cloud gaming PCs** — Shadow PC, Stim.io, AirGPU, Paperspace, and other Windows cloud VMs use the VM preset. Guide: [packaging/cloud/CLOUD-GAMING-PCS.md](packaging/cloud/CLOUD-GAMING-PCS.md). Not live-tested on a cloud subscription.
- **Separate Multiplayer edition (progression only)** — own Windows installer, own Linux server installer, own data folder, own ports, and [own site](https://project-r-multiplayer-42pxnu.freebuff.site). Unlock All is disabled and old unlock-all saves convert to fresh progression saves. Offline files and saves never sync with it. See [packaging/multiplayer/MULTIPLAYER.md](packaging/multiplayer/MULTIPLAYER.md). Live two-client play is not tested yet.

## 🚀 Pick your platform

| Platform | Bundle / path | Notes |
| --- | --- | --- |
| 🪟 **Windows PC, laptop, gaming desktop** | `ProjectR-Windows-PC-Handheld.zip` | Full bundle with launcher, backend, hook, game server, configs, and install scripts. Run `Install-ProjectR-Prereqs.ps1`, then `Install-ProjectR.bat` / `Launch-ProjectR.bat`. |
| 🎮 **Handheld PCs** | Same Windows zip | ROG Ally, Legion Go, MSI Claw, Steam Deck Windows. |
| 🐧 **Linux / Steam Deck (Proton/Wine)** | `ProjectR-Linux-SteamDeck.tar.gz` | Run `install-projectr.sh` or `./launch-steamdeck.sh`. |
| 🍎 **Mac — Apple Silicon (M1–M6+)** | `ProjectR-Mac-AppleSilicon.zip` | CrossOver / GPTK / Rosetta 2; native backend and launcher included when built on macOS. |
| 🍎 **Mac — Intel** | `ProjectR-Mac-Intel.zip` | CrossOver / Wine; native backend and launcher included when built on macOS. |
| ☁️ **Cloud gaming PCs** | Windows zip inside Shadow PC, Stim.io, AirGPU, Paperspace, or another Windows cloud VM | Uses the VM preset. Keep data on the cloud PC and back up before a session reset. Guide: [packaging/cloud/CLOUD-GAMING-PCS.md](packaging/cloud/CLOUD-GAMING-PCS.md). Not live-tested. |
| 🧊 **Virtual machines** | Windows zip in guest, or host backend + guest client | Anti-cheat never blocks VMs or hypervisors. |
| 🌐 **Multiplayer edition (separate)** | `ProjectR-Multiplayer-Windows.zip` / `ProjectR-Multiplayer-Linux-Server.tar.gz` | Progression mode only. Own installer, server, data folder, ports, and [site](https://project-r-multiplayer-42pxnu.freebuff.site). Nothing syncs with offline. |
| 🕹️ **Xbox Dev Mode** | `ProjectR-Xbox-DevMode.zip` | Scripts and config bridge; no native DLL injection claimed. |
| 🎮 **PS4 / PS5 (jailbroken)** | `ProjectR-PS4-PS5-JB.zip` | Bridge config and guides; separate payload architecture, not Windows DLLs. |
| 📱 **iPhone / iPad** | `ProjectR-iOS-iPhone-iPad.zip` | LAN bridge and config package. |
| 🤖 **Android / Chromebook** | `ProjectR-Android-APK.zip` | APK patch helper and LAN bridge config; no signed APK included. |

⚡ **Windows fastest path:** extract the zip → run `Install-ProjectR-Prereqs.ps1` (VC++ / DirectX / .NET) → `Install-ProjectR.bat` → open `ProjectR-Launcher.exe` → pick your build folder → **Prepare & Clone Client** → **Play Offline Session**. Step-by-step guides for every platform live on the [site](https://project-r-b6qqdc.freebuff.site/#platforms) and in `packaging/`.

## ✨ What you can do

| Area | What works today | Honest limit |
| --- | --- | --- |
| 🔐 Accounts | Separate local accounts and profiles, per-login sign-in, offline and online profiles kept apart | Real Discord network login and live two-client party flow not verified here |
| 🧥 Locker | Grant, revoke, and equip outfits, back blings, pickaxes, gliders, emotes, wraps, kicks, vehicles, and instruments; style changes; era filtering; browser Locker Studio on the site | Backported cosmetics need matching cooked game files that you supply |
| 🛒 Shop | Daily 8 PM rotation, custom shops, real Fortnite artwork, V-Bucks purchases in your vault | Art comes from public Fortnite databases; refresh with the helper script |
| 🎮 Game server sandbox | Bots, bosses, NPCs, vehicles, weapons, god mode, gravity, time scale, storm skip, and runtime helpers | Runtime hooks are **not** verified inside a live Fortnite binary |
| 🪝 Hook | Sends game traffic to your local backend and collects console commands | Live injection and pattern matching untested here |
| 💻 Hardware | Detects CPU, GPU, RAM, and storage, picks safe performance budgets, prints a hardware report | Test on your machine |
| 🖥️ Portal and site | Local control panel plus a holiday site with platform guides, Locker Studio, and Fortnite art | New site visuals need your review in a browser |
| 🧱 FortForge | Launcher tab searches the public FortForge catalog, sets the target version, and imports partner metadata when keys are set | Partner imports need your own FortForge partner key and are not tested here |
| 🛡️ Shield | Signal-only anti-cheat for every OS, hardware, VM, console, and mobile heartbeat | Never blocks platform or hardware; live enforcement not tested |
| 🤖 Discord bot | 28 slash commands including `/link`, `/profile`, `/pack`, `/news`, and `/platform` | Needs a bot token; real gateway login not tested here |

## 🍎 Mac notes (Intel and Apple Silicon M1–M6+)

Both Mac bundles include `Install-ProjectR.command`, `launch-crossover.sh`, `patch-crossover-bottle.sh`, and the full macOS notes. Use **ProjectR-Mac-AppleSilicon.zip** on M1–M6+ Macs (CrossOver, GPTK, or Rosetta 2) and **ProjectR-Mac-Intel.zip** on Intel Macs (CrossOver or Wine). Native Mac backend and launcher builds are included when the zip is built on macOS. Anti-cheat never blocks macOS, Apple Silicon, Intel, CrossOver, GPTK, Rosetta, or Wine. Full details: [packaging/mac/CROSSOVER-NOTES.md](packaging/mac/CROSSOVER-NOTES.md).

## 🧪 Honest limits

- Real Fortnite client behavior, DLL injection, live runtime reflection, XMPP lobby refresh, and two-player sessions were **not** run in this environment. Test them with the build you supply.
- Real game file scanning and AES decryption depend on your build and its key files. Oodle-compressed contents are not decoded.
- A real Windows install, Linux server install, cloud PC run, and live two-client multiplayer match were **not** tested here.
- Use the [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) to record results from OT1 through v44.10+ before calling a build live-ready.

## 📚 Guides and links

- [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) · [Windows Notes](packaging/windows/WINDOWS-NOTES.md) · [Linux/Steam Deck Notes](packaging/linux/STEAM-DECK-NOTES.md) · [Mac/CrossOver Notes](packaging/mac/CROSSOVER-NOTES.md) · [VM Install](packaging/vm/INSTALL-VM.md) · [Cloud Gaming PCs](packaging/cloud/CLOUD-GAMING-PCS.md) · [Multiplayer Edition](packaging/multiplayer/MULTIPLAYER.md)
- [Website](https://project-r-b6qqdc.freebuff.site) · [Multiplayer site](https://project-r-multiplayer-42pxnu.freebuff.site) · [Releases](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases) · [Discord](https://discord.gg/EU5dTS8aTf) · [FortForge](https://fortforge.co.uk)

<div align="center">

**🎁 Happy holidays from Project R & [FortForge](https://fortforge.co.uk) — 12.41 Multiplayer, Late January 2027.**

</div>
