# Project R (`v1.0.0 – v31.40`)

Offline, single-player Fortnite preservation suite supporting **Chapter 1 through Chapter 5 Season 4 (`v31.40` or under)** on Windows (`x86_64-pc-windows-msvc`). All local services bind strictly to `127.0.0.1`:

- **HTTP / EOS / MCP Backend**: `127.0.0.1:3551` (`ProjectR-Backend.exe`)
- **XMPP WebSocket**: `127.0.0.1:3552`
- **Admin Locker & Shield API**: `127.0.0.1:3553`
- **Discord Companion Status**: `127.0.0.1:3554` (`ProjectR-Bot.exe`)
- **GameServer UDP (`60 Hz`)**: `127.0.0.1:7777` (`ProjectR_GS.dll`)

---

## Launcher Overview (`ProjectR-Launcher.exe`)

When you start `ProjectR-Launcher.exe`, it loads `ProjectR.toml` and opens a 5-tab interface:

1. **Play & Setup**
   - **Target Season (`<= 31.40`)**: Choose a season preset (`v1.8.0` – `v31.40`), enter a custom version, or click **Auto-Detect Version** from your build folder name.
   - **Prepare & Clone Client**: Clones `FortniteClient-Win64-Shipping.exe` into `ProjectRClient-Win64-Shipping.exe` and writes isolated graphics/client settings to `%LOCALAPPDATA%\FortniteGame\Saved_ProjectR_*` so retail Fortnite stays untouched side-by-side.
   - **Mode / Playlist & AI Bots**: Pick Battle Royale, Zero Build, Reload (`BlastBerry`), Party Royale (`Papaya`), Creative (`PlaygroundV2`), or Save the World (Twine Peaks PL 145), toggle `ProjectR_GS.dll`, set **AI Bot Fill (`0–99`)**, and start/stop the full offline session (**Backend + Discord Bot + Client**).
2. **Admin Locker**
   - Toggle **Unlock All Mode** or **Progression Mode**, set **Golden Peely %** (level 350) and **Scratched 8-Ball %**, edit **V-Bucks**, reset **Refund Tickets**, or grant any cosmetic `Template ID`.
3. **ProjectR-ShopAI**
   - View the 24-hour rotating offline Item Shop catalog or force a fresh rotation.
4. **Backport Studio**
   - Point at a retail Fortnite `Paks` directory and invoke `project-r-backporter.exe` (.NET 10) to extract and downgrade newer cosmetics and Kicks into `ProjectR_Data\~mods`.
5. **Security (Shield)**
   - Inspect loopback integrity telemetry and apply the admin whitelist secret (`projectr_v31_40_admin_secret`).

---

## Downloading from GitHub & First-Time Setup

> **Note:** Downloading the raw source ZIP (`Code -> Download ZIP`) only gives source code—it does not include compiled `.exe`/`.dll` files or Fortnite game builds. Use either the **GitHub Actions release artifact** or build locally below.

### Option A: Use the GitHub Actions Build (Recommended)
1. Open the **Actions** tab in your GitHub repository, run/open **Build Project R**, and download the **`ProjectR-Windows-x64`** artifact zip.
2. Extract all files into a single folder (e.g., `C:\ProjectR\`), keeping `ProjectR-Launcher.exe`, `ProjectR-Backend.exe`, `ProjectR_Hook.dll`, `ProjectR_GS.dll`, `ProjectR-Bot.exe`, `project-r-backporter.exe`, `ProjectR.toml`, and `ProjectR_Data\` together.

### Option B: Build Locally from Source (Windows)
Ensure **Rust (`x86_64-pc-windows-msvc`)**, **.NET 10 SDK**, and **Visual Studio C++ Build Tools (`v143`)** are installed, then run:

```powershell
cargo build --release --workspace
dotnet publish project-r-backporter/project-r-backporter.csproj -c Release -r win-x64 --self-contained false -o dist/backporter
msbuild project-r-gameserver/project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64
```

Then run standalone verification without game files:

```powershell
.\target\release\ProjectR-Launcher.exe --e2e-test --mock-verify
```

---

## Launching a Fortnite Build (`1.0.0 – 31.40`)

1. Have a Fortnite client build (`v1.0.0 – v31.40`) on your PC containing `FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe`.
2. *(Optional)* To link your Discord Application for Rich Presence, open `ProjectR.toml` and set `client_id` under `[discord]` (you can link your Discord account and add the bot to your server using the included web portal).
3. Run `ProjectR-Launcher.exe` (run as Administrator if Windows restricts DLL injection in protected directories).
4. Enter your Fortnite build folder path, select or auto-detect the version, and click **Prepare & Clone Client** once.
5. Choose your playlist and bot fill count (`0–99`), then click **Play Offline Session**.
6. Press `INSERT` or `F8` in-game to toggle the Dev Trainer state, and click **Stop Session** in the launcher when finished.
