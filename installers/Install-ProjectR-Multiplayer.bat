@echo off
setlocal
title Project R Multiplayer - Windows Installer

echo ==============================================
echo   Project R Multiplayer - Windows Setup
echo ==============================================
echo.

set "SRC=%~dp0"
set "DEST=%LOCALAPPDATA%\Programs\Project R Multiplayer"

if not exist "%SRC%Launch-ProjectR-Multiplayer.bat" if not exist "%SRC%Packaging\Launch-ProjectR-Multiplayer.bat" (
  echo This folder does not look like the Project R Multiplayer bundle.
  echo Extract ProjectR-Multiplayer-Windows.zip, then run this file from inside it.
  echo.
  pause
  exit /b 1
)

echo Installing Project R to "%DEST%"...
if not exist "%DEST%" mkdir "%DEST%" >nul 2>&1
if not exist "%DEST%\multiplayer_data" mkdir "%DEST%\multiplayer_data" >nul 2>&1

robocopy "%SRC%." "%DEST%" /E /XF "Install-ProjectR.bat" /NFL /NDL /NJH /NJS /NC /NS /NP >nul
if errorlevel 8 (
  echo Copy failed. Close any running Project R program and try again.
  echo.
  pause
  exit /b 1
)

if exist "%DEST%\Install-ProjectR-Sprites.ps1" (
  echo Installing released sprites for Multiplayer...
  powershell -NoProfile -ExecutionPolicy Bypass -File "%DEST%\Install-ProjectR-Sprites.ps1" -Dest "%DEST%\multiplayer_data\cosmetics_cache\icons"
)

set "TARGET=%DEST%\Launch-ProjectR-Multiplayer.bat"
if not exist "%TARGET%" set "TARGET=%DEST%\Launch-ProjectR-Multiplayer.bat"

echo Creating shortcuts...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$w=New-Object -ComObject WScript.Shell; $d=[Environment]::GetFolderPath('Desktop'); $s=$w.CreateShortcut((Join-Path $d 'Project R Multiplayer.lnk')); $s.TargetPath='%TARGET%'; $s.WorkingDirectory='%DEST%'; $s.Save(); $m=Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'; $s2=$w.CreateShortcut((Join-Path $m 'Project R Multiplayer.lnk')); $s2.TargetPath='%TARGET%'; $s2.WorkingDirectory='%DEST%'; $s2.Save()" >nul 2>&1

echo.
echo Done. Project R Multiplayer is installed in "%DEST%".
echo Use the Project R Multiplayer shortcut. Offline Project R is not touched.
echo Progression mode only. Data stays in "%DEST%\multiplayer_data".
echo.
pause
exit /b 0
