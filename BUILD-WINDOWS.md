# Project R — Windows (MSVC) Build Guide

Hand-off guide for building the real Windows files on a Windows machine.
Use this file if you have MSVC / Visual Studio Build Tools and need to produce
`ProjectR_GS.dll`, `ProjectR-E2E.exe`, the Rust `.exe` files, `ProjectR_Hook.dll`,
and the seven release bundles.

> **Status:** the project files, solution, and scripts are ready. No MSVC build
> has run yet. The C++ sources were only stub-compiled on Linux with `g++` and
> small fake Windows headers. Expect to fix real MSVC compile/link errors on
> the first run. Do not remove features or exports to make it build.

## 0. Get the right code

`main` contains the current code: commit `3bd87d1` (merged from PR #3) has the
Windows build fixes, installers, iOS/Android support, and the bot fix. This
file, `BUILD-WINDOWS.md`, is in branch `freebuff/7594475e4c013e5a38ca830f`
until its own PR is merged into `main`.

```powershell
git clone https://github.com/sssssssfhhtgrfeg/Project-RV1.git
cd Project-RV1
git checkout main
# If BUILD-WINDOWS.md is not in your checkout yet, get the branch that adds it:
git fetch origin freebuff/7594475e4c013e5a38ca830f
git checkout freebuff/7594475e4c013e5a38ca830f
```

## 1. Required tools (Windows 10/11 x64)

| Tool | Why | Notes |
|---|---|---|
| **Visual Studio 2022 Build Tools** (or VS 2022 Community) | MSVC compiler `cl.exe`, linker `link.exe`, MSBuild, `dumpbin` | Workload: **Desktop development with C++** |
| **MSVC v143 build tools (x64/x86)** | Compiles `project-r-gameserver` and `project-r-e2e` | Included in the workload above |
| **Windows 10/11 SDK** | Real Windows headers and import libraries (`winhttp.lib`, `ws2_32.lib`) | Install a current SDK (for example 10.0.22621 or newer) |
| **Rust (stable, `x86_64-pc-windows-msvc`)** via rustup | Builds `ProjectR-Launcher.exe`, `ProjectR-Backend.exe`, `ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR_Hook.dll` | https://rustup.rs — default host toolchain on Windows is MSVC |
| **Git** | Clone the branch | |
| **.NET 10 SDK** (optional) | `project-r-backporter.exe` for Backport Studio | Skip if not needed |
| **Inno Setup 6** (optional) | Builds `ProjectR-Setup-Windows-x64.exe` | Skip; the zip with `Install-ProjectR.bat` is the default |
| **PowerShell** | Runs `build_release.ps1` | Windows PowerShell 5.1 or PowerShell 7+ |

Open **Developer PowerShell for VS 2022** (or the **x64 Native Tools Command
Prompt for VS 2022**) in the repository root. That prompt puts `cl`, `link`,
`msbuild`, and `dumpbin` on `PATH`.

Quick checks:

```powershell
cl            # must print the Microsoft C/C++ compiler banner
msbuild -version
cargo --version
rustc -vV                  # the 'host:' line must say x86_64-pc-windows-msvc
```

## 2. What MSVC builds and what it does not

- **MSVC / MSBuild** builds only the C++ projects:
  - `project-r-gameserver\project-r-gameserver.vcxproj` → `ProjectR_GS.dll`
  - `project-r-gameserver\project-r-e2e.vcxproj` → `ProjectR-E2E.exe`
- **Cargo** builds the Rust files: the four `.exe` programs and
  `ProjectR_Hook.dll` (crate `project-r-hook`, `crate-type = ["cdylib"]`,
  output `target\release\ProjectR_Hook.dll`).
- **Running MSVC alone is not enough** for a playable Windows bundle. Run the
  Cargo step too.

Both C++ projects compile the same 17 sources. Keep it that way:

- `project-r-gameserver.vcxproj` includes `dllmain.cpp` (DLL entry + 22
  `ProjectR_GS_*` exports). It must not include `e2e_main.cpp`.
- `project-r-e2e.vcxproj` includes `e2e_main.cpp` (`main`). It must not include
  `dllmain.cpp`.
- Shared sources: `anticheat.cpp`, `bots.cpp`, `crash_handler.cpp`,
  `creative.cpp`, `e2e_test.cpp`, `events.cpp`, `gamemodes.cpp`,
  `gameplay_modern.cpp`, `gameserver_net.cpp`, `hardware_scaler.cpp`,
  `metaverse.cpp`, `npcs.cpp`, `playlist_registry.cpp`, `rewards.cpp`,
  `stw.cpp`, `ue_reflection.cpp`.
- Build settings in both projects: toolset `v143`, C++20 (`stdcpp20`), x64,
  `/utf-8`, `WIN32_LEAN_AND_MEAN;NOMINMAX`, link `winhttp.lib;ws2_32.lib`.
- `project-r-gameserver.sln` contains both projects, so one `msbuild` command
  builds both.

## 3. Build commands (run from the repository root)

```powershell
# 1. Rust binaries + ProjectR_Hook.dll -> target\release\
cargo build --release --workspace

# 2. C++ game-server DLL + E2E runner -> project-r-gameserver\x64\Release\
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64

# 3. Optional Backport Studio helper -> target\release\project-r-backporter.exe
dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o target\release

# 4. Build all seven bundles into dist\ (reuses the binaries above)
powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust -LanIp 192.168.1.50
```

Replace `192.168.1.50` with the host's private LAN IP, or use `127.0.0.1` for a
single-PC setup.

Notes:

- `build_release.ps1` also builds Rust itself if you omit `-SkipRust`. It builds
  the launcher by default; add `-SkipLauncher` to skip the GUI launcher.
- `build_release.ps1` looks for files here (in this order):
  - `.exe` and `ProjectR_Hook.dll`: `release_bin\`, `release_bin\windows\`,
    `project-r-gameserver\x64\Release\`, `dist\backporter\`, `target\release\`,
    `target\debug\`.
  - `ProjectR_GS.dll`: `release_bin\`, `project-r-gameserver\x64\Release\`,
    `project-r-hook\x64\Release\` (not used by the Rust hook), `target\release\`.
- `ProjectR_Hook.dll` is a **Rust** cdylib. Do not look for it in
  `project-r-hook\x64\Release\`.
- `Cargo.lock` is not committed (ignored by project rules), so Cargo resolves
  current crate versions. If a new dependency version fails, fix or pin it.

## 4. Expected files

| File | Location | Built by |
|---|---|---|
| `ProjectR_GS.dll` | `project-r-gameserver\x64\Release\` | MSVC / MSBuild |
| `ProjectR-E2E.exe` | `project-r-gameserver\x64\Release\` | MSVC / MSBuild |
| `ProjectR-Launcher.exe` | `target\release\` | Cargo (`project-r-launcher`) |
| `ProjectR-Backend.exe` | `target\release\` | Cargo (`project-r-backend`) |
| `ProjectR-Bot.exe` | `target\release\` | Cargo (`project-r-discord`) |
| `ProjectR-Shield.exe` | `target\release\` | Cargo (`project-r-shield`) |
| `ProjectR_Hook.dll` | `target\release\` | Cargo (`project-r-hook`) |
| `project-r-backporter.exe` | `target\release\` | .NET (optional) |
| Seven bundles | `dist\` | `build_release.ps1` |

Bundles in `dist\`:

- `ProjectR-Windows-PC-Handheld.zip`
- `ProjectR-Linux-SteamDeck.tar.gz`
- `ProjectR-Mac-AppleSilicon.zip`
- `ProjectR-Xbox-DevMode.zip`
- `ProjectR-PS4-PS5-JB.zip`
- `ProjectR-iOS-iPhone-iPad.zip`
- `ProjectR-Android-APK.zip`

The Windows zip must contain: `ProjectR-Launcher.exe`, `ProjectR-Backend.exe`,
`ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR_Hook.dll`,
`ProjectR_GS.dll`, `ProjectR-E2E.exe`, `project-r-backporter.exe` (if built),
`Install-ProjectR.bat`, `Launch-ProjectR.bat`, `WINDOWS-NOTES.md`,
`README-BUNDLE.txt`, `ProjectR.toml`, `projectr_anticheat.toml`,
`ProjectR_RootCA.crt`, `connection-plan.json`.

`README-BUNDLE.txt` must have **no `NOT INCLUDED` lines** for the required
files. A Linux-built bundle has scripts only; a correct Windows build fills
all of them.

The four other bundles need the Windows DLLs too:
`ProjectR_Hook.dll` and `ProjectR_GS.dll` are used by the Win64 game under
Proton (Linux/Steam Deck) and CrossOver/GPTK (Mac). Copy them next to the
game's Win64 exe (see `STEAM-DECK-NOTES.md` and `CROSSOVER-NOTES.md`).

## 5. Verification checklist

Run from the repository root in the Developer PowerShell unless a step says
otherwise. Stop and fix on the first failure.

### 5.1 C++ build artifacts

- [ ] `project-r-gameserver\x64\Release\ProjectR_GS.dll` exists.
- [ ] `project-r-gameserver\x64\Release\ProjectR-E2E.exe` exists.
- [ ] `dumpbin /exports project-r-gameserver\x64\Release\ProjectR_GS.dll`
      lists exactly these 22 exports (C names, no name mangling):
      `ProjectR_GS_Init`, `ProjectR_GS_Shutdown`, `ProjectR_GS_GetTickRate`,
      `ProjectR_GS_GetTickCount`, `ProjectR_GS_SetPlaylist`,
      `ProjectR_GS_SetBuildVersion`, `ProjectR_GS_SetBotCount`,
      `ProjectR_GS_CurrentPlaylist`, `ProjectR_GS_ApplyHostCommand`,
      `ProjectR_GS_RescanUniverse`, `ProjectR_GS_PushDiscovery`,
      `ProjectR_GS_DiscoveryJson`, `ProjectR_GS_AuthorizeAdmin`,
      `ProjectR_GS_NetPlayerCount`, `ProjectR_GS_TriggerEvent`,
      `ProjectR_GS_EndEvent`, `ProjectR_GS_ActiveEventJson`,
      `ProjectR_GS_EventsCatalogJson`, `ProjectR_GS_PerformanceJson`,
      `ProjectR_GS_SetActivePlayerCount`, `ProjectR_GS_LastCrashReportPath`,
      `ProjectR_GS_RunE2ETest`.
- [ ] Both projects built for `Release|x64` with zero errors. Fix all errors;
      warnings in `/SDL` or `/W3` are acceptable only if the build finishes.

### 5.2 E2E runner

- [ ] Offline:
      ```powershell
      .\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --offline
      ```
      Prints `PASS` lines and exits with code 0 (`$LASTEXITCODE` = 0). HTTP
      steps are reported as skipped. Offline mode uses the in-memory UDP path.
- [ ] Online (uses real WinHTTP + Winsock against the Rust backend):
      ```powershell
      .\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --backend .\target\release\ProjectR-Backend.exe
      ```
      Exits with code 0. If it fails, capture the FAIL line and the backend log.

### 5.3 Rust binaries and hook DLL

- [ ] `target\release\ProjectR-Launcher.exe`, `ProjectR-Backend.exe`,
      `ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR_Hook.dll` exist.
- [ ] `dumpbin /exports target\release\ProjectR_Hook.dll` lists
      `ProjectR_Hook_VerifyExports`, `ProjectR_Hook_GetTargetUrl`, and
      `ProjectR_Hook_Init` (among the 7 `ProjectR_Hook_*` exports).
- [ ] Copy the five files above plus `ProjectR.toml` and
      `projectr_anticheat.toml` into one test folder (or use the extracted
      Windows zip), then run from that folder:
      ```powershell
      .\ProjectR-Launcher.exe --mock-verify
      ```
      Expected: `[OK] ProjectR_Hook.dll verified: exports=7, target=http://127.0.0.1:3551`,
      the backend checks, `[OK] ProjectR-Bot Discord companion verified` (when
      `ProjectR-Bot.exe` is present), and
      `[PASS] All Project R standalone verification checks passed.` with exit
      code 0. This step loads `ProjectR_Hook.dll` and starts/stops the backend
      on `127.0.0.1:3551/3553`.
- [ ] Optional bot check:
      `.\target\release\ProjectR-Bot.exe --once` prints
      `Backend=... | DiscordIPC=...` and exits 0. Without
      `DISCORD_BOT_TOKEN` it must print the message that the gateway stays
      offline.

### 5.4 Release bundle

- [ ] `build_release.ps1 -SkipRust -LanIp <LAN IP>` exits 0 and lists all
      seven archives in `dist\`.
- [ ] Extract `dist\ProjectR-Windows-PC-Handheld.zip`. Check `README-BUNDLE.txt`
      has no `NOT INCLUDED` lines for required files.
- [ ] `Install-ProjectR.bat` and `Launch-ProjectR.bat` open and run.
      `Install-ProjectR.bat` copies to `%LOCALAPPDATA%\Programs\Project R` and
      creates Desktop + Start Menu shortcuts.
- [ ] The zip contains no `.pdb`, `.ilk`, `ProjectR_RootCA.key`, or `obj\`
      files.
- [ ] `.bat` files are still CRLF (the script converts them).

### 5.5 Real play test (needs your own Fortnite build)

- [ ] You have a legally obtained build with
      `FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe`
      (`OT1 – v44.10`).
- [ ] Start `ProjectR-Launcher.exe` **as administrator** (needed for DLL
      injection and ports).
- [ ] Pick the build folder → **Auto-Detect Version** → keep Target Device
      **Windows Desktop (x64)** or **Windows Handheld** → **Prepare & Clone
      Client** → pick a playlist → **Play Offline Session**.
- [ ] The launcher status shows a report like
      `ProjectR_Hook.dll: injected; ProjectR_GS.dll: injected`.
- [ ] `%LOCALAPPDATA%\FortniteGame\Saved_ProjectR_*\Config\WindowsClient\GameUserSettings.ini`
      exists.
- [ ] `http://127.0.0.1:3551/health` returns 200 and
      `http://127.0.0.1:3553/admin` opens with the admin token
      (`PROJECTR_ADMIN_TOKEN`, or the `pr_admin_...` token printed once in the
      backend log).
- [ ] The game reaches the lobby and uses the local backend:
      full locker (`unlock_all`), `1,000,000` V-Bucks, local Item Shop,
      local quests, `INSERT` / `F8` Dev Trainer.
- [ ] This has **never been tested on real hardware**. If the game crashes or
      shows no injection, collect: launcher status text, backend log, the
      `ProjectR_GS_crash_*.log` file (if any), and the `GameUserSettings.ini`.

## 6. Known gaps and likely first-build errors

1. **Real MSVC compile/link errors.** The C++ only passed `g++` with fake
   headers. Real SDK headers may differ. Fix the code; keep the 22 exports and
   all behavior.
2. **Windows-only Rust code was never compiled.** Only `project-r-shared`
   passed a Windows target check. Likely error spots:
   - `project-r-hook/src/*.rs` (uses `retour`, `windows` 0.58, DllMain)
   - `project-r-discord/src/main.rs` — the `#[cfg(windows)]` Discord IPC code
   - `project-r-launcher/src/setup.rs` — DLL injection and `spawn_client_with_hook`
   - `project-r-launcher/src/verify.rs` — `LoadLibraryW` hook export check
   - `project-r-launcher/src/updater.rs` — Windows update helper
   Cargo crates with C code (`ring`, `libudis86-sys`) need the MSVC tools;
   they are present once Build Tools are installed.
3. **SDK version mismatch.** Both `.vcxproj` files use
   `<WindowsTargetPlatformVersion>10.0</WindowsTargetPlatformVersion>`. If
   MSBuild cannot resolve it, install a current Windows SDK or set the installed
   version in both files.
4. **Fresh dependency versions.** `Cargo.lock` is ignored, so Cargo may pick
   newer crates. Fix or pin what breaks.
5. **Hook DLL location.** `ProjectR_Hook.dll` comes from cargo
   (`target\release\`), not from a C++ project.
6. **Admin rights and antivirus.** DLL injection and binding ports 53/80/443
   (bridge) need administrator rights. Some antivirus tools block
   `CreateRemoteThread`; test with the launcher running as administrator first.
7. **Real game compatibility is untested on every platform.** The hook
   detours (`WinHttp*`, cURL, SSL verify, EOS anti-cheat stubs, LdrLoadDll)
   and Unreal reflection calls are best effort.

## 7. What must not be broken

- Keep these launcher arguments and environment variables in
  `project-r-launcher/src/setup.rs`: `-saveddirsuffix=ProjectR`,
  `-projectr-playlist=`, `-projectr-bots=`, `-projectr-tickrate=`,
  `-projectr-version=`, and `PROJECTR_BUILD_VERSION`, `PROJECTR_SAVED_DIR`,
  `PROJECTR_PLAYLIST`, `PROJECTR_HOOK_DLL`.
- Keep both DLLs injected right after the clone starts.
- Keep the 22 `ProjectR_GS_*` exports and the 7 `ProjectR_Hook_*` exports.
- Do not commit `ProjectR_RootCA.key` or any `.crt` private material.
- Keep the server loopback-only (`127.0.0.1`) unless the LAN bridge is enabled
  on purpose.

## 8. Git and delivery

- `.gitignore` ignores `*.exe`, `*.dll`, `x64/`, `Release/`, `*.pdb`, `*.lib`,
  `*.obj`, `target/`, and `dist/`. MSVC output will not be tracked.
- Deliver the built files by attaching the `dist\` archives to a GitHub
  Release, or use `git add -f` only if the user asks for binaries in the repo.
- Never commit secrets, the Root CA private key, or `.pdb` files.
- No GitHub Release assets exist yet. If `BUILD-WINDOWS.md` is not on `main`
  yet, merge the docs PR (or use the branch) so other people can read it.

## 9. Short version (copy-paste)

```powershell
# In Developer PowerShell for VS 2022, repo root, branch freebuff/7594475e4c013e5a38ca830f
cargo build --release --workspace
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o target\release
powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust -LanIp 192.168.1.50
dumpbin /exports project-r-gameserver\x64\Release\ProjectR_GS.dll
.\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --offline
.\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --backend .\target\release\ProjectR-Backend.exe
# Then extract dist\ProjectR-Windows-PC-Handheld.zip and run ProjectR-Launcher.exe --mock-verify inside it.
```
