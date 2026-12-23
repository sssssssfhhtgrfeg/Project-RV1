# Project R Multiplayer edition

Multiplayer is a **separate edition** of Project R. It has its own installer,
backend server, config, ports, data folder, site, and release bundles. It does
not read or write the offline edition files.

> Status: the split is implemented in config, portal code, installer scripts,
> and build scripts. A live two-client match was **not** tested in this
> environment. Project R is offline-oriented and does not connect to live
> Fortnite services or bypass live anti-cheat.

## Rules

- **Progression mode only.** Unlock All is disabled in the multiplayer edition.
  The portal API rejects `unlock_all`, the vault is forced to `progression`,
  and the default multiplayer config sets `progression_mode = "progression"`.
- **No sync with offline.** Multiplayer stores data in `multiplayer_data/`
  (or the folder named by `PROJECTR_MULTIPLAYER_DATA_DIR`). The offline edition
  keeps `ProjectR_Data/` and `cache/cosmetics/`.
- **Separate ports** so offline and multiplayer can run side by side:

  | Service | Offline | Multiplayer |
  | --- | --- | --- |
  | Portal (Node) | 3000 | 3100 |
  | HTTP/EOS backend | 3551 | 3651 |
  | XMPP WebSocket | 3552 | 3652 |
  | Admin API | 3553 | 3653 |
  | Game server UDP | 7777 | 7778 |
  | Orchestrator UDP base | 7777 | 7780 |

- **Separate install path.** Offline installs to
  `%LOCALAPPDATA%\Programs\Project R`. Multiplayer installs to
  `%LOCALAPPDATA%\Programs\Project R Multiplayer`. The Linux server installs to
  `/opt/projectr-multiplayer` as service `projectr-multiplayer`.
- Keep every multiplayer port on loopback or a private LAN/Tailscale network.
  Never expose it to the public internet.

## Windows (both offline and multiplayer on one PC)

1. Download `ProjectR-Multiplayer-Windows.zip` from the latest release and
   extract it.
2. Run `Install-ProjectR-Multiplayer.bat`. It copies files to its own folder and
   adds a **Project R Multiplayer** shortcut.
3. Start **Project R Multiplayer** (`Launch-ProjectR-Multiplayer.bat`). It sets
   `PROJECTR_EDITION=multiplayer`, uses `multiplayer_data\`, and starts the
   backend with the multiplayer `ProjectR.toml` (ports 3651-3653, UDP 7778).
4. The offline **Project R** shortcut still uses its own folder, `ProjectR_Data`,
   and ports 3000/3551. Run both at the same time if you want.
5. Open the separate multiplayer site:
   https://project-r-multiplayer-42pxnu.freebuff.site (or the URL shown in the release).

## Linux dedicated server

```bash
tar -xzf ProjectR-Multiplayer-Linux-Server.tar.gz
cd ProjectR-Multiplayer-Linux-Server
sudo ./setup-multiplayer-server.sh                 # loopback only
sudo ./setup-multiplayer-server.sh --bind 100.x.y.z # private Tailscale IP
```

The installer puts the binary in `/opt/projectr-multiplayer`, writes
`ProjectR.toml` with progression mode only, uses
`/opt/projectr-multiplayer/multiplayer_data`, and enables the
`projectr-multiplayer` systemd service. It does not touch `/opt/projectr` or
offline data.

## Build the separate bundles

```bash
bash build_multiplayer.sh
```

Outputs:

- `dist/ProjectR-Multiplayer-Windows.zip`
- `dist/ProjectR-Multiplayer-Linux-Server.tar.gz`

Both scripts use `PROJECTR_EDITION=multiplayer`. If you run the Node portal for
the multiplayer edition, also set:

```bash
PROJECTR_EDITION=multiplayer
PROJECTR_MULTIPLAYER_DATA_DIR=/opt/projectr-multiplayer/multiplayer_data
PORT=3100
PROJECTR_HTTP_PORT=3651
```

## Separate site

The multiplayer site source is in `website-multiplayer/`. It has no shared
scripts, cookies, analytics, or data with the offline site. It links to the
offline site only as a normal external link.

## Not verified

- Live multiplayer party/match flow on real game clients.
- Windows cloud PC / VM play.
- A real Windows install or systemd server install from these new scripts in
  this build environment. The shell scripts pass `bash -n` only.
