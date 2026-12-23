<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0f6b43,50:d9a326,100:b91c1c&height=190&section=header&text=Project%20R&fontSize=72&fontColor=fff7dd&animation=fadeIn&fontAlignY=38&desc=Offline%20Fortnite%20preservation%20%E2%80%A2%20OT1%20%E2%86%92%20v44.10%2B&descAlignY=60&descSize=17" alt="Project R" />

[![Typing SVG](https://readme-typing-svg.demolab.com?font=JetBrains+Mono&weight=700&size=22&duration=2600&pause=900&color=F6C453&center=true&vCenter=true&width=760&lines=Run+old+Fortnite+builds+offline.;Rust+backend.+C%2B%2B+gameserver.+Hook.+Launcher.;OT1+to+v44.10%2B%2C+era-aware+lockers.;12.41+Multiplayer+%E2%80%94+Late+January+2027.)](https://project-r-b6qqdc.freebuff.site)

[![Site](https://img.shields.io/badge/Site-Project%20R%20Holiday-0f6b43?style=for-the-badge&logo=googlechrome&logoColor=white)](https://project-r-b6qqdc.freebuff.site)
[![Releases](https://img.shields.io/badge/Releases-Download-d9a326?style=for-the-badge&logo=github&logoColor=white)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.gg/EU5dTS8aTf)
[![FortForge](https://img.shields.io/badge/Built%20with-FortForge-b91c1c?style=for-the-badge&logo=forgejo&logoColor=white)](https://fortforge.co.uk)

![Rust](https://img.shields.io/badge/Rust-Axum%20%2B%20Tokio-dea584?style=for-the-badge&logo=rust&logoColor=black)
![C++20](https://img.shields.io/badge/C%2B%2B-20%20MSVC-00599C?style=for-the-badge&logo=cplusplus&logoColor=white)
![React](https://img.shields.io/badge/Portal-React%20%2B%20Vite-61dafb?style=for-the-badge&logo=react&logoColor=black)
![Windows](https://img.shields.io/badge/Windows-Visual%20Studio%20MSVC-0078D6?style=for-the-badge&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-Steam%20Deck%20%2F%20Proton-FCC624?style=for-the-badge&logo=linux&logoColor=black)
![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-000000?style=for-the-badge&logo=apple&logoColor=white)
![Vibes](https://img.shields.io/badge/vibes-festive%20%26%20immaculate-34d399?style=for-the-badge&logo=christmas%20tree&logoColor=white)

</div>

> **Fan-made, non-commercial, educational preservation project.** Not affiliated with or endorsed by Epic Games or any console vendor. No game files, keys, binaries, or proprietary assets are hosted here — bring your own legally obtained build. No live-service attacks or live anti-cheat bypass. See [DISCLAIMER.md](DISCLAIMER.md).

## 🔐 Architecture & security hardening (December 2026)

- **Discord OAuth2 + dev identity** — Rust backend routes `GET /api/auth/discord/login`, `GET /api/auth/discord/callback` and `GET /api/auth/discord/me` implement the authorization-code flow (`DISCORD_CLIENT_ID`, `DISCORD_CLIENT_SECRET`, `DISCORD_REDIRECT_URI`). Bot owner detection compares the logged-in user against the Discord application owner (`DISCORD_BOT_TOKEN` → `GET /api/applications/@me`) or `DEV_DISCORD_IDS`. Owners automatically get `role = 'dev'`, `is_bot_owner = true`, default display name `[EPIC] carmiela`, and a signed HS256 session JWT usable in-game and on `/api/admin/*`.
- **Display-name validation** — `3..=32` chars after control/HTML stripping. Bracketed tags (`[EPIC] …`) are dev/admin only: regular players get `403 Forbidden`; devs can change names via `POST /api/admin/account/display-name` or Discord `/devname`. Names propagate into OAuth, account lookup (`/account/api/public/account/displayName/{displayName}`), friends, parties, XMPP refresh stanzas, and the C++ reflection helper `HydratePlayerDisplayName` (`PlayerNamePrivate` + `OnRep_PlayerName`).
- **SQLite WAL single source of truth** — accounts, profiles, shop rotations, shield telemetry, backend state, Discord links and replay nonces live in `ProjectR_Data/project_r.sqlite` (`project-r-backend/migrations/20261224_sqlite_wal.sql`). `DbPool` uses WAL, `synchronous=NORMAL`, `busy_timeout=5000`, one serialized connection and `BEGIN IMMEDIATE` transactions; `mutate_account` reads/modifies/writes in one transaction with no in-memory vault cache. Concurrency stress test covers 200 concurrent mutations with zero `SQLITE_BUSY` and matching `rvn`/`commandRevision`.
- **Admin Special Packs Manager** — `GET /api/admin/packs`, `GET /api/admin/packs/claims`, `POST /api/admin/packs/grant`, `POST /api/admin/packs/revoke` return exact `itemGrants` counts, claims with Discord tags and mode, and grant/revoke/reset claim locks with XMPP refresh. The React portal has a **Special Packs Manager** tab. Discord bot adds `/link`, `/profile`, `/pack`, `/devname` (28 slash commands).
- **RBAC, replay & reward checks** — `/api/admin/*` returns `401` unauthenticated, `403` for valid player tokens, and accepts raw admin keys, admin JWTs, or dev bot-owner JWTs. `POST /api/projectr/match/reward` requires a valid HMAC signature plus unique `x-projectr-nonce` (`409` on replay, `400` malformed), and blocks client unlock-all flags in Online Progression.
- **Era-accurate storefront counts** — catalog offers are filtered by `EraCapabilities` and the local manifest before serialization; `itemGrants` is deduplicated, offers with empty grants are dropped, and `itemCount`/`item_count` equals `itemGrants.len()` 1:1.
- **Portal isolation** — the Node portal on `:3000` now proxies `/api/vault/*` and Discord player OAuth routes to Rust on `:3551` through `server/rustProxy.ts` and `server/rustPortalRoutes.ts`. Legacy `athena.json`/`common_core.json` writers and flat-file `portal_vault.json` persistence were removed. `POST /api/vault/style` and `POST /api/vault/stats` proxy to Rust `/api/projectr/admin/style` and `/api/projectr/admin/stats`; style overrides and career stats persist in SQLite WAL and sync the Athena profile.
- **Single SQLite WAL store** — `ProjectR_Data/project_r.sqlite` is the single source of truth for accounts, profiles, Discord links, packs, claims, nonces, the universe registry and social/party/quest/campaign KV tables (`registry_kv`). On first start after upgrade, an existing `ProjectR_Data/project_r_universe.redb` is imported once (`INSERT OR IGNORE`) and renamed to `project_r_universe.redb.migrated`; no second live database remains.
- **C++ reflection and hook bridge** — `ProjectR_GS.dll` probes `GUObjectArray` (legacy contiguous and chunked UE4.25+/UE5 layouts), `FName` (TNameEntryArray/FNamePool) and `ProcessEvent` prologues, with MSVC SEH-guarded memory copies (`__try`/`__except` plus `VirtualQuery` page checks), delayed retry until the engine is ready, and `ProjectR_GS_ReflectionStatusJson`/`ProjectR_GS_SelfTestMemoryGuard` exports. `ProjectR_Hook.dll` exports `ProjectR_Hook_GetReflectionStatusJson`, which reads that status from `ProjectR_GS.dll` in the same process. Live two-client, MSVC `/W4` build and real engine rendering are still pending.

## 🎄 Holiday update — what's new

- **12.41 Multiplayer teaser** on the [Christmas-themed site](https://project-r-b6qqdc.freebuff.site) — target window **Late January 2027**, built with [FortForge](https://fortforge.co.uk). Not live-tested yet; treat it as a roadmap date.
- **Accounts & per-client profiles** — launcher register/login and `POST /account/api/oauth/token` now map a supplied login (`-AUTH_LOGIN`, JSON/form `username`, or `x-projectr-auth-login` / `x-projectr-account-id`) to a stable, unique `accountId` and vault. No login supplied still falls back to `ProjectR_OfflineUser`.
- **Era-aware locker gating** — `config/eras.toml` + `project-r-shared/src/eras.rs`. `v12.41` only serializes legacy categories; Kicks (`AthenaShoe`/`CosmeticShoes`) start at `>= 32.10`; `Sparks*` and `VehicleCosmetics*` start at `>= 28.00`; `v44.10+` is open-ended. Invalid MCP equip requests return `400`. Hot-reload with `POST /api/projectr/admin/reload-config`.
- **Universal hardware auto-tuning** — `project-r-shared/src/hardware.rs` probes CPU cores/NUMA/AVX, GPU vendor/VRAM (consumer + RTX PRO/Radeon PRO), RAM, and NVMe/SATA/HDD, then picks low / standard / high / workstation budgets and CVars. Try `ProjectR-Launcher.exe --hardware-report` or `GET /api/system/hardware`.
- **Real shop art** — all 24 tiles in `public/shop/` and `website/public/shop/` now use real fetched Fortnite cosmetic artwork via `node scripts/fetch-shop-pngs.mjs` (sources in `public/shop/sources.json`).
- **Discord `/news`** — previews or posts the holiday / 12.41 teaser to `DISCORD_NEWS_CHANNEL_ID` (28 slash commands after OAuth/link commands).
- **MSVC + .NET + DirectX packaging** — Windows CI builds Release|x64 with MSVC, publishes the Backport Studio helper as a self-contained .NET single-file exe, ships `Install-ProjectR-Prereqs.ps1`, and Linux/macOS runners no longer rebuild Windows bundles.
- **Cloud gaming PCs** — Shadow PC, Stim.io, AirGPU, Paperspace, and other Windows cloud VMs use the VM preset. Aliases `cloud_pc`, `shadow`, `stim`, `stim.io`, `airgpu`, `paperspace` map to `virtual_machine`; see [packaging/cloud/CLOUD-GAMING-PCS.md](packaging/cloud/CLOUD-GAMING-PCS.md). Not live-tested on a cloud subscription.
- **Unlock All styles and sprites** — the cosmetic catalog is now based on the full Fortnite-API `/v2/cosmetics` dataset merged with Fortnite.GG `/api/items.json` + `/api/bundles.json`. It indexes 20,835 items (20,259 released; 576 unreleased) across Outfits 3,127, Back Blings 2,813, Pickaxes 2,441, Gliders 772, Emotes 2,231, Wraps 1,261, Kicks 431, Instruments 377, Jam Tracks 800, Vehicles 1,968 and Extras 4,614. Styles include 4,394 Fortnite-API variant entries plus 2,573 LEGO and 1,748 Fall Guys channels on matching outfits; 19,986 items map to a Fortnite.GG id for sprite fallback (`https://fortnite.gg/img/items/{ggId}/icon.png`). The portal sync button warms released sprite PNGs, `POST /api/vault/style` adds/removes/activates/resets styles, and releases ship `ProjectR-Released-Sprites.zip` (16,717 PNGs from the previous pack; rebuild with `node scripts/build-sprite-pack.mjs` to include the new catalog).
- **Seasonal special packs + New Year site** — `catalog/packs.rs` adds the free First-Time Join Pack (auto-granted on `QueryProfile`/`ClientQuestLogin`, 1,000 V-Bucks), Christmas/Winterfest Pack (Dec 1–30 UTC, 1,200 V-Bucks, 600 back) and New Year's Pack (Dec 28–Jan 7 UTC, 1,500 V-Bucks, 1,500 back). Packs render in `SpecialOffers` (`BRSpecialFeatured` on Chapter 1), grant a `GiftBox:GB_MakeGood` reward box, and store one-time claims atomically in the SQLite WAL account vault. The site switches to the New Year theme on Jan 1, 2027 UTC. Live verification steps: [docs/LIVE-INJECTION-XMPP-MCP-CHECKLIST.md](docs/LIVE-INJECTION-XMPP-MCP-CHECKLIST.md).
- **Admin security + progression split** — all `/api/admin/*`, `/admin/api/*`, shield status/telemetry, diagnostics and FortForge partner routes require an admin API key (`PROJECTR_ADMIN_API_KEY`) or a short-lived HS256 admin JWT from `POST /api/admin/session`. Offline overrides (`offline:*` keys in the SQLite `registry_kv` table) and online profiles (`online:*` keys) remain separate records; online progression only changes through the HMAC-SHA256 signed `POST /api/projectr/match/reward` (`x-projectr-signature`, secret `PROJECTR_REWARD_HMAC_SECRET`).
- **FortForge launcher tab + API proxy** — the launcher now has a **FortForge** tab that searches the public read-only catalog (`https://fortforge.co.uk/api/v1/builds`) across PC/UEFN, Xbox, PS4, PS5, Switch, iOS, Android and macOS, sets the target version, and imports partner rich metadata, AES keys (`aes_keys.json`), mappings and a synthesized version pack when `FORTFORGE_API_KEY` is set. The backend proxies public `/api/projectr/fortforge/*` and exposes admin-only partner routes. No keys are embedded.
- **Creative 1v1 creator + mnemonic links** — new portal **1v1 Creator** tab and backend endpoints generate 12-digit `XXXX-XXXX-XXXX` island codes, persist them, look up saved islands, and serve `/links/api/fn/mnemonic/:mnemonic/related`.
- **Winterfest Cabin, tournaments, gifts, STW campaign MCP** — 14-present cabin claim ledger, four tournaments with registration/leaderboards, `GiftCatalogEntry` processing (recipient vault delivery + gift records), and STW campaign roster/mission/craft/venture/expedition endpoints.
- **Site security** — the public site sends CSP, HSTS, no-referrer, frame-deny, COOP/CORP, and permissions headers; blocks non-GET/HEAD requests and common scanner paths; and publishes `/.well-known/security.txt`.
- **Separate Multiplayer edition (progression only)** — see [packaging/multiplayer/MULTIPLAYER.md](packaging/multiplayer/MULTIPLAYER.md). Own Windows installer, Linux server installer (`projectr-multiplayer`), config, data folder (`multiplayer_data/`), and ports (portal 3100, backend 3651, XMPP 3652, admin 3653, UDP 7778). `PROJECTR_EDITION=multiplayer` forces progression mode and rejects Unlock All. Offline files and saves never sync with it. Separate site: [project-r-multiplayer.freebuff.site](https://project-r-multiplayer-42pxnu.freebuff.site) (source in `website-multiplayer/`). Bundles: `dist/ProjectR-Multiplayer-Windows.zip` and `dist/ProjectR-Multiplayer-Linux-Server.tar.gz` via `bash build_multiplayer.sh`. Live two-client play and real installs are not tested yet.

## 🚀 Pick your platform

| Platform | Bundle / path | Notes |
| --- | --- | --- |
| 🪟 **Windows PC, laptop, gaming desktop** | `ProjectR-Windows-PC-Handheld.zip` | MSVC-built DLLs + Rust exes. Run `Install-ProjectR-Prereqs.ps1`, then `Install-ProjectR.bat` / `Launch-ProjectR.bat`. |
| 🎮 **Handheld PCs** | Same Windows zip | ROG Ally, Legion Go, MSI Claw, Steam Deck Windows. |
| 🐧 **Linux / Steam Deck (Proton/Wine)** | `ProjectR-Linux-SteamDeck.tar.gz` | `bash install-projectr.sh` or `./launch-steamdeck.sh`. `PROJECTR_PLATFORM=linux_steam_deck`. |
| 🍎 **Mac (Apple Silicon M1–M5)** | `ProjectR-Mac-AppleSilicon.zip` | CrossOver / GPTK / Rosetta 2; native backend launcher when built on macOS. |
| ☁️ **Cloud gaming PCs** | Windows zip inside Shadow PC, Stim.io, AirGPU, Paperspace, or another Windows cloud VM | Uses the VM preset. Keep data on the cloud PC and back up before a session reset. Guide: `packaging/cloud/CLOUD-GAMING-PCS.md`. Not live-tested. |
| 🧊 **Virtual machines** | Windows zip in guest, or host backend + guest client | Anti-cheat never blocks VMs or hypervisors. |
| 🌐 **Multiplayer edition (separate)** | `ProjectR-Multiplayer-Windows.zip` / `ProjectR-Multiplayer-Linux-Server.tar.gz` | Progression mode only. Own installer, server, data folder, ports, and [site](https://project-r-multiplayer-42pxnu.freebuff.site). Nothing syncs with offline. |
| 🕹️ **Xbox Dev Mode** | `ProjectR-Xbox-DevMode.zip` | Scripts/config bridge; no native DLL injection claimed. |
| 🎮 **PS4 / PS5 (jailbroken)** | `ProjectR-PS4-PS5-JB.zip` | Bridge config and guides; separate payload architecture, not Windows DLLs. |
| 📱 **iPhone / iPad** | `ProjectR-iOS-iPhone-iPad.zip` | LAN bridge / config package. |
| 🤖 **Android / Chromebook** | `ProjectR-Android-APK.zip` | APK patch helper + LAN bridge config; no signed APK included. |

⚡ **Windows fastest path:** extract the zip → run `Install-ProjectR-Prereqs.ps1` (VC++ / DirectX / .NET) → `Install-ProjectR.bat` → open `ProjectR-Launcher.exe` → pick your build folder → **Prepare & Clone Client** → **Play Offline Session**. Step-by-step guides for every platform live on the [site](https://project-r-b6qqdc.freebuff.site/#platforms) and in `packaging/`.

## 🗺️ How it fits together

```mermaid
flowchart LR
    L["🎛️ ProjectR-Launcher<br/>Rust + egui"] --> B["🦀 project-r-backend<br/>Axum · 127.0.0.1:3551"]
    L --> G["🎮 Fortnite client<br/>your legal build"]
    G --> H["🪝 ProjectR_Hook.dll<br/>loopback redirect · TLS · bridge"]
    G --> GS["⚙️ ProjectR_GS.dll<br/>C++20 reflection"]
    H --> B
    B --> A["🧱 Accounts + vaults<br/>SQLite WAL"]
    B --> E["📜 eras.toml<br/>EraCapabilities"]
    B --> X["💬 XMPP 3552<br/>presence · parties"]
    P["🖥️ Portal + site<br/>React/Vite"] --> B
    D["🤖 ProjectR-Bot<br/>28 slash commands"] --> B
    S["🛡️ ProjectR-Shield<br/>anti-cheat signals"] --> B
    H --> GS
    style B fill:#0f6b43,color:#fff7dd
    style GS fill:#b91c1c,color:#fff7dd
    style H fill:#1d4ed8,color:#fff
    style E fill:#d9a326,color:#1a1205
    style L fill:#6d28d9,color:#fff
    style P fill:#0e7490,color:#fff
    style D fill:#5865F2,color:#fff
    style S fill:#374151,color:#fff
    style A fill:#7c2d12,color:#fff
    style X fill:#be185d,color:#fff
    style G fill:#111827,color:#fff
```

## ✨ Feature table

| Area | What works today | Honest limit |
| --- | --- | --- |
| 🔐 Accounts | Discord OAuth2 bot-owner login, per-login OAuth mapping, SQLite WAL vaults, admin routes | Real Discord OAuth network login and live two-client party flow not verified here |
| 🧥 Locker | `SetCosmeticLockerSlot`, `EquipBattleRoyaleCustomization`, era filtering, backported catalog gating | Backport needs matching cooked `.pak`/`.utoc` entries supplied by you |
| 🛒 Shop | Daily 8 PM rotation + custom/auto shops, real PNG art, V-Bucks purchases in vault | Art fetched from public Fortnite databases; refresh with the script |
| 🎮 Game server | Bots, sandbox commands, gameplay systems, reflection helpers, E2E runner, telemetry stubs | Reflection/hook offsets are **not** verified inside a live Fortnite binary |
| 🪝 Hook | Loopback URL rewrite, SSL verify bypass, libcurl HTTP/1.1 force (`CURLOPT_HTTP_VERSION`), pak/IoStore helpers, console poll | Live injection and AOB matches untested here |
| 💻 Hardware | CPU/NUMA/AVX, GPU/VRAM, RAM, storage classification, budget CVars, `--hardware-report` | Windows/macOS probes are best-effort; test on your machine |
| 🖥️ Portal & site | React portal (typecheck/build pass), 1v1 Creator tab, Fortnite-API + Fortnite.GG cosmetic catalog, holiday site with teaser and FortForge | New 1v1 tab and site visuals not manually reviewed in this environment |
| 🧱 FortForge | Launcher FortForge tab (public catalog, version pick), backend public proxy, admin partner import (`FORTFORGE_API_KEY`) | Partner endpoints and AES/mapping imports need your own FortForge partner key; live import not tested here |
| 🛡️ Shield | Signal-only anti-cheat for every OS, hardware, VM, console/mobile heartbeat | Never blocks platform/hardware; no live enforce test |
| 🤖 Discord bot | 28 slash commands incl. `/link`, `/profile`, `/pack`, `/devname`, `/news` | Needs `DISCORD_BOT_TOKEN` and `PROJECTR_ADMIN_API_KEY`; real gateway login not tested here |

<details>
<summary>🛠️ Under the hood — builds, tests, and CI</summary>

```bash
# Rust workspace: compile + tests
cargo test --workspace --locked

# Portal: typecheck + production build
npm run typecheck && npm run build

# Rust formatting + lints
cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Refresh real shop artwork
node scripts/fetch-shop-pngs.mjs

# Hardware profile JSON
cargo run --release -p project-r-launcher -- --hardware-report
```

**Windows MSVC (Developer PowerShell for VS 2022):**

```powershell
cargo build --release --workspace
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -o target\release
powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust
```

Full zero-to-MSVC tutorial (Visual Studio Build Tools, Rust MSVC, .NET 10, DirectX, prerequisites, export counts) is in [BUILD-WINDOWS.md](BUILD-WINDOWS.md#9-msvc-from-zero-copy-paste-tutorial). Windows, Linux, and macOS CI jobs each build only their own bundles (`PROJECTR_BUNDLES_ONLY=windows|linux|macos`).

</details>

<details>
<summary>⚙️ Config tweaks & environment variables</summary>

- `ProjectR.toml` — network ports (HTTP `3551`, XMPP `3552`, admin `3553` loopback-only, game UDP `7777+`), bridge/LAN IP, shortcuts, platform mode.
- `config/eras.toml` — era ranges, supported slots/templates, protocol flags. Reload: `POST /api/projectr/admin/reload-config` with admin auth.
- `PROJECTR_ACCOUNT_ID` — set by launcher login for launched sessions.
- `PROJECTR_PERF_PROFILE=auto|low|standard|high|workstation`, `PROJECTR_VRAM_MB=<n>` — override hardware detection.
- `PROJECTR_PLATFORM=linux_steam_deck` (plus your OS default) — platform hints.
- `DISCORD_NEWS_CHANNEL_ID` — target channel for `/news`; `DISCORD_BOT_TOKEN` — bot auth.
- `PROJECTR_BUNDLES_ONLY=all|windows|linux|macos` — scope `build_release.sh`.
- `PROJECTR_EDITION=multiplayer` — enable the separate Multiplayer edition. The Node portal, Rust backend, and Discord bot all reject or ignore Unlock All and force progression mode. It uses `PROJECTR_MULTIPLAYER_DATA_DIR` (default `multiplayer_data/`). Add `PORT=3100` and `PROJECTR_HTTP_PORT=3651` to run beside offline.
- `node scripts/build-sprite-pack.mjs --out dist/ProjectR-Released-Sprites.zip` — build the released sprite pack from `config/released-sprites.json` (the checked-in manifest currently lists 16,717 items from the earlier pack; regenerate the manifest/index from the 20,835-item Fortnite-API + Fortnite.GG catalog to include Kicks, Instruments, LEGO/Fall Guys channels and all styles).
- `PROJECTR_MULTIPLAYER_DATA_DIR=<dir>` — multiplayer-only data folder. It never writes offline `ProjectR_Data/`.
- `PROJECTR_LAN_IP=<private-ip>` — LAN bridge address baked into a bundle; keep admin ports loopback.

</details>

<details>
<summary>🧪 Verification status & what is NOT claimed</summary>

- Rust tests pass locally for shared era/hardware logic, backend accounts/MCP gating, hook, shield, Discord, auto-update, and loopback E2E flows.
- C++ DLLs compile in the MSVC Release|x64 workflow; stub/offline E2E passes. A real Fortnite client, DLL injection, live reflection, XMPP lobby refresh, and two-player sessions were **not** run in this environment.
- Real `.pak`/`.utoc` scanning, AES, and Oodle decoding depend on your build and optional `unpak`/`retoc` sidecars; synthetic container tests pass, real seasonal containers are unverified.
- Hardware probes are compile-tested on Linux; Windows WMI/CIM and macOS `sysctl` paths need a run on real machines.
- Multiplayer edition: Unlock All rejection is covered by Rust tests (`project-r-backend` multiplayer enforcement and `project-r-shared` mode test) plus portal API checks, and the separate data folder is covered by local checks. A real Windows install, systemd server install, cloud PC run, and two-client multiplayer match were **not** tested here.
- Sprite pack: the pack builder is tested with a 40-sprite subset from the local cache; a full 16,717-sprite pack is built in CI and was not uploaded in this environment.
- Site headers: verified locally in worker code and after deploy; site behavior was not manually reviewed in a browser.
- Use the [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) to record results from OT1 through v44.10+ before calling a build live-ready.

</details>

## 📚 Docs & layout

- [Live Era Test Checklist](docs/LIVE-ERA-TEST-CHECKLIST.md) · [Windows MSVC Build Guide](BUILD-WINDOWS.md) · [Windows Notes](packaging/windows/WINDOWS-NOTES.md) · [Linux/Steam Deck Notes](packaging/linux/STEAM-DECK-NOTES.md) · [Mac/CrossOver Notes](packaging/mac/CROSSOVER-NOTES.md) · [VM Install](packaging/vm/INSTALL-VM.md) · [Cloud Gaming PCs](packaging/cloud/CLOUD-GAMING-PCS.md) · [Multiplayer Edition](packaging/multiplayer/MULTIPLAYER.md)
- `project-r-backend/` Axum API, accounts, MCP, shop, matchmaking, XMPP · `project-r-shared/` config, eras, hardware, auto-update · `project-r-gameserver/` C++20 game server + E2E · `project-r-hook/` in-process network/reflection bridge · `project-r-launcher/` desktop launcher · `project-r-discord/` bot · `project-r-shield/` anti-cheat + bridge plans · `src/`, `server.ts`, `website/` portal + static site · `scripts/` shop art + helpers · `installers/`, `build_release.*`, `.github/workflows/` packaging & CI.

<div align="center">

**🎁 Happy holidays from Project R & [FortForge](https://fortforge.co.uk) — 12.41 Multiplayer, Late January 2027.**

</div>
