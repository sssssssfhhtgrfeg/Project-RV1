# Live Injection, XMPP, and MCP Verification Checklist

Use this checklist after the workspace compiles. The automated tests only prove
the Rust logic and JSON shapes. They do not prove that the hook or C++ game
server matches a real Fortnite binary. Test one legacy build (S7/S10) and one
modern build (v31.40 or v44.10 from FortForge) before adding gameplay features.

## 0. Record what you test

- Windows version, GPU/driver, and whether the game runs on bare metal, Wine/Proton, or a VM.
- Fortnite build version, changelist, platform, and `.exe` SHA-256.
- Project R commit (`git rev-parse --short HEAD`), hook DLL hash, and gameserver DLL hash.
- Whether `PROJECTR_ADMIN_API_KEY`, `FORTFORGE_API_KEY`, and `PROJECTR_REWARD_HMAC_SECRET` are set (never paste key values into reports).

## 1. Build and start the local stack

```powershell
# From the repository root (Developer PowerShell for VS 2022)
$env:PROJECTR_ADMIN_API_KEY = (openssl rand -hex 32)   # or any long random value
$env:PROJECTR_ADMIN_SESSION_SECRET = (openssl rand -hex 32)
$env:PROJECTR_REWARD_HMAC_SECRET = (openssl rand -hex 32)
cargo test --workspace --locked
cargo build --release -p project-r-backend -p project-r-launcher -p project-r-discord
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
```

Start the backend, portal, and launcher:

```powershell
.\target\release\ProjectR-Backend.exe
npm run dev
.\target\release\ProjectR-Launcher.exe
$env:PROJECTR_ADMIN_API_KEY = "<same key>"
.\target\release\ProjectR-Bot.exe
```

Checks:

- `GET http://127.0.0.1:3551/health` returns `200` with `"status":"ok"`.
- `GET http://127.0.0.1:3553/api/projectr/admin/vault` returns `401` without the admin key and `200` with `Authorization: Bearer <key>`.
- `POST http://127.0.0.1:3553/api/admin/session` with `{"apiKey":"<key>"}` returns an admin JWT that also unlocks `/api/admin/*`.
- `POST http://127.0.0.1:3551/api/projectr/match/reward` without `x-projectr-signature` returns `401`; a body with a valid HMAC over `<x-projectr-nonce>.<raw body>` returns `200`.
- Discord: run `/ping` and `/status`. The bot must answer within 3 seconds (a "thinking..." state is normal, then the embed replaces it). If Discord says "application did not respond", check the bot log for `Deferred callback failed` and confirm `DISCORD_BOT_TOKEN` and the gateway connection.

## 2. Hook and game server injection (legacy build: S7/S10)

1. Copy `ProjectR_Hook.dll` and `ProjectR_GS.dll` beside the game executable or use the launcher's **Prepare & Clone Client** step.
2. Start the build once without injection and capture the module list and log file.
3. Enable the hook with your loader/proxy method. Confirm the hook log shows:
   - HTTP redirect of Epic hosts to `127.0.0.1:3551`.
   - HTTPS/HTTP URL rewrite and `CURLOPT_HTTP_VERSION` set to HTTP/1.1.
   - TLS verify/pinning bypass active for the selected era (pre/post v14 path).
4. Confirm the game reaches the backend:
   - Backend log shows `/fortnite/api/storefront/v2/catalog`, `/account/api/oauth/token`, profile `QueryProfile` / `ClientQuestLogin`, and XMPP login.
   - No request bypasses to the public internet. Check with a local proxy or firewall rule.
5. Verify game server reflection:
   - `ProjectR_GS.dll` log shows located `GUObjectArray`, `FName::ToString`, and `ProcessEvent`.
   - Confirm the pattern addresses are non-zero and fall back through the AOB patterns if the first pattern misses.
   - Confirm `UWorld`, game state, player controller, and pawn pointers are non-null before any gameplay system runs.
6. Run one offline match and check:
   - The client does not crash or hang during map load.
   - The backend receives profile refreshes and the game server logs a steady tick rate (default 60 Hz).
   - A bot spawn, a loot pickup, and one building placement succeed through Unreal functions (not a dummy "success" log).

## 3. Hook and game server injection (modern build: v31.40 or v44.10)

Repeat Section 2 with the modern build. Pay special attention to:

- UE5 offsets: `GUObjectArray` and `FName` layout differ from UE4; confirm `FName::ToString` reads both wide and narrow names correctly.
- Large World Coordinates: positions are `double`/`FVector3d`; verify actors do not snap to the origin.
- IoStore decryption: supply your own AES keys (FortForge import or local `aes_keys.json`), then confirm `.pak`, `.utoc`, and `.ucas` assets load. Never commit keys.
- HTTP/1.1: confirm modern builds still negotiate HTTP/1.1 with the hook and do not fail TLS.
- Record any pattern that fails and the build version; do not weaken checks to hide a miss.

## 4. MCP, storefront, and special packs

1. With a fresh test account, complete login and send `QueryProfile` (athena/common_core) and `ClientQuestLogin`.
2. Verify the First-Time Join Pack is granted once:
   - `athena` contains `CID_017_Athena_Commando_M`, `BID_004_BlackKnight`, `Pickaxe_ID_013_Teslacoil`, and `GiftBox:GB_MakeGood` with a `lootList`.
   - `common_core` shows `Currency:MtxPurchased` increased by 1,000 V-Bucks.
   - A second login does not grant it again.
3. Open the Item Shop. Confirm the Christmas Pack appears (Dec 1–30 UTC) and the New Year's Pack appears (Dec 28–Jan 7 UTC); older Chapter 1 clients show them under `BRSpecialFeatured`, newer clients under `SpecialOffers`.
4. Buy the Christmas Pack with at least 1,200 V-Bucks. Confirm 1,200 is deducted, 600 is added back, the four rewards and gift box appear, and `multiUpdate` includes both `common_core` and `athena`. Try to buy it again: it must be rejected.
5. Try a pack with too few V-Bucks: it must be rejected and the balance must not change.
6. With `PROJECTR_ADMIN_API_KEY` set, check `/api/admin/progression/<account>`: offline overrides and online profiles must remain separate stores.
7. In Offline / Unlock-All mode, repeat steps 1–4 for a new account: V-Bucks still increase, rewards do not duplicate or error, and `QueryProfile` reflects the new balance.

## 5. XMPP, parties, and lobby

1. Start two clients with two different accounts (`-AUTH_LOGIN=accountA` and `-AUTH_LOGIN=accountB`) or use the launcher's account fields.
2. Confirm both connect to `ws://127.0.0.1:3552` and the backend logs XMPP session bind/login for both accounts.
3. Send a party invite from account A to account B. Confirm both clients receive presence updates and the party roster shows two members.
4. Change a locker slot on account A. Confirm account B sees the updated party member cosmetic after the backend sends `com.m.epicgames.mcp.profile_updated`.
5. Disconnect account B. Confirm account A receives offline presence and can requeue or leave the party.
6. If using the portal or Discord bot to equip an item, confirm the live client updates through XMPP without a relog.

## 6. Multiplayer and STW smoke checks

- `/multiplayer` in Discord shows the separate multiplayer edition details and can queue/stop a session when the launcher is running.
- Run the separate multiplayer edition (`PROJECTR_EDITION=multiplayer`) with its own data folder and ports; confirm Unlock-All is rejected and offline saves are not visible.
- Discord `/stw` lists missions; `/stw action:profile` shows the campaign; `/stw action:claim_venture level:<n>` claims one level once.
- Complete one STW mission in a client and confirm the backend stores the mission history and rewards.

## 7. Failure capture

When something fails, collect:

- The exact Fortnite build/CL and platform.
- Hook/game server log lines around the failure (pattern address, module base, exception).
- Backend request line and response status/body (redact tokens and keys).
- Whether the failure is a pattern miss, a null Unreal pointer, a TLS/HTTP mismatch, or a JSON shape mismatch.

Do not mark a build as supported until both a legacy and a modern build pass Sections 2–5.
