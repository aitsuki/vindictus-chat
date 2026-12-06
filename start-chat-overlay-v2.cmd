@echo off
powershell.exe -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0start-chat-overlay-v2.ps1"
if errorlevel 1 pause
