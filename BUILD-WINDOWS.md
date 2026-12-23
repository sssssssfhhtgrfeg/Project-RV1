# Project R — Windows (MSVC) Build Guide

Hand-off guide for building the real Windows files on a Windows machine with **Microsoft Visual Studio / MSVC**.
Use this file if you have MSVC / Visual Studio Build Tools and need to produce
`ProjectR_GS.dll`, `ProjectR-E2E.exe`, the Rust `.exe` files, `ProjectR_Hook.dll`,
and the seven release bundles.

> **Status:** the project files, solution, and scripts are ready. All 19 C++
> sources compile and link as Windows binaries in a mingw-w64 cross-compile
> (`x86_64-windows-gnu`, Zig 0.13), and the real MSVC (`v143`, Release|x64)
> build, 25-export check, E2E offline/online runs and bundle check passed in
> GitHub Actions run 51276967501. `.github/workflows/windows-build.yml` prints
> errors as annotations and in `windows-build-logs`. Do not remove features or
> exports to make it build.

## 0. Get the right code

`main` contains the current code (PR #7 merged the auto-update work; this
guide and the Windows fixes are in the follow-up branch).

```powershell
git clone https://github.com/sssssssfhhtgrfeg/Project-RV1.git
cd Project-RV1
git checkout main
# If these fixes are not on main yet, use the branch that adds them:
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
| **.NET 10 SDK** | `project-r-backporter.exe` for Backport Studio | Bundled as a self-contained single-file .exe in CI and when using the command below |
| **DirectX End-User Runtime** | Legacy D3DX/D3DCompiler DLLs for older Fortnite builds | `Install-ProjectR-Prereqs.ps1` checks or installs it with winget |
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

Both C++ projects compile the same 20 sources. Keep it that way:

- `project-r-gameserver.vcxproj` includes `dllmain.cpp` (DLL entry + 23
  `ProjectR_GS_*` exports). It must not include `e2e_main.cpp`.
- `project-r-e2e.vcxproj` includes `e2e_main.cpp` (`main`). It must not include
  `dllmain.cpp`.
- Shared sources: `anticheat.cpp`, `bots.cpp`, `crash_handler.cpp`,
  `creative.cpp`, `e2e_test.cpp`, `events.cpp`, `gamemodes.cpp`,
  `gameplay_modern.cpp`, `gameserver_net.cpp`, `hardware_scaler.cpp`,
  `metaverse.cpp`, `npcs.cpp`, `playlist_registry.cpp`, `rewards.cpp`,
  `stw.cpp`, `ue_reflection.cpp`, `version_pack.cpp`.
- Winsock headers (`winsock2.h`, `ws2tcpip.h`) must come before `<windows.h>`
  in files that include them directly (`gameserver_net.h` and `e2e_test.cpp`
  do this now).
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

# 3. Backport Studio helper -> target\release\project-r-backporter.exe (includes .NET runtime)
dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -o target\release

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
- `Cargo.lock` is committed, so Cargo uses the pinned crate versions. CI runs
  `cargo build`, `cargo test` and `cargo check` with `--locked`. Run
  `cargo update` only when you mean to upgrade dependencies, and commit the
  new `Cargo.lock`.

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
`Install-ProjectR.bat`, `Launch-ProjectR.bat`, `Install-ProjectR-Cert.bat`,
`install-root-ca.ps1`, `WINDOWS-NOTES.md`, `README-BUNDLE.txt`, `ProjectR.toml`,
`projectr_anticheat.toml`, `ProjectR_RootCA.crt`, `connection-plan.json`.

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
      lists exactly these 25 exports (C names, no name mangling):
      `ProjectR_GS_Init`, `ProjectR_GS_Shutdown`, `ProjectR_GS_GetTickRate`,
      `ProjectR_GS_GetTickCount`, `ProjectR_GS_SetPlaylist`,
      `ProjectR_GS_SetBuildVersion`, `ProjectR_GS_SetBotCount`,
      `ProjectR_GS_CurrentPlaylist`, `ProjectR_GS_ApplyHostCommand`,
      `ProjectR_GS_RescanUniverse`, `ProjectR_GS_PushDiscovery`,
      `ProjectR_GS_DiscoveryJson`, `ProjectR_GS_AuthorizeAdmin`,
      `ProjectR_GS_AuthorizeAdminForPlayer`, `ProjectR_GS_RevokeAdmin`,
      `ProjectR_GS_NetPlayerCount`, `ProjectR_GS_TriggerEvent`,
      `ProjectR_GS_EndEvent`, `ProjectR_GS_ActiveEventJson`,
      `ProjectR_GS_EventsCatalogJson`, `ProjectR_GS_PerformanceJson`,
      `ProjectR_GS_SetActivePlayerCount`, `ProjectR_GS_LastCrashReportPath`,
      `ProjectR_GS_RunE2ETest`, `ProjectR_GS_VersionPackJson`.
- [ ] Both projects built for `Release|x64` with zero errors. Fix all errors;
      warnings in `/SDL` or `/W3` are acceptable only if the build finishes.

### 5.2 E2E runner

- [ ] Offline:
      ```powershell
      .\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --offline
      ```
      Prints `PASS` lines and exits with code 0 (`$LASTEXITCODE` = 0). HTTP
      steps are reported as skipped. Offline mode uses the in-memory UDP path.
      Run it from the repository root or the extracted bundle folder so the
      `version-pack` step finds `version-packs/44.10.json` (or set
      `PROJECTR_VERSION_PACKS_DIR`).
- [ ] Online (uses real WinHTTP + Winsock against the Rust backend):
      ```powershell
      .\project-r-gameserver\x64\Release\ProjectR-E2E.exe --e2e-test --backend .\target\release\ProjectR-Backend.exe
      ```
      Exits with code 0. If it fails, capture the FAIL line and the backend log.

### 5.3 Rust binaries and hook DLL

- [ ] `target\release\ProjectR-Launcher.exe`, `ProjectR-Backend.exe`,
      `ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR_Hook.dll` exist.
- [ ] `dumpbin /exports target\release\ProjectR_Hook.dll` lists
      `ProjectR_Hook_VerifyExports`, `ProjectR_Hook_GetTargetUrl`,
      `ProjectR_Hook_AuthorizeAdmin`, `ProjectR_Hook_RevokeAdmin`, and
      `ProjectR_Hook_Init` (among the 9 `ProjectR_Hook_*` exports).
- [ ] Copy the five files above plus `ProjectR.toml` and `projectr_anticheat.toml` into one test folder
      (or use the extracted Windows zip), then run from that folder:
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

1. **MSVC compile/link.** The MSVC (`v143`, Release|x64) build now passes in
   CI (run 51276967501), as do the export check and E2E offline/online runs.
   Fixed in this pass: `<winsock2.h>`/`<ws2tcpip.h>` include order,
   `sin_addr.s_addr` initializers, missing `<cstdlib>`/`<cctype>` includes,
   `inet_addr` (now `htonl(INADDR_LOOPBACK)`) and `getenv` (now
   `GetEnvironmentVariableA`) C4996 errors. A different local SDK could still
   show other warnings; fix them and keep the 25 exports and all behavior.
2. **Windows Rust tests.** `project-r-backend` tests used `/bin/sh`; they now
   use `cmd /C` on Windows. Real MSVC-only Rust code (`project-r-hook`,
   `project-r-launcher` injection and updater Windows paths) still needs the
   Windows CI run to confirm. Cargo crates with C code (`ring`,
   `libudis86-sys`) need the MSVC tools; they are present once Build Tools are
   installed.
3. **SDK version mismatch.** Both `.vcxproj` files use
   `<WindowsTargetPlatformVersion>10.0</WindowsTargetPlatformVersion>`. If
   MSBuild cannot resolve it, install a current Windows SDK or set the installed
   version in both files.
4. **Dependency versions.** `Cargo.lock` is committed and CI uses `--locked`,
   so dependency versions are pinned. Run `cargo update` only on purpose.
5. **Hook DLL location.** `ProjectR_Hook.dll` comes from cargo
   (`target\release\`), not from a C++ project.
6. **Admin rights and antivirus.** DLL injection and binding ports 53/80/443
   (bridge) need administrator rights. Some antivirus tools block
   `CreateRemoteThread`; test with the launcher running as administrator first.
7. **Real game compatibility is untested on every platform.** The hook
   detours (`WinHttp*`, cURL, SSL verify, offline EOS stubs) and Unreal
   reflection calls are best effort.

## 7. What must not be broken

- Keep these launcher arguments and environment variables in
  `project-r-launcher/src/setup.rs`: `-saveddirsuffix=ProjectR`,
  `-projectr-playlist=`, `-projectr-bots=`, `-projectr-tickrate=`,
  `-projectr-version=`, and `PROJECTR_BUILD_VERSION`, `PROJECTR_SAVED_DIR`,
  `PROJECTR_PLAYLIST`, `PROJECTR_HOOK_DLL`.
- Keep both DLLs injected right after the clone starts.
- Keep the 25 `ProjectR_GS_*` exports and the 9 `ProjectR_Hook_*` exports.
- Do not commit `ProjectR_RootCA.key` or any `.crt` private material.
- Keep the server loopback-only (`127.0.0.1`) unless the LAN bridge is enabled
  on purpose.

## 8. Git, signing, releases and delivery

- `.gitignore` ignores `*.exe`, `*.dll`, `x64/`, `Release/`, `*.pdb`, `*.lib`,
  `*.obj`, `target/`, and `dist/`. MSVC output will not be tracked.
  `Cargo.lock` is tracked now. Never commit certificates (`.pfx`, `.p12`),
  signing passwords, the Root CA private key, or `.pdb` files.
- **GitHub Release publishing:** pushing a tag that matches `v*`, `V*` or
  `[0-9]*` (for example `git tag v2.3.0 && git push origin v2.3.0`, or a tag
  like `V4`) runs `windows-build.yml` and `bundles-linux-macos.yml`. The
  lowercase-only `v*` filter is gone, so `V4` tags also trigger the tag
  workflows. Their `release` jobs use the built-in `GITHUB_TOKEN`
  (`contents: write`) to create or update the GitHub Release and upload all
  seven bundles plus `ProjectR-Setup-Windows-x64.exe` and the individual
  Windows files (`ProjectR-Launcher.exe`, `ProjectR-Backend.exe`,
  `ProjectR-Bot.exe`, `ProjectR-Shield.exe`, `ProjectR-E2E.exe`,
  `ProjectR_Hook.dll`, `ProjectR_GS.dll`, and `project-r-backporter.exe` when
  built). To publish to a tag that already exists without moving it, run each
  workflow from `main` with the `release_tag` input set to that tag name (for
  example `V4`).
- **Windows code signing (optional):** add repository secrets
  `WINDOWS_CERT_PFX_BASE64` (base64 of your `.pfx`) and
  `WINDOWS_CERT_PASSWORD`. `build_release.ps1` then calls
  `installers\sign-windows.ps1` on the Rust `.exe`/`.dll` files and the MSVC
  `ProjectR_GS.dll` / `ProjectR-E2E.exe` before copying them into the bundle
  (SHA-256, timestamp `http://timestamp.digicert.com`). Local builds can use
  `WINDOWS_CERT_PFX_PATH` + `WINDOWS_CERT_PASSWORD` instead. Without these
  secrets the build stays unsigned and prints a skip line.
- **Installer build and signing (optional):** when Inno Setup 6 (`ISCC.exe`)
  is installed, `build_release.ps1` runs `installers\ProjectR-Setup.iss` and
  builds `ProjectR-Setup-Windows-x64.exe` in the repository root. It signs the
  installer with `installers\sign-windows.ps1` when the Windows certificate
  secrets are set. Without `ISCC.exe` it logs a skip line and keeps the zip.
  CI installs Inno Setup 6 and fails if the installer is missing. No
  certificate is included in this repository, so signing was not tested here.
- **macOS signing (optional):** `build_release.sh` on macOS calls
  `installers/sign-macos-bundle.sh` for `dist/ProjectR-Mac-AppleSilicon.zip`
  when `PROJECTR_MACOS_SIGN_IDENTITY` is set. Secrets for the macOS workflow:
  `MACOS_SIGN_IDENTITY`, `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD` and
  (optional) `MACOS_NOTARY_PROFILE`. The script signs each Mach-O binary and
  submits the zip with `xcrun notarytool` when a notary profile is set. It was
  not run on macOS here.
- **USB/offline delivery:** attach the `dist\` archives from a GitHub Release,
  or use `git add -f` only if the user asks for binaries in the repo.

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

## 9. MSVC from zero (copy-paste tutorial)

This is the shortest path on a clean Windows 10/11 x64 PC.

1. **Install Visual Studio Build Tools 2022** (the C++ compiler, linker, MSBuild, and Windows SDK):

   ```powershell
   winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```

   Or open **Visual Studio Installer** → **Build Tools 2022** → **Modify** → check **Desktop development with C++** → install. That includes MSVC v143, the Windows 10/11 SDK, and CMake tools.

2. **Install Rust (MSVC host)** and the .NET 10 SDK:

   ```powershell
   winget install --id Rustlang.Rustup --exact
   winget install --id Microsoft.DotNet.SDK.10 --exact
   rustup default stable-x86_64-pc-windows-msvc
   ```

3. **Close and reopen** a new **Developer PowerShell for VS 2022**. Confirm the tools:

   ```powershell
   cl 2>&1 | Select-Object -First 2
   msbuild -version
   rustc -vV
   ```

4. **Clone and build everything:**

   ```powershell
   git clone https://github.com/sssssssfhhtgrfeg/Project-RV1.git
   cd Project-RV1
   cargo build --release --workspace
   msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
   dotnet publish project-r-backporter\project-r-backporter.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -o target\release
   powershell -ExecutionPolicy Bypass -File .\build_release.ps1 -SkipRust
   ```

5. **Install runtime prerequisites on the gaming PC** (VC++ x64, DirectX, .NET Desktop Runtime 10):

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\installers\Install-ProjectR-Prereqs.ps1
   ```

   The Windows bundle also contains `Install-ProjectR-Prereqs.ps1` and `project-r-backporter.exe` (self-contained), so end users do not need the .NET SDK.

6. **Check the hardware profile** the launcher/backend will use:

   ```powershell
   .\target\release\ProjectR-Launcher.exe --hardware-report
   ```

### CI packaging without duplicate bundles

- The Windows job builds only the Windows bundle (`PROJECTR_BUNDLES_ONLY=windows` env in `.github/workflows/windows-build.yml`) and runs the MSVC Release|x64 build, .NET self-contained publish, 25-export check, offline/online E2E, and bundle check.
- The Linux runner job builds only Linux + utility bundles (`PROJECTR_BUNDLES_ONLY=linux`).
- The macOS runner job builds only the macOS bundle (`PROJECTR_BUNDLES_ONLY=macos`).
- `bash build_release.sh` with no env still builds all seven bundles for local use.
- A push to `main` or a version tag triggers the release job, which attaches the built archives and Windows executables to the GitHub Release.

If the MSVC build fails, open the `windows-build-logs` artifact from the failed Actions run. Do not delete exports or features to force a pass.
