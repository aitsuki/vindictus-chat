@echo off
powershell.exe -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0start-chat-overlay.ps1"
if errorlevel 1 pause
