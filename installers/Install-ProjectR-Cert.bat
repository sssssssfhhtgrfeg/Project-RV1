@echo off
setlocal
title Project R - Install Root CA Certificate

echo ==============================================
echo   Project R - Install Root CA Certificate
echo ==============================================
echo.
echo Local loopback play does not need this certificate.
echo Use it only for the LAN HTTPS bridge or browser trust.
echo.

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-root-ca.ps1"
set "RC=%ERRORLEVEL%"

echo.
if not "%RC%"=="0" (
  echo Certificate install failed. Read the message above.
) else (
  echo Certificate install finished.
)
pause
exit /b %RC%
