@echo off
setlocal
title Project R — One-Click Installer

echo ==============================================
echo   Project R - One-Click Windows Setup
echo ==============================================
echo.

set "SRC=%~dp0"
set "DEST=%LOCALAPPDATA%\Programs\Project R"

if not exist "%SRC%ProjectR-Launcher.exe" (
  echo Put this file in the same folder as ProjectR-Launcher.exe
  echo after extracting ProjectR-Windows-x64.zip, then double-click it again.
  echo.
  pause
  exit /b 1
)

echo Installing Project R to "%DEST%"...
if not exist "%DEST%" mkdir "%DEST%" >nul 2>&1
if not exist "%DEST%\ProjectR_Data" mkdir "%DEST%\ProjectR_Data" >nul 2>&1

robocopy "%SRC%." "%DEST%" /E /XF "Install-ProjectR.bat" /NFL /NDL /NJH /NJS /NC /NS /NP >nul

echo Creating Desktop shortcut...
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$s=(New-Object -COM WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Desktop')+'\Project R.lnk');" ^
  "$s.TargetPath='%DEST%\ProjectR-Launcher.exe';" ^
  "$s.WorkingDirectory='%DEST%';" ^
  "$s.Save()" >nul 2>&1

echo.
echo Done! Launching Project R...
start "" "%DEST%\ProjectR-Launcher.exe"
exit /b 0
