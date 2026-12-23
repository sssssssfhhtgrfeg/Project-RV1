# Project R v2 — companion, version packs, diagnostics and doctor

This release adds the v2/v3 foundation: a LAN companion web app for phones and
Chromebooks, version packs for future seasons, stateful backend services,
crash grouping, diagnostics, a bind guard, and a `doctor` command.

## Highlights

### Version packs (`version-packs/`)
- 24 built-in packs for `OT1` – `v44.10`, also stored as editable JSON files.
- New backend routes: `GET /api/projectr/versions`, `GET /api/projectr/versions/:version`.
  `/fortnite/api/versioncheck` now includes the resolved pack.
- Exact match → directory pack, then built-in pack. No exact match → nearest
  lower pack, marked `fallback: true`. Builds above `44.10` are marked
  `supported: false`.
- CLI: `ProjectR-Shield versions --dir version-packs --version 44.10`,
  `ProjectR-Shield export-version-packs version-packs`.
- Every bundle ships `version-packs/` and `README.md`.
- New season path: copy `_template.json` to `<version>.json`, edit, run tests
  and `doctor`, test on real hardware. A pack cannot fix protocol, encryption
  or client-check changes.

### LAN companion (`/companion`)
- Mobile-first web app (installable PWA shell) for iPhone, Android and
  Chromebook browsers. Read-only view of status, version pack, inventory,
  players, servers, events and shop rotation.
- Pairing: Admin dashboard → Companion → **Pair a phone**. 6-character code,
  QR code, 5-minute expiry, single use.
- Device tokens: `prc_...`, valid 30 days, stored in redb as SHA-256 hashes
  only. Revoke any device from the dashboard.
- Routes: `GET /companion`, `GET /companion/manifest.webmanifest`,
  `GET /companion/sw.js`, `GET /companion/icon.svg`,
  `POST /companion/api/pair/claim`, `GET /companion/api/state`.
- Admin routes: `POST /admin/api/companion/pair/start`,
  `GET /admin/api/companion/devices`, `DELETE /admin/api/companion/devices/:id`.
- The phone must reach the backend over the LAN (enable the LAN bridge, set a
  private `lan_host_ip`). Pairing shows a "loopback only" note otherwise.

### Stateful backend services
- EULA tracking with per-account acceptance persisted in redb.
- Data Router events stored (last 200 kept) with admin listing.
- Access grants recorded per account.
- Waiting-room queue controlled by an admin (`POST /api/projectr/admin/queue`);
  `/waitingroom/api/waitingroom` returns 204 when off, else position, wait time
  and `Retry-After`.

### Crash grouping, diagnostics, dashboard
- Crash reports grouped by signature (explicit signature, module/function +
  exception code, or first message line with hex addresses masked).
- `GET /admin/api/overview` adds `crashGroups`, `queue`, `companionDevices`,
  `versionPack`.
- `GET /admin/api/diagnostics` downloads `projectr-diagnostics.json` with
  sanitized config, counts, crash groups, version pack state and which secret
  environment variables are set (names only). No tokens or secrets.
- Admin dashboard: Companion tab, crash-group table, queue controls and a
  Download diagnostics button.

### Safety and operations
- Bind guard: `PROJECTR_BIND_HOST` may only be loopback or private LAN unless
  `PROJECTR_ALLOW_PUBLIC_BIND=1`. Public addresses are refused at startup.
- `ProjectR-Shield doctor` checks config, build version, version pack, database
  folder, bind host, LAN bridge IP, anti-cheat config, Root CA, backend `/health`
  and local ports.
- CI: `windows-build.yml` runs the Rust tests, saves `msvc-build.log` on
  failure, builds `ProjectR_GS.dll`/`ProjectR-E2E.exe`, verifies exports and
  bundle contents, runs both E2E tests and uploads `ProjectR-Windows-PC-Handheld`,
  `e2e-test-result` and `windows-build-logs`. `ci.yml` runs Linux tests, version
  pack checks and `doctor`. `bundles-linux-macos.yml` builds the Linux and macOS
  bundles on tags and manual start. The old `build_release.yml` was removed.

## Verification done in this change (Linux cloud VM)

- `cargo test -p project-r-shared -p project-r-shield -p project-r-backend`
  passes (shared: 12 tests; shield: 26; discord bot: 1; backend: 42), including new tests for
  version packs, companion pairing and device tokens, EULA/Data Router/queue
  state, crash grouping, and `doctor`.
- `cargo check -p project-r-launcher -p project-r-discord` passes.
- Live smoke test of `ProjectR-Backend` (53 checks): health, EULA, grants,
  Data Router (incl. 413 and admin list), queue/waiting room, version packs and
  fallback, companion page/manifest/sw/icon, pairing start/claim (single use),
  device state, device list/revoke, forged token rejection, crash grouping,
  overview fields, diagnostics download with secret-leak check, persistence
  across restart, and the bind guard refusing a public address.
- Admin and companion page scripts pass `node --check`.
- `PROJECTR_SKIP_RUST=1 bash build_release.sh` builds all seven bundles with
  `version-packs/` inside; `build_release.ps1` parses with PowerShell 7.
- Not verified here: real phones/Chromebooks on a LAN, Windows MSVC compile
  (CI run on main failed at the MSVC step; logs need a signed-in GitHub view),
  Windows MSVC build of `project-r-shield`/`project-r-backend` with the new
  `qrcode` crate, real Fortnite clients, and the new endpoints against Epic's
  real protocol expectations.

## Known limits

- The companion is read-only and LAN-only by design.
- EULA, Data Router, grant-access and waiting-room responses use Project R's
  own JSON shapes. They were tested against Project R clients, not a live
  Fortnite client.
- Version packs are data. They do not change protocol or encryption behavior.
- Installer/EXE code signing and GitHub Release publishing are still not set up.
