@echo off
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\prime-agent-docker.ps1" %*
exit /b %ERRORLEVEL%
