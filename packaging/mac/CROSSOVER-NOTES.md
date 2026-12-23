# Project R — Apple Silicon Mac Notes (CrossOver / GPTK / Rosetta 2)

Applies to Apple Silicon Macs (M1, M2, M3, M4, M5) running a Windows Fortnite
build through CrossOver, the Game Porting Toolkit (GPTK), or a Rosetta 2
translation prefix.

## Bundle files

- `Install-ProjectR.command` — copies the bundle to `~/Applications/Project R`,
  clears the macOS quarantine flag, marks scripts executable, and prints the next
  steps (or starts `ProjectR-Launcher` when it is present).
- `launch-crossover.sh` — starts the game through a CrossOver/GPTK `wine64`
  loader with Project R launch arguments (`-saveddirsuffix=ProjectR`,
  `-epicportal`, `-skippatchcheck`).
- `patch-crossover-bottle.sh` — prepares a CrossOver bottle: writes
  `projectr-bottle-env.sh`, creates `etc/ssl/certs/`, and copies
  `ProjectR_RootCA.crt` there.
- `ProjectR_RootCA.crt` — Root CA for the LAN HTTPS bridge (only needed when
  connecting to a LAN bridge; a local backend on `127.0.0.1` works without it).
- `connection-plan.json` — platform connection plan.
- `ProjectR.toml`, `projectr_anticheat.toml`.

macOS (Mach-O) builds of the Rust backend are not produced on Linux or Windows
hosts. If no macOS binary is present in the bundle (check `README-BUNDLE.txt`),
run the backend on another machine on the LAN and set
`PROJECTR_BACKEND_URL=http://<lan-ip>:3551`, or build the workspace on macOS with
`cargo build --release --workspace` and copy `target/release/ProjectR-*` into
`~/Applications/Project R/`.

## 1. Patch the bottle

```sh
./patch-crossover-bottle.sh --bottle "$HOME/Library/Application Support/CrossOver/Bottles/ProjectR"
```

The script writes `<bottle>/projectr-bottle-env.sh` with:

```sh
WINEDLLOVERRIDES="ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b"
PROJECTR_SHIELD_PLATFORM=mac_apple_silicon
PROJECTR_PERF_PROFILE=auto
CX_BOTTLE=ProjectR
```

Source that file before launching, or let `launch-crossover.sh` set the same
variables.

## 2. Launch

```sh
export PROJECTR_BACKEND_URL="http://127.0.0.1:3551"   # or http://<lan-ip>:3551
./launch-crossover.sh "/path/to/FortniteGame/Binaries/Win64/ProjectRClient-Win64-Shipping.exe"
```

`launch-crossover.sh` tries `PROJECTR_CROSSOVER_BIN`, then the default
CrossOver, Game Porting Toolkit, and Homebrew `wine64` paths. If no loader or
game binary exists it prints the required steps and exits non-zero.

## 3. Shield behavior on Mac

ProjectR-Shield explicitly whitelists translation and capture libraries so they
are never flagged as injected cheat DLLs:

- `libMoltenVK`, `MoltenVK`, `D3DMetal`, `wine64-preloader`, `wine-preloader`,
  `libwine`, `wine32on64`, `ntdll.so`, CrossOver, GPTK, Rosetta, and the usual
  macOS frameworks.

Frame-time handling on Mac is normalized:

- Frame delta samples are clamped with a wider cap (`median * 5 + 60 ms`).
- The spike fraction (`raw dt - normalized dt`) grants a distance allowance to
  movement checks. A Rosetta/CrossOver frame spike therefore does not become a
  speedhack or teleport flag.
- Time-desync scoring from raw dt is disabled on translation layers.

Suspicion still applies to real violations: blocked cheat tools, impossible
movement over sustained intervals, combat trace anomalies, packet floods, and
inventory/build rate abuse.

## Limits

- Tested in unit tests on the Rust shield engine; not tested on a physical
  Apple Silicon Mac in this build environment.
- CrossOver and GPTK update their binary paths between versions. Set
  `PROJECTR_CROSSOVER_BIN` if the automatic lookup misses your install.
- Anti-cheat for macOS relies on server-side heartbeats plus module names; it
  cannot read Windows Authenticode signatures inside CrossOver.
