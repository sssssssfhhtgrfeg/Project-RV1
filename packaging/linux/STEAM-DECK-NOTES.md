# Project R — Linux & Steam Deck Notes (Proton / Wine)

For Steam Deck, SteamOS, and x86_64 Linux desktop systems that run the Windows
Fortnite client through Proton or Wine.

## Bundle files

- `ProjectR-Backend`, `ProjectR-Bot` — native Linux binaries (when built on Linux).
- `ProjectR-Launcher` — native Linux GUI launcher (optional).
- `ProjectR-Shield` — Root CA, connection plan and diagnostic tool.
- `install-projectr.sh` — copies the bundle to `~/.local/share/ProjectR`, adds an
  app-menu entry, and starts the launcher when present.
- `launch-steamdeck.sh` — sets the Project R environment and starts the
  backend (and launcher when present).
- `ProjectR.toml`, `projectr_anticheat.toml`, `ProjectR_RootCA.crt`, `connection-plan.json`.

## Quick start

```sh
tar -xzf ProjectR-Linux-SteamDeck.tar.gz
cd ProjectR-Linux-SteamDeck
chmod +x *.sh ProjectR-* 2>/dev/null || true
./install-projectr.sh        # installs and starts the launcher
# or run in place:
./launch-steamdeck.sh
```

A tar built on Windows has scripts and configs only. Build the Rust workspace on
Linux (`cargo build --release --workspace`) to get the native binaries.

The script exports:

```sh
WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b"
PROJECTR_PLATFORM=linux_steam_deck
PROJECTR_PERF_PROFILE=auto
```

It starts `ProjectR-Backend` in the background (log:
`/tmp/projectr-backend.log`) and then runs `ProjectR-Launcher` if present. Set
`PROJECTR_NO_LAUNCHER=1` to skip the launcher.

## Steam launch options

In Steam, open the Fortnite entry, Properties, Launch Options, and paste:

```text
WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b" PROJECTR_PLATFORM=linux_steam_deck PROJECTR_PERF_PROFILE=auto %command% -saveddirsuffix=ProjectR -epicportal -skippatchcheck
```

`WINEDLLOVERRIDES` loads the Project R DLLs as native overrides and keeps Wine's
own `dxgi`/`d3d11` and `winegstreamer` paths predictable.

## Anti-cheat on Linux / Steam Deck

Anti-cheat is enabled by default and supports Linux and Steam Deck. It never
blocks Linux, Wine, Proton, or a virtual machine. Proton/Wine layers and tools
such as `winegstreamer`, `libwine`, `ntdll.so`, `dxvk`, `d3d11.so`/`d3d12.so`,
`vkd3d-proton`, `gamescope`, `mangohud`, `vkbasalt`, `gamemode`, Steam overlay,
and the Steam runtime are explicitly allowed. Unknown non-cheat libraries are
not flagged either.

It only reacts to cheat signals: known injected cheat modules/tools, impossible
movement or speed, fire-rate/damage anomalies, packet or inventory mutation
floods, forged session tokens, and banned accounts. Session tokens use
`PROJECTR_SHIELD_SECRET` when set; otherwise the backend creates a local secret
on first start. Configure rules in `projectr_anticheat.toml`; disable with
`enabled = false` or `PROJECTR_ANTICHEAT_ENABLED=0`. Honest status: engine and
exemption tests pass locally; live enforcement inside Fortnite on Linux or
Steam Deck hardware is not tested yet.

## Performance scaling

The backend passes the performance profile to the game server through
environment variables (`PROJECTR_PERF_PROFILE`, `PROJECTR_TICK_RATE`,
`PROJECTR_CULL_DISTANCE`, `PROJECTR_AI_HZ`). On handhelds the server reduces
tick rate, network relevancy distance, and AI/NPC update frequency based on
active player count and the weakest connected client platform.

## Limits

- Steam Input, gamescope overlays, and MangoHud work without restrictions.
- The Windows DLLs are built with MSVC. If `ProjectR_Hook.dll` and
  `ProjectR_GS.dll` are absent from this bundle, build them on Windows first or
  copy them into `release_bin/` and rerun `build_release.sh`.
- Not tested on physical Steam Deck hardware in this build environment.
