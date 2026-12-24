# 🎮 Project Rv1 — `V.01.20`

**Jump back through every era of Fortnite — solo offline or squad up with your friends online, all powered by Rust, C++20, and a sleek cross-platform suite.**

![Release](https://img.shields.io/badge/Release-V.01.20-ff6b35?style=for-the-badge)
![Build](https://img.shields.io/badge/Build-2026.01.20-2563eb?style=for-the-badge)
![Rust](https://img.shields.io/badge/Rust-Workspace-dea584?style=for-the-badge&logo=rust&logoColor=white)
![C++20](https://img.shields.io/badge/C%2B%2B-20-00599c?style=for-the-badge&logo=cplusplus&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-React_Portal-3178c6?style=for-the-badge&logo=typescript&logoColor=white)
![Platforms](https://img.shields.io/badge/Platforms-Win%20%7C%20Mac%20%7C%20Linux%20%7C%20Chromebook%20%7C%20Consoles-10b981?style=for-the-badge)

> [!TIP]
> **New in `V.01.20` (Build `2026.01.20`):** Isolated **Offline Single-Player** & **Online Multiplayer** vaults, partial-ownership bundle pricing in the shop, Chromebook (Crostini / Wine / Android) launcher support, static `/MT` gameserver builds, and cleaner Discord bot commands!

---

## ✨ What's Inside

- **🕹️ Offline Single-Player & Online Multiplayer:** Play completely solo on your own machine or invite friends to test over LAN / multiplayer — each mode stays neatly isolated in its own `redb` vault (`offline_vault.redb` vs. `online_vault.redb`).
- **🕰️ Multi-Era Support (`OT1` – `v44.10`):** Swap cleanly between classic and modern builds, complete with `athena`, `common_core`, `campaign`, `creative`, and `metadata` MCP profiles plus Locker V4 loadouts.
- **🛒 Smart Item Shop & Legacy Importer:** Curated ShopAI rotation with **partial-ownership bundle deduction math** (never pay twice for items you already own!) and a deduplicating legacy importer (`athena.json` + `shop.json`).
- **⚡ Rust + C++20 Speed:** Lightweight local HTTP/EOS + XMPP WebSocket backend paired with a C++20 reflection-based gameserver foundation running at 60 Hz with storm-steering AI bots.
- **🌍 Play Almost Anywhere:** First-class presets for Windows Desktop, Gaming Laptops, Handhelds (ROG Ally, Legion Go, Steam Deck), Linux Desktop, **Chromebook (Crostini / Wine / Android)**, Mac (Apple Silicon M1–M6+ & Intel), Xbox Dev Mode, and Jailbroken PS5 (Itemzflow loose-folder guide).
- **🤖 Discord Companion Bot:** Rich Presence, `/status`, `/stats`, `/season`, `/platform`, `/presets`, `/shop`, `/stw`, `/stw-quests`, `/backpack`, `/claim`, and `/launcher` right from Discord.

---

## 🌐 Modes & Sites

| Mode / Site | Default Endpoint | Storage | What It's For |
| :--- | :--- | :--- | :--- |
| **Offline Single-Player** | `http://127.0.0.1:3551` • `ws://127.0.0.1:3552` | `ProjectR_Data/offline_vault.redb` | Zero-internet solo play, lockers, STW, and bot lobbies. |
| **Online Multiplayer / LAN** | `http://<HOST_IP>:3551` • `ws://<HOST_IP>:3552` | `ProjectR_Data/online_vault.redb` | Testing parties, XMPP presence, and matches with friends. |
| **Match Server (UDP)** | `127.0.0.1:7777` (`60 Hz`) | In-memory | Local match phase loop, storm shrinking & AI bots. |
| **Web Portal** | `http://127.0.0.1:3000` | Read/API only | Companion locker viewer, Discord bot setup & tutorials. |

---

## 🔧 Under the Hood

| Module | Vibe Check |
| :--- | :--- |
| `project-r-shared` | The blueprint vault — shared Rust types, version presets (`OT1`–`v44.10`), and device configs. |
| `project-r-backend` | The brain — Axum HTTP/EOS server, XMPP presence router, Party V2, ShopAI, and isolated `redb` storage. |
| `project-r-gameserver` | The arena — C++20 `/MT` static DLL with SEH-safe reflection probes, `runtime_diagnostics.json`, match phases, storm shrinking & bots. |
| `project-r-hook` | The traffic cop — in-process Win32 detour hook redirecting Epic hosts to your configured backend with env-based safeguards. |
| `project-r-launcher` | The cockpit — native `egui` launcher with one-click setup, Wine/Proton detection, and device bridge exporter. |
| `project-r-discord` | The squadmate — Discord Gateway v10 bot syncing slash commands, locker presets, and Rich Presence. |
| `project-r-backporter` | The time machine — .NET 10 CLI using CUE4Parse & UAssetAPI to stage assets and Kicks metadata (`retoc`/`UnrealPak` ready). |
| `src/` + `server.ts` | The showroom — React/TypeScript web portal (never touches the backend database directly!). |

---

## 🚀 Quickstart (Get Playing Fast)

### 1. Config Setup
Copy the safe templates — **never commit your real `.env` or `ProjectR.toml`!**
```powershell
Copy-Item ProjectR.example.toml ProjectR.toml
Copy-Item .env.example .env
```
> [!NOTE]
> Set `[project].mode = "offline_single_player"` for solo play or `"online_multiplayer"` for testing with friends. Each mode automatically uses its own isolated vault file.

### 2. Grab a Release (Easiest!)
Download **`V.01.20`** from GitHub Releases:
- **Windows:** Run `ProjectR-Setup-Windows-x64.exe` or extract `ProjectR-Windows-x64.zip`.
- **Mac (Apple Silicon & Intel):** Extract `ProjectR-macOS-Universal.tar.gz` and double-click `Install-ProjectR.command`.
- **Linux, Steam Deck & Chromebook (Crostini):** Extract `ProjectR-Linux-x64.tar.gz` and run `./install-projectr.sh`.

### 3. Build From Source
```powershell
# Full Windows package + SHA256SUMS.txt
.\build_release.ps1

# Web Portal (Node.js)
npm install
npm run dev
```

On **Windows**, run `.\ProjectR-Launcher.exe` to detect your build, export device profiles, and start your Offline or Online Multiplayer session.

> [!TIP]
> Running the Discord Portal? Add `<YOUR_APP_URL>/api/auth/discord/callback` (or `http://127.0.0.1:3000/api/auth/discord/callback` locally) under **OAuth2 -> Redirects** in the Discord Developer Portal.

---

## 🛟 Troubleshooting & Credits

Stuck on Windows Defender warnings, Chromebook Wine setup, PS5 Itemzflow (`CE-100028-1`), or Discord redirects?
👉 Check out [**`TROUBLESHOOTING.md`**](./TROUBLESHOOTING.md) — it has step-by-step fixes and SHA-256 verification commands.

Huge thanks to everyone testing **`V.01.20`**, preserving gaming history, and breaking bots in custom lobbies. Built with passion by the Project Rv1 community — have fun out there!
