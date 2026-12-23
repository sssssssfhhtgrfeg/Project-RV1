# Version packs

Each JSON file in this folder describes how Project R handles one Fortnite build.
Version packs are the "new season" path: **add or edit a pack, run the checks,
ship**. No Rust or C++ change is needed while the new build only changes data
(version label, playlists, feature switches, offline launch arguments).

## Files

- `44.10.json`, `OT1.json`, ... — one pack per supported build (24 builds,
  `OT1` – `v44.10`). The files in this folder are generated from the built-in
  presets and **override** the built-in packs with the same version.
- `_template.json` — starting point for a new build. Files whose name starts
  with `_` are ignored by the loader.
- `index.json` — list of packs in this folder for auto-sync clients. Written by
  `ProjectR-Shield export-version-packs`. The loader ignores it.
- `README.md` — this file.

## Pack fields

| Field | Meaning |
| --- | --- |
| `schema` | Must be `1`. The loader rejects other values. |
| `version` | Build version: `44.10`, `45.00`, `OT1`, ... (`v44.10` is accepted and normalized). |
| `seasonNum` | Season number (`0` only for legacy OT builds). |
| `label` | Human-readable name shown in the launcher, admin dashboard and companion. |
| `engineLabel` | Engine label such as `UE 5.6`. |
| `ueGeneration` | `ue4_legacy`, `ue4_late`, `ue5_early`, `ue5_four` or `ue5_current`. |
| `defaultPlaylist` | Default playlist id. Must also appear in `playlists`. |
| `playlists` | Playlist ids offered for this build. |
| `features.locker_v4` | Use the Locker v4 endpoints. |
| `features.iostore` | Build uses IoStore containers. |
| `features.creative_v2` | Creative v2 discovery surfaces. |
| `features.mobile_bridge` | Allow the iOS/Android LAN bridge. |
| `features.shop_ai` | Use the generated daily Item Shop rotation. |
| `offlineArgs` | Launch arguments added by the iOS/Android patch scripts. |
| `notes` | Free text (for example "untested on real hardware"). |

## Auto packs (new seasons with no manual work)

If a build has no exact pack, Project R makes one when it first sees the build:
a versioncheck, `GET /api/projectr/versions/<version>`, an admin season change
or a launcher remote build change. The auto pack takes `engineLabel`,
`ueGeneration`, the feature switches and the default playlist from the next
lower preset. It is saved to `ProjectR_Data/version-packs/<version>.json`
(`PROJECTR_AUTO_PACKS_DIR` changes that folder), so the curated
`version-packs/` folder stays clean.

- New builds such as `45.00`, `52.30` or `OT12` are accepted while auto packs
  are on (default). Set `PROJECTR_AUTO_PACKS=0` to return to the strict
  `OT1 – 44.10` range.
- `/fortnite/api/versioncheck` adds `supportLevel` (`official`, `auto`, `pack`
  or `none`) and `officialSupported`.
- The label says `auto pack (not tested)` and the notes say the pack was not
  tested on real hardware. Add a reviewed pack in `version-packs/` to replace
  it after testing on a real client.
- Make one pack by hand: `ProjectR-Shield auto-pack 45.00 [--dir DIR]`.
- Auto packs are data only. They cannot fix a changed protocol or new client
  checks.

## Pack feed sync (new reviewed packs without a new release)

`ProjectR-Shield export-version-packs version-packs` writes `index.json` next
to the pack files. Push that folder to the repository and clients can pull new
packs from it:

- **Backend (automatic):** at startup and every 6 hours the backend downloads
  `index.json` and every new pack from the feed. Existing files are never
  overwritten. The last result is stored as `packSyncLast` (overview and
diagnostics). `PROJECTR_PACK_SYNC=0` turns this off. `PROJECTR_PACK_SYNC_URL`
sets another feed URL; the default is
  `https://raw.githubusercontent.com/sssssssfhhtgrfeg/Project-RV1/main/version-packs`.
- **Manual:** `ProjectR-Shield sync-packs [--url URL] [--dir DIR]`, or
  `POST /api/projectr/versions/sync` with an admin bearer token and an optional
  body `{"url": "https://.../version-packs"}`.
- **Launcher:** `ProjectR-Launcher --auto-update` checks the update manifest,
  downloads and SHA-256-verifies a newer launcher, stages it (replaces and
  restarts on Windows), and syncs packs. `--no-packs` skips the pack sync.
  `PROJECTR_UPDATE_MANIFEST_URL` overrides the manifest URL.
- Feed sync uses the `curl` command (included with Windows 10+, Linux and
  macOS).

## Add a new season by hand

1. Copy `_template.json` to `<version>.json` (for example `45.00.json`).
2. Fill in `version`, `seasonNum`, `label`, `engineLabel`, `ueGeneration`,
   `defaultPlaylist`, `playlists`, `features` and `offlineArgs`.
3. Check it:

   ```bash
   ProjectR-Shield versions --dir version-packs --version 45.00
   ProjectR-Shield doctor --packs-dir version-packs
   cargo test -p project-r-shared version_packs
   ```

4. Start the backend and open `GET /api/projectr/versions/45.00` or check
   `/companion` on a paired phone.
5. Test on real hardware before you call the build supported.

## How packs are chosen

1. An exact version match in this folder (or `PROJECTR_VERSION_PACKS_DIR`) wins.
2. An exact version match in `ProjectR_Data/version-packs/` (auto packs and
   synced packs) comes next.
3. An exact version match in the built-in packs comes next.
4. If no exact pack exists and auto packs are enabled, a pack is made and
   saved to `ProjectR_Data/version-packs/`.
5. If auto packs are off, the nearest lower pack is used and marked
   `fallback: true` (`exact: false`). Example: `43.10` resolves to `40.00`.
6. With auto packs off, a build outside `OT1 – 44.10` is marked
   `supported: false`. With auto packs on, a valid unseen build is accepted as
   an auto pack (`supportLevel: "auto"`).

Set `PROJECTR_VERSION_PACKS_DIR` to load curated packs from another folder. The loader also finds `version-packs/` next to the working directory
automatically. `PROJECTR_AUTO_PACKS_DIR` sets the auto/synced pack folder
(default `ProjectR_Data/version-packs`).

## C++ game server

`ProjectR_GS.dll` reads the same pack files through `version_pack.{h,cpp}`:

- **Search order:** `<DLL folder>/version-packs`,
  `<DLL folder>/ProjectR_Data/version-packs`, `PROJECTR_VERSION_PACKS_DIR`,
  `PROJECTR_AUTO_PACKS_DIR`, `./version-packs`, `./ProjectR_Data/version-packs`.
  An exact `<version>.json` wins. If no exact pack exists, the nearest lower
  pack is used and marked `exact: false`.
- `ProjectR_GS_SetBuildVersion` and server start load the pack for the active
  build. The pack playlists are registered in `PlaylistRegistry` (tag
  `pack:<version>`) and the pack `defaultPlaylist` is applied unless
  `PROJECTR_PLAYLIST` or `ProjectR_GS_SetPlaylist` chose one explicitly.
- `ProjectR_GS_DiscoveryJson` includes a `versionPack` object. The export
  `ProjectR_GS_VersionPackJson` returns that JSON on its own.
- `ProjectR-E2E.exe --e2e-test` has a version-pack step: it sets build `44.10`,
  checks that the pack is loaded and exact, that season 44 matches, and that
  the default playlist is registered and active. It then restores the previous
  build.
- Auto packs and feed sync stay in the Rust backend. The C++ server reads the
  pack files that exist on disk, so run it from the bundle folder (or set
  `PROJECTR_VERSION_PACKS_DIR`). Packs are data only; a new protocol or new
  client checks still need code changes and real-device tests.

## Limits (be honest)

A pack cannot fix a new protocol, a changed encryption scheme or new client
checks. A new season can still need code changes and real-device testing.
Packs remove the data work; they do not remove verification.

## Regenerate the built-in pack files and the index

```bash
ProjectR-Shield export-version-packs version-packs
```

This writes the 24 built-in packs plus `index.json`. Run it again after you
add or edit a curated pack so feed clients can see it.
