# Project R — Launch Readiness Update (v1.1.0)

## What's new

- **Permanent 26-section Mega-Shop** — 260 offers with `expiration = 2099-12-31T23:59:59.999Z`, released-only grants, legacy-safe `DisplayAsset` resolution (DAv2 stripped before v15), and real per-tile artwork. All 454 shop icons/bundle tiles are precomputed PNGs built from cached Fortnite cosmetic artwork; `/api/cdn/shop-icons/:id.png` serves them with a real `fallback.png`.
- **Season engine** — 365-day chapter rotation anchored to first boot (`LAUNCH_TIMESTAMP_UTC` override), one active Chapter Finale build online, 2026 inaugural Winter Cup with a 7-day shop release delay, monthly 2027 Cups, quarterly FNCS/Arena splits, Winterfest Dec 24–Jan 7, and admin `/season advance` / `/season extend <days>`.
- **Strict offline vs online isolation** — cosmetic locks are enforced in Online Multiplayer and bypassed in Offline Local. Shared `CosmeticLockTable`, Rust equip paths, `GET /api/cosmetics/locks`, and C++ `CosmeticLockPolicy` are wired together; `PROJECTR_ENFORCE_COSMETIC_LOCKS=0` is available for diagnostics.
- **Cosmetic sprite pipeline** — `POST /api/sprites/extract` is the only collection write path, with duplicate L5 extraction Dust rewards, mastery cosmetics, signed pack verification, and the C++ `SpriteSystem` runtime with SEH guards.
- **C++ safety hooks wired** — `RpcGuard` pointer/buffer/rate-limit/cosmetic checks, `SafeProcessEvent` SEH-protected native invocation, and `ProjectRShield` movement/weapon/RPC validation now run through `SafetyHooks.hpp`, the ProcessEvent RPC bridge, `ue_reflection`, and new `ProjectR_GS_*` DLL exports.
- **Tests** — added `tests/shop_icons_test.rs` real-artwork coverage, Rust cosmetic-lock tests, and host C++ `tests/safety_hooks_test.cpp` (pointer/buffer validation, rate limits, cosmetic policy, SafeInvoker, ServerValidator). CI runs the sprite and safety host tests.
- **GitHub issues** — no open issues were present at release time.

## Easy Windows install

1. Download **ProjectR-Windows-PC-Handheld.zip** below.
2. Extract the zip to a folder you can write to.
3. Run `Install-ProjectR-Prereqs.ps1` once (VC++ / DirectX / .NET), then double-click **Install-ProjectR.bat** (or **Launch-ProjectR.bat** to run in place).
4. Open **ProjectR-Launcher.exe**, select **Windows Desktop (x64)**, pick your legally obtained Fortnite build folder, click **Prepare & Clone Client**, then click **Play Offline Session**.

## Direct downloads

- [Windows bundle (zip)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip)
- [Windows setup exe](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Setup-Windows-x64.exe)
- [Linux / Steam Deck bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Linux-SteamDeck.tar.gz)
- [macOS Apple Silicon bundle (M1–M6+)](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-AppleSilicon.zip)
- [macOS Intel bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Mac-Intel.zip)
- [Install-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR.bat)
- [Launch-ProjectR.bat](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Launch-ProjectR.bat)
- [ProjectR.toml](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR.toml)
- [WINDOWS-NOTES.md](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/WINDOWS-NOTES.md)
- [Install-ProjectR-Prereqs.ps1](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/Install-ProjectR-Prereqs.ps1)
- [Multiplayer Windows bundle](https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Multiplayer-Windows.zip) — progression mode only, separate data and ports
