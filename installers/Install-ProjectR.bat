@echo off
setlocal
title Project R - One-Click Windows Installer

echo ==============================================
echo   Project R - Windows Setup
echo ==============================================
echo.

set "SRC=%~dp0"
set "DEST=%LOCALAPPDATA%\Programs\Project R"

if not exist "%SRC%Launch-ProjectR.bat" if not exist "%SRC%ProjectR-Launcher.exe" (
  echo This folder does not look like a Project R Windows bundle.
  echo Extract ProjectR-Windows-PC-Handheld.zip, then run this file from inside it.
  echo.
  pause
  exit /b 1
)

echo Installing Project R to "%DEST%"...
if not exist "%DEST%" mkdir "%DEST%" >nul 2>&1
if not exist "%DEST%\ProjectR_Data" mkdir "%DEST%\ProjectR_Data" >nul 2>&1

robocopy "%SRC%." "%DEST%" /E /XF "Install-ProjectR.bat" /NFL /NDL /NJH /NJS /NC /NS /NP >nul
if errorlevel 8 (
  echo Copy failed. Close any running Project R program and try again.
  echo.
  pause
  exit /b 1
)

if exist "%DEST%\Install-ProjectR-Sprites.ps1" (
  echo Installing released sprites...
  powershell -NoProfile -ExecutionPolicy Bypass -File "%DEST%\Install-ProjectR-Sprites.ps1" -Dest "%DEST%\cache\cosmetics\icons"
)

set "TARGET=%DEST%\ProjectR-Launcher.exe"
if not exist "%TARGET%" set "TARGET=%DEST%\Launch-ProjectR.bat"

echo Creating shortcuts...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$w=New-Object -ComObject WScript.Shell; $d=[Environment]::GetFolderPath('Desktop'); $s=$w.CreateShortcut((Join-Path $d 'Project R.lnk')); $s.TargetPath='%TARGET%'; $s.WorkingDirectory='%DEST%'; $s.Save(); $m=Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'; $s2=$w.CreateShortcut((Join-Path $m 'Project R.lnk')); $s2.TargetPath='%TARGET%'; $s2.WorkingDirectory='%DEST%'; $s2.Save()" >nul 2>&1

echo.
if exist "%DEST%\ProjectR-Launcher.exe" (
  echo Done. Starting Project R from "%DEST%"...
  start "" "%DEST%\ProjectR-Launcher.exe"
) else (
  echo Done. Shortcuts were created.
  echo ProjectR-Launcher.exe is not in this bundle. Read README-BUNDLE.txt and WINDOWS-NOTES.md.
  echo.
  pause
)
exit /b 0
