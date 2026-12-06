@echo off
start "Heroes Chat Hotkeys" powershell.exe -NoLogo -NoProfile -STA -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "%~dp0chat-hotkeys.ps1"
