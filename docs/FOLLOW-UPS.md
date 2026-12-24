# Project R — Follow-up Ideas (after v1.2.0)

These are ideas for the next rounds, ordered by impact. None are promises or shipped features yet.

## P0 — Harden what is live

1. **Gameserver integration tests for the shield.** Host tests cover `ServerValidator` and `ServerShield`, but `gameserver_net.cpp` needs a small test harness that drives `HandleHello` → first `State` → hacked `State`, rapid `ReplicateFire`, and `ReplicateRespawn` with a hostile location. Assert that rejected packets never change `NetPlayer::Location` and never broadcast.
2. **Signed, expiring respawn tickets.** `ApproveRespawn` currently matches a location within 5 seconds and one use. A ticket bound to `(account, tick, spawn_id)` would remove coordinate replay and make future multi-spawn maps safer.
3. **Rate-limit State/Respawn/Hello per socket.** `RpcGuard` limits RPCs; the net layer should also limit malformed or repeated control packets to stop cheap CPU churn.
4. **Fuzz the token and heartbeat parsers.** Feed random tokens, oversized fields, malformed JSON, and NaN/Inf coordinates to `VerifySessionToken`, `EvaluateHeartbeat`, and `ValidatePlayerMovement` under sanitizers.

## P1 — Make the shield visible and explainable

5. **Live shield feed in the admin portal.** Show each account's suspicion score, recent flags, last corrected position, platform, and action. Add a "why was I flagged?" explain view for players.
6. **Replay snapshots as evidence.** `ServerValidator` already keeps rolling snapshots; expose them in replay metadata or an admin export so moderators can review movement around a flag.
7. **Configurable limits from `projectr_anticheat.toml`.** Let operators tune walk/sprint/vehicle speed, fire-rate interval, and kick thresholds without a rebuild, and surface the effective values in `ShieldStatusJson`.

## P1 — Platform and hardware confidence

8. **Translation-layer regression matrix.** Add test cases for Wine/Proton, CrossOver/GPTK, Rosetta 2, and VM frame spikes with realistic frame-time traces, including 20k+ teleport samples that must still be rejected.
9. **Automated console/mobile smoke scripts.** Turn each LAN-bridge guide into a script that checks DNS/proxy config, Root CA trust, token issuance, and a heartbeat round-trip. Label results "verified" only when a real device run passes.
10. **Hardware tier snapshot tests.** Lock the desktop/handheld/VM preset numbers in tests so a future performance tweak cannot silently drift.

## P2 — Product polish

11. **Replay start event wiring.** Connect the `Warmup → InProgress` transition to the replay recorder and add a backfill tool for match metadata.
12. **Signed `latest.json` and rollback channel.** Sign the launcher update manifest and let users pin a previous known-good version.
13. **Sprite pack previews.** Add an admin gallery for the 16,717 sprites and per-offer icon health checks for the Mega-Shop.
14. **One-command local stack.** Add a `project-r-shield doctor --fix` or launcher button that checks ports, DLL hashes, Root CA, and backend health in one pass.
15. **More Discord slash commands.** Expose season status, FNCS schedule, and Shield status summaries in the bot.
