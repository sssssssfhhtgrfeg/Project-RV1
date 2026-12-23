@echo off
setlocal
title Project R Multiplayer
set "ROOT=%~dp0"
set "PROJECTR_EDITION=multiplayer"
set "PROJECTR_MULTIPLAYER_DATA_DIR=%ROOT%multiplayer_data"
set "PORT=3100"
set "PROJECTR_HTTP_PORT=3651"
set "HOST=127.0.0.1"
if not exist "%PROJECTR_MULTIPLAYER_DATA_DIR%" mkdir "%PROJECTR_MULTIPLAYER_DATA_DIR%" >nul 2>&1

echo Project R Multiplayer - progression mode only. Separate data folder and ports.
if exist "%ROOT%ProjectR-Backend.exe" (
  start "Project R Multiplayer Backend" /min "%ROOT%ProjectR-Backend.exe" --data-dir "%PROJECTR_MULTIPLAYER_DATA_DIR%"
) else (
  echo ProjectR-Backend.exe is not in this folder. Build it or use the Linux server installer.
)
if exist "%ROOT%ProjectR-Launcher.exe" (
  start "" "%ROOT%ProjectR-Launcher.exe"
) else (
  echo ProjectR-Launcher.exe is not in this folder. Start the offline and multiplayer servers separately.
  echo Multiplayer backend: http://127.0.0.1:3651  Portal: http://127.0.0.1:3100
)
echo Offline Project R stays on its own data folder and ports (3000 / 3551). Nothing syncs.
pause
