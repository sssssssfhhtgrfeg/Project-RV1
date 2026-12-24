# Project R — Live Era Test Checklist

Use this checklist on a real Windows PC with a legally obtained Fortnite build.
The repository's automated tests cover the Rust backend, shared era/hardware
code, launcher, Discord bot, shield, hook crate, and C++ compile checks with
stubs. They do **not** prove a live Fortnite client, a real two-player lobby, or
reflection inside `FortniteClient-Win64-Shipping.exe` works. Mark each row only
after you run it.

Status key: `[ ]` not run · `[x]` passed · `[!]` failed (add log path/notes).

## 0. Record the test machine

- [ ] Windows version / build: ____________________
- [ ] CPU / cores / NUMA nodes: ____________________
- [ ] GPU / VRAM / driver: ____________________
- [ ] RAM (GB): ______  Storage (NVMe/SATA/HDD): ______
- [ ] VM, Wine/Proton, handheld, or console/mobile bridge? ____________________
- [ ] `ProjectR-Launcher.exe --hardware-report > hardware.json` attached
- [ ] `GET http://127.0.0.1:3551/api/system/hardware` returns JSON
- [ ] `GET http://127.0.0.1:3551/api/projectr/admin/reload-config` (POST with admin token) reloads `config/eras.toml`

## 1. Build and launch smoke checks

- [ ] `cargo test --workspace --locked` passes on the test checkout.
- [ ] MSVC Release|x64 build produces `ProjectR_GS.dll`, `ProjectR-E2E.exe`, `ProjectR_Hook.dll`, launcher, backend, bot, and shield.
- [ ] `ProjectR-E2E.exe --offline` passes.
- [ ] Backend starts on `127.0.0.1:3551`; `GET /health` is `200`.
- [ ] `ProjectR_Hook.dll` and `ProjectR_GS.dll` are x64 and load without a missing DLL error (`dumpbin /headers`).
- [ ] `Install-ProjectR-Prereqs.ps1` reports VC++ runtime, DirectX, and .NET ready (or states what was skipped).
- [ ] Launcher shows account login/register and a logged-in account sets `PROJECTR_ACCOUNT_ID`.
- [ ] Starting a second client with a different account (`-AUTH_LOGIN=<other>` or separate launcher profile) gets a different `accountId` from `POST /account/api/oauth/token`.

## 2. Per-era client matrix

Run at least one build from each row you intend to support. Use a separate
Windows user or `-saveddirsuffix=ProjectR<era>` per run so caches do not mix.

### Era A — Online Tests (OT1–OT11, UE 4.12–4.16)

- [ ] Client reaches offline login, or record the exact failure screen/log line.
- [ ] OAuth token response returns a per-account `account_id` (not the static `ProjectR_OfflineUser` when a login name is supplied).
- [ ] `QueryProfile` for `athena` contains only legacy categories and no `AthenaShoe`, `Sparks*`, or `VehicleCosmetics_*`.
- [ ] Equip legacy Outfit / Back Bling / Pickaxe / Glider / Emote / Wrap; verify in lobby and after restart.
- [ ] Hook log shows libcurl `curl_easy_setopt` resolved (IAT/EAT or AOB) and requests redirected to loopback.
- [ ] Hook log shows HTTP/1.1 forced and SSL verification disabled for loopback.
- [ ] `ProjectR_GS.dll` startup diagnostic logs `GUObjectArray`, `GNames`/`FNamePool` (expected legacy path), `StaticFindObject`, `StaticLoadObject`, and `ProcessEvent` results.
- [ ] No crash at splash, lobby, or first map load; if it crashes, attach the log and offset.

### Era B — Chapter 1 (v1.0–v10.40, UE 4.16–4.23)

- [ ] `User-Agent: ++Fortnite+Release-7.40` (and/or your build) gets a `200` login and profile.
- [ ] `.pak` archive scanning indexes the build and shows the asset count in the launcher.
- [ ] `SetCosmeticLockerSlot` and `EquipBattleRoyaleCustomization` work for native slots only.
- [ ] Unsupported slots or modern `TemplateId`s return `400` and are never written into the serialized profile.
- [ ] `QueryProfile` hides any `AthenaShoe`, `Sparks*`, and `VehicleCosmetics_*` even if the account saved Kicks on a modern build.
- [ ] Static reflection resolves; log which AOB pattern index/offset matched.
- [ ] Load into a solo map, move, loot one chest, place one build piece, take storm damage.

### Era C — Chapter 2 legacy (v11.00–v13.40, including v12.41, UE 4.23–4.27)

- [ ] `User-Agent: ++Fortnite+Release-12.41` login is `200`.
- [ ] Locker V2/V3 (`SetCosmeticLockerSlot`) saves and reloads after backend restart.
- [ ] `athena` profile has legacy slots only; `CosmeticShoes`, `Sparks*`, `VehicleCosmetics_*` are absent.
- [ ] Backport manifest lookup: equip a backported Chapter 2–compatible Outfit/Back Bling/Pickaxe/Glider/Emote/Wrap that has a matching `.pak` entry, and verify it renders; an item with no `.pak` entry must not be serialized.
- [ ] Certificate/SSL pinning flow works on this build (local Root CA trusted or hook bypass confirmed in logs); record any `CURLE_PEER_FAILED_VERIFICATION`/`CURLE_SSL_CACERT`.
- [ ] `POST /api/projectr/match/reward` records a completed match to the account vault.
- [ ] Two local clients with different accounts load the same matchmaking session; record whether both appear in the same lobby. **This is the 12.41 multiplayer gate — not verified yet in repo tests.**
- [ ] XMPP presence, friend roster, party invite, and party chat work between the two clients.
- [ ] If a lobby cosmetic change happens while connected, verify the second client refreshes (rvn/commandRevision or XMPP `profile_updated`).

### Era D — Chapter 2 late (v14.00–v18.40, UE 4.27)

- [ ] IoStore `.utoc`/`.ucas` scanning indexes the build; record whether `retoc`/Oodle was required.
- [ ] `QueryProfile` still strips Kicks, Jam Tracks, Instruments, Auras, and Vehicle cosmetics.
- [ ] `AthenaCharacter`, `AthenaBackpack`, `AthenaPickaxe`, `AthenaGlider`, `AthenaSkyDiveContrail`, `AthenaDance`, `AthenaItemWrap`, `AthenaMusicPack`, `AthenaLoadingScreen`, `AthenaBannerToken`, plus Emoji/Spray/Toy where the build supports them, are accepted.
- [ ] AI bot spawn, looting, and storm phases work in a local session.

### Era E — Chapter 3–4 (v19.00–v26.30, UE 5.0–5.2)

- [ ] `User-Agent: ++Fortnite+Release-24.20` login is `200`.
- [ ] UE5 diagnostics resolve `GUObjectArray` and `ProcessEvent`; LWC/double-vector flag is detected.
- [ ] `Sparks*` (Jam Tracks/Instruments/Aura) and `VehicleCosmetics*` are accepted only if the build meets the `>= 28.00` rule; record any exceptions.
- [ ] Zero Build and mantling/sliding playlists load or are cleanly rejected.
- [ ] Read the hook pattern cascade log: record the matched pattern label.

### Era F — Chapter 5–6 (v27.00–v31.40, UE 5.3–5.4)

- [ ] `User-Agent: ++Fortnite+Release-31.40` login is `200`.
- [ ] `Sparks*` and `VehicleCosmetics*` serialize and equip.
- [ ] Kicks (`AthenaShoe`/`CosmeticShoes`) remain hidden below `32.10` and appear at `>= 32.10`.
- [ ] Modern MCP equip validates slot/template pairs; invalid pairs return `400`.

### Era G — Chapter 6 remix–7+ (v32.10–v44.10+, UE 5.4–5.5+, future builds)

- [ ] `User-Agent: ++Fortnite+Release-44.10` login is `200`.
- [ ] Same account that was tested on `v12.41`: equip Kicks on `v44.10`, verify they persist in storage, then request `QueryProfile` with `++Fortnite+Release-12.41` and confirm Kicks are absent from the response. Then request with `v44.10` again and confirm Kicks are back.
- [ ] A simulated future version (`++Fortnite+Release-46.00`) receives the open-ended modern rule set and does not crash parsing.
- [ ] `SetCosmeticLockerSlot` accepts Kicks (`Kicks` slot), modern slots, and rejects unknown/invalid template IDs.
- [ ] Load into a modern map; verify skin, Kicks, vehicle/companion where available, and storm/combat.

## 3. Reflection and hook diagnostics (record for each era tested)

- [ ] `StaticFindObject` resolved (method/pattern label): ____________________
- [ ] `StaticLoadObject` resolved: ____________________
- [ ] `GUObjectArray` / `GObjects` resolved: ____________________
- [ ] `FNamePool` or `GNames` (`TNameEntryArray`) resolved: ____________________
- [ ] `ProcessEvent` resolved: ____________________
- [ ] `curl_easy_setopt`, WinHTTP/Schannel fallback resolved: ____________________
- [ ] Pak / IoStore signature paths resolved: ____________________
- [ ] `ProjectR_Hook.dll` HTTP/2 downgrade to HTTP/1.1 confirmed in log
- [ ] Missing/optional feature logged a warning and disabled only that feature (no process crash)

## 4. Accounts, XMPP, parties, and matchmaking

- [ ] Register AccountA and AccountB; log in on separate clients.
- [ ] Confirm distinct access tokens, `account_id`, and vault contents.
- [ ] Confirm `POST /account/api/oauth/token` accepts form, JSON, and `x-projectr-auth-login` / `x-projectr-account-id` inputs.
- [ ] Friend request/accept between AccountA and AccountB.
- [ ] Party create, invite, join, ready-check, playlist select, and leave all propagate over XMPP to both clients.
- [ ] Matchmaking queue ticket returns `SessionAssignment` with a reachable server IP/port.
- [ ] For LAN play, replace `127.0.0.1` with the host LAN IP in config and verify both clients can reach it; keep admin/console endpoints on loopback.
- [ ] After the match, `POST /api/projectr/match/reward` updates both accounts and survives a backend restart.
- [ ] Disconnect one client mid-match; confirm the remaining client does not freeze and the session ends cleanly.

## 5. Multiplayer and dedicated server (when a launch build is ready)

- [ ] Headless server launch (`-server -nullrhi -nosound -unattended` or the documented current workflow) starts and stays alive.
- [ ] Two real clients connect to the same session and see each other move.
- [ ] Cosmetic replication: each client sees the other's outfit/back bling/pickaxe; unsupported slots are omitted on legacy clients.
- [ ] Looting, weapon fire, building, storm damage, and elimination replicate both ways.
- [ ] Bot backfill reaches the requested count; bots drop, move, and fight.
- [ ] Victory Royale / end-of-match triggers reward POST and server shutdown.
- [ ] Reboot/spectator/DBNO flows on a Squad session (if supported by the target build).
- [ ] No tick stalls > 33 ms at target player/bot count; attach the telemetry/log.
- [ ] **Honest status:** two-client LAN, live XMPP lobby refresh, dedicated server orchestration, and 100-player bot backfill are not verified by automated tests. Do not mark them done until this section passes on real clients.

## 6. Hardware, VM, and platform coverage

Run at least one machine from each group you plan to support:

- [ ] Low-end laptop (4–6 cores, 8–16 GB RAM, SATA SSD/HDD, <= 6 GB VRAM)
- [ ] Typical gaming PC (8–16 cores, 16–32 GB RAM, NVMe, 8–16 GB VRAM)
- [ ] High-end/workstation (32–128+ cores, 32–256 GB RAM, RTX PRO/Radeon PRO, multi-NUMA)
- [ ] Linux / Steam Deck / Proton (`PROJECTR_PLATFORM=linux_steam_deck`)
- [ ] Mac (Apple Silicon M1–M6+ or Intel) via CrossOver/GPTK/Rosetta/Wine (launcher/backend native or documented bridge)
- [ ] Windows VM or Linux VM (never blocked by anti-cheat)
- [ ] Handheld PC (ROG Ally / Legion Go / MSI Claw controls and suspend/resume)
- [ ] Xbox Dev Mode, PS4/PS5 JB bridge, iPhone/iPad, Android via LAN bridge (scripts/config only; no native DLL injection claimed)

For each: record `--hardware-report` profile (`low`/`standard`/`high`/`workstation`), CVars applied, worker counts, and any overrides (`PROJECTR_PERF_PROFILE`, `PROJECTR_VRAM_MB`).

## 7. Item shop, site, and Discord

- [ ] Shop shows 24 offers and real fetched artwork; `node scripts/fetch-shop-pngs.mjs` succeeds.
- [ ] Daily rotation and `POST /api/projectr/shop/rotate` work.
- [ ] Buying an item deducts V-Bucks and adds it to the account vault.
- [ ] Site loads the holiday theme, `12.41 Multiplayer — Late January 2027` teaser, and FortForge link.
- [ ] Discord `/news post:false` previews the teaser; `/news` posts to `DISCORD_NEWS_CHANNEL_ID` (or `channel_id`) when `DISCORD_BOT_TOKEN` is set.

## 8. Anti-cheat and safety

- [ ] Anti-cheat remains signal-only; test on a VM and Linux/Wine and confirm it does not block the session.
- [ ] Injected cheat-module signal test logs a warning/flag only.
- [ ] No secrets (`ProjectR_RootCA.key`, bot tokens, `.env`) are tracked in git.
- [ ] Admin routes reject requests without a valid admin token.

## 9. Sign-off

- [ ] All failures have logs attached and an issue or fix note.
- [ ] Release notes state exactly which eras/platforms were tested live and which remain unverified.
- [ ] Tester / date / commit: ____________________
