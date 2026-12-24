# Release Checklist

Run these commands before tagging or pushing a release:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --workspace --locked
bash scripts/verify_clean_repo.sh
```

Windows C++ checks (Developer PowerShell / x64):

```powershell
msbuild project-r-gameserver\project-r-gameserver.sln /p:Configuration=Release /p:Platform=x64 /m
dumpbin /dependents project-r-gameserver\x64\Release\ProjectR_GS.dll
pwsh -NoProfile -File .\scripts\verify_clean_repo.ps1
pwsh -NoProfile -File .\build_release.ps1
Get-FileHash dist\ProjectR-Windows-PC-Handheld.zip -Algorithm SHA256
```

## Git history secret check

Check for accidentally committed config, env, and database files:

```bash
git log --all --full-history --stat -- "**/ProjectR.toml" "**/.env" "*.db" "*.db-wal" "*.db-shm" "*.db.bak"
```

Current history contains only the config templates `ProjectR.toml` and
`packaging/multiplayer/ProjectR.toml` (no env files, databases, or tokens).
If a future commit adds a live secret or database, purge it before pushing:

```bash
pip install git-filter-repo
git filter-repo --force \
  --path-glob '*ProjectR.toml' --path-glob '*.env' --path-glob '*.db' \
  --path-glob '*.db-wal' --path-glob '*.db-shm' --path-glob '*.db.bak' \
  --invert-paths
git remote add origin https://github.com/sssssssfhhtgrfeg/Project-RV1.git
git push origin --force --all
git push origin --force --tags
```

History rewriting is destructive. Coordinate with all contributors and rotate
any exposed secret first.

## Clean-machine startup test

Start `ProjectR-Backend` in an empty directory. It must create
`ProjectR.toml`, `config/eras.toml`, and `ProjectR_Data/projectr.db` without
manual steps. Migration backups use `ProjectR_Data/projectr.db.bak`.

## First live Windows Golden-Path checklist (v13.40 / UE 4.25)

1. Extract the release ZIP to `C:\ProjectR` and add a Defender folder exclusion.
2. Start `ProjectR-Backend.exe`; open `http://127.0.0.1:3551/health` and confirm HTTP 200.
3. Run `ProjectR-Launcher.exe`, point to `FortniteGame\Binaries\Win64`, and confirm pre-flight is green.
4. Click **Play Offline Session**; check `ProjectR_Hook.dll` and `ProjectR_GS.dll` inject without a missing-DLL message.
5. Open the backend log or hook status JSON and confirm `processEventHookState` becomes `verified` with three distinct UFunction names (or shows the startup-window warning).
6. Log in through XMPP/EOS with two accounts and confirm friends list, custom names, and party presence.
7. Equip an outfit, play one BR match, and verify match rewards, shop purchase, and locker revision persist across restart.
