@echo off
setlocal
pushd "%~dp0" || exit /b 1
if not exist ".tools" mkdir ".tools"
echo V2 focus probe: keep the game in its normal view and clear any chat draft.
echo This test opens and closes the empty chat box twice. It does not type a message.
if /i "%~1"=="events" (
    set "probeFlags=-FocusEvents"
    set "focusLog=.tools\chat-focus-v2-events.log"
    echo It records Windows accessibility events only. No screenshots are taken.
) else (
    set "probeFlags=-Visual"
    set "focusLog=.tools\chat-focus-v2-visual.log"
    echo It compares the lower-left game region in memory. No screenshots are saved.
)
echo If the game does not come to the front, switch to it once within 20 seconds.
echo Do not type or switch away while the test runs. A popup will tell you when it ends.
echo After the game comes to the front, the test takes roughly 25 seconds.
timeout /t 4 /nobreak >nul
powershell.exe -NoLogo -NoProfile -MTA -ExecutionPolicy RemoteSigned -File ".\probe-chat-focus-v2.ps1" -Auto -NativeOnly %probeFlags% > "%focusLog%" 2>&1
set "result=%errorlevel%"
type "%focusLog%"
echo.
echo Report: %CD%\%focusLog%
powershell.exe -NoLogo -NoProfile -Command "$ok = $env:result -eq '0'; if ($ok) { $msg = 'V2 focus test finished. The report has been saved.'; $icon = 64 } else { $msg = 'V2 focus test stopped early. See the console for the reason.'; $icon = 16 }; [System.Media.SystemSounds]::Asterisk.Play(); $null = (New-Object -ComObject WScript.Shell).Popup($msg, 0, 'Noban V2', (4096 + $icon))"
pause
popd
exit /b %result%
