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

## Add a new season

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

1. An exact version match in this folder wins.
2. An exact version match in the built-in packs comes next.
3. If no exact pack exists, the nearest lower pack is used and marked
   `fallback: true` (`exact: false`). Example: `43.10` resolves to `40.00`.
4. A build outside `OT1 – 44.10` is marked `supported: false`.

Set `PROJECTR_VERSION_PACKS_DIR` to load packs from another folder. The loader
also finds `version-packs/` next to the working directory automatically.

## Limits (be honest)

A pack cannot fix a new protocol, a changed encryption scheme or new client
checks. A new season can still need code changes and real-device testing.
Packs remove the data work; they do not remove verification.

## Regenerate the built-in pack files

```bash
ProjectR-Shield export-version-packs version-packs
```
