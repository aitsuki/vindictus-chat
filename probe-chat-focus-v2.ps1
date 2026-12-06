# Compare game UI focus signals without reading text. -Auto uses only Esc and Enter.
param(
    [ValidateRange(3, 60)][int]$DelaySeconds = 7,
    [switch]$NativeOnly,
    [switch]$Auto,
    [switch]$Visual,
    [switch]$FocusEvents,
    [switch]$Check
)
$ErrorActionPreference = 'Stop'
if (-not $NativeOnly) { Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes }
if ($Visual) {
    if (-not $Auto -and -not $Check) { throw '-Visual requires -Auto.' }
    Add-Type -Path (Join-Path $PSScriptRoot 'ChatFocusVisualProbe.cs') -ReferencedAssemblies System.Drawing
}
$visualProbe = $null
if ($FocusEvents) {
    if (-not $Auto -and -not $Check) { throw '-FocusEvents requires -Auto.' }
    Add-Type -Path (Join-Path $PSScriptRoot 'ChatFocusEventProbe.cs')
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class ChatFocusV2Probe {
    [StructLayout(LayoutKind.Sequential)] public struct Rect {
        public int Left, Top, Right, Bottom;
    }
    [StructLayout(LayoutKind.Sequential)] struct GuiInfo {
        public int Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [StructLayout(LayoutKind.Sequential)] struct CursorInfo {
        public int Size, Flags;
        public IntPtr Cursor;
        public int X, Y;
    }
    [StructLayout(LayoutKind.Sequential)] struct KeyInput {
        public ushort Key, Scan;
        public uint Flags, Time;
        public UIntPtr Extra;
    }
    // 64-bit INPUT: the union starts at offset 8 and is 32 bytes wide.
    [StructLayout(LayoutKind.Explicit, Size = 40)] struct Input {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public KeyInput Key;
    }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] input, int size);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CursorInfo info);

    public static bool CheckLayout() {
        return IntPtr.Size == 8 && Marshal.SizeOf(typeof(GuiInfo)) == 72 && Marshal.SizeOf(typeof(CursorInfo)) == 24 &&
            Marshal.SizeOf(typeof(KeyInput)) == 24 && Marshal.SizeOf(typeof(Input)) == 40;
    }

    public static bool IsTarget(IntPtr window, uint thread, uint pid) {
        uint currentPid;
        return window != IntPtr.Zero && !IsIconic(window) && GetForegroundWindow() == window &&
            GetWindowThreadProcessId(window, out currentPid) == thread && currentPid == pid;
    }

    public static void Press(IntPtr window, uint thread, uint pid, ushort key) {
        if (key != 0x1B && key != 0x0D) throw new ArgumentException("Only Escape and Enter are allowed.");
        foreach (int held in new[] { 0x01, 0x02, 0x0D, 0x1B, 0x10, 0x11, 0x12, 0x5B, 0x5C })
            if ((GetAsyncKeyState(held) & 0x8000) != 0) throw new InvalidOperationException("Key or mouse button held; test stopped.");
        if (!IsTarget(window, thread, pid)) throw new InvalidOperationException("The original game window is no longer foreground; test stopped.");
        var down = new Input { Type = 1, Key = new KeyInput { Key = key } };
        var up = new Input { Type = 1, Key = new KeyInput { Key = key, Flags = 2 } };
        uint count = SendInput(2, new[] { down, up }, 40);
        if (count == 2) return;
        if (count == 1) SendInput(1, new[] { up }, 40);
        throw new InvalidOperationException("Windows did not accept the full input; test stopped without retry.");
    }

    public static string NativeSignals(uint thread) {
        var gui = new GuiInfo { Size = Marshal.SizeOf(typeof(GuiInfo)) };
        var cursor = new CursorInfo { Size = Marshal.SizeOf(typeof(CursorInfo)) };
        string cursorFlags = GetCursorInfo(ref cursor) ? cursor.Flags.ToString("X") : "unavailable";
        if (!GetGUIThreadInfo(thread, ref gui)) return "win32=unavailable cursorFlags=" + cursorFlags;
        return String.Format("focus=0x{0:X} active=0x{1:X} flags=0x{2:X} caret=0x{3:X} caretRect={4},{5},{6},{7} cursorFlags={8}",
            gui.Focus.ToInt64(), gui.Active.ToInt64(), gui.Flags, gui.Caret.ToInt64(), gui.CaretRect.Left,
            gui.CaretRect.Top, gui.CaretRect.Right, gui.CaretRect.Bottom, cursorFlags);
    }
}
'@
if (-not [ChatFocusV2Probe]::CheckLayout()) { throw 'The probe requires 64-bit Windows PowerShell.' }
function Get-FocusSignals {
    $window = [ChatFocusV2Probe]::GetForegroundWindow()
    [uint32]$foregroundId = 0
    $thread = [ChatFocusV2Probe]::GetWindowThreadProcessId($window, [ref]$foregroundId)
    if ($thread -eq 0 -or $foregroundId -notin $gamePids) { return 'game-not-foreground' }
    $native = [ChatFocusV2Probe]::NativeSignals($thread)
    if ($NativeOnly) {
        if ([ChatFocusV2Probe]::GetForegroundWindow() -ne $window) { return 'foreground-changed' }
        return $native
    }
    $uia = 'uia=no-eligible-game-element'
    try {
        $element = [System.Windows.Automation.AutomationElement]::FocusedElement
        if ($null -ne $element) {
            $current = $element.Current
            if ($current.ProcessId -eq $foregroundId -and -not $current.IsPassword) {
                $type = $current.ControlType.ProgrammaticName
                $id = ($element.GetRuntimeId() -join ':')
                $value = $element.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsValuePatternAvailableProperty)
                $text = $element.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsTextPatternAvailableProperty)
                $uia = "uia=$type id=$id keyboardFocus=$($current.HasKeyboardFocus) valuePattern=$value textPattern=$text"
            }
        }
    } catch {
        $uia = 'uia-query-failed:' + $_.Exception.GetBaseException().GetType().Name
    }
    if ([ChatFocusV2Probe]::GetForegroundWindow() -ne $window) { return 'foreground-changed' }
    return "$native $uia"
}

function Measure-State($Target, [int]$Phase = 0) {
    $counts = @{}
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt 4000) {
        if ($null -ne $Target -and -not [ChatFocusV2Probe]::IsTarget($Target.Window, $Target.Thread, $Target.Id)) {
            throw 'Game lost foreground during sampling. Do not switch windows until the test finishes.'
        }
        if ($null -ne $visualProbe) { $visualProbe.Sample($Target.Window, $Target.Thread, $Target.Id, $Phase) }
        $signals = Get-FocusSignals
        if ($null -ne $Target -and $signals -in @('game-not-foreground', 'foreground-changed')) {
            throw 'Game lost foreground during sampling. Do not switch windows until the test finishes.'
        }
        $counts[$signals] = 1 + [int]$counts[$signals]
        Start-Sleep -Milliseconds 250
    }
    return $counts
}

function Show-State([string]$Name, [hashtable]$Counts) {
    Write-Output "[$Name]"
    foreach ($entry in ($Counts.GetEnumerator() | Sort-Object -Property Value -Descending)) {
        Write-Output ('  {0}x  {1}' -f $entry.Value, $entry.Key)
    }
}

function Get-StableSignal([hashtable]$Counts, [string]$Name) {
    $observed = $null
    $total = 0
    foreach ($entry in $Counts.GetEnumerator()) {
        $match = [regex]::Match($entry.Key, '(?:^| )' + [regex]::Escape($Name) + '=([^ ]+)')
        if (-not $match.Success -or $match.Groups[1].Value -in @('unavailable', 'no-eligible-game-element') -or
            $match.Groups[1].Value.StartsWith('uia-query-failed:')) { return $null }
        $value = $match.Groups[1].Value
        if ($null -ne $observed -and $observed -cne $value) { return $null }
        $observed = $value
        $total += $entry.Value
    }
    if ($total -ge 3) { return $observed }
    return $null
}

function Compare-States([hashtable]$Before, [hashtable]$Open, [hashtable]$After) {
    Write-Output '[candidate signals: stable closed -> open -> closed]'
    $found = $false
    foreach ($name in @('focus', 'flags', 'caret', 'caretRect', 'cursorFlags', 'uia', 'id', 'keyboardFocus', 'valuePattern', 'textPattern')) {
        $a = Get-StableSignal $Before $name
        $b = Get-StableSignal $Open $name
        $c = Get-StableSignal $After $name
        if ($null -ne $a -and $null -ne $b -and $a -ceq $c -and $a -cne $b) {
            Write-Output ('  {0}: {1} -> {2} -> {3}' -f $name, $a, $b, $c)
            $found = $true
        }
    }
    if (-not $found) { Write-Output '  None in this run.' }
}

if ($Check) {
    $before = @{ 'focus=0x1 caret=0x0 cursorFlags=1' = 5 }
    $open = @{ 'focus=0x1 caret=0x2 cursorFlags=1' = 5; 'focus=0x1 caret=0x2 cursorFlags=0' = 2 }
    $comparison = @(Compare-States $before $open $before)
    if ($comparison.Count -ne 2 -or $comparison[1] -ne '  caret: 0x0 -> 0x2 -> 0x0') { throw 'Signal comparison self-check failed.' }
    if ($Visual -and -not [ChatFocusVisualProbe]::Check()) { throw 'Visual comparator self-check failed.' }
    if ($FocusEvents -and -not [ChatFocusEventProbe]::Check()) { throw 'Accessibility test fixture did not receive its own event.' }
    Write-Output 'Probe self-check passed; no game focus query, screenshot, or input sent.'
    return
}

$gamePids = @((Get-Process -Name heroes_x64 -ErrorAction SilentlyContinue).Id)
if ($gamePids.Count -eq 0) { throw 'No heroes_x64 process found. Start the game first; it does not have to be restarted.' }

if ($Auto) {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Please run the automatic probe as administrator.'
    }
    Write-Output 'Automatic test: keep the game in its normal view with any chat draft cleared.'
    if ($Visual) {
        $visualProbe = New-Object ChatFocusVisualProbe
        Write-Output 'Visual test: Esc, Enter, Esc, Enter, Esc. Samples the lower-left game area in memory; does not save screenshots.'
    } elseif ($FocusEvents) {
        Write-Output 'Event test: Esc, Enter, Esc, Enter, Esc. Windows accessibility metadata only; no screenshots.'
    } else { Write-Output 'Only Esc, Enter, Esc will be pressed.' }
    if ($gamePids.Count -eq 1) {
        $mainWindow = (Get-Process -Id $gamePids[0]).MainWindowHandle
        if ($mainWindow -ne [IntPtr]::Zero) { [void][ChatFocusV2Probe]::SetForegroundWindow($mainWindow) }
    }
    Write-Output 'Waiting up to 20 seconds for the game to be foreground.'
    $wait = [System.Diagnostics.Stopwatch]::StartNew()
    $target = $null
    while ($wait.Elapsed.TotalSeconds -lt 20) {
        $window = [ChatFocusV2Probe]::GetForegroundWindow()
        [uint32]$foregroundId = 0
        $thread = [ChatFocusV2Probe]::GetWindowThreadProcessId($window, [ref]$foregroundId)
        if ($thread -ne 0 -and $foregroundId -in $gamePids) {
            $target = @{ Window = $window; Thread = $thread; Id = $foregroundId }
            break
        }
        Start-Sleep -Milliseconds 100
    }
    if ($null -eq $target) { throw 'Game not foreground; no input sent.' }
    $eventProbe = $null
    try {
        if ($FocusEvents) { $eventProbe = [ChatFocusEventProbe]::new($target.Id, $target.Window) }
        Start-Sleep -Seconds 1
        $phases = @('closed-A', 'open-A', 'closed-B', 'open-B', 'closed-C')
        $phaseCount = if ($Visual -or $FocusEvents) { 5 } else { 3 }
        $snapshots = @()
        for ($i = 0; $i -lt $phaseCount; ++$i) {
            $phase = $phases[$i]
            $key = if (($i % 2) -eq 0) { 0x1B } else { 0x0D }
            if ($FocusEvents) { $eventProbe.Phase('enter-' + $phase) }
            [ChatFocusV2Probe]::Press($target.Window, $target.Thread, $target.Id, $key)
            Start-Sleep -Milliseconds 400
            if ($FocusEvents) { $eventProbe.Phase('hold-' + $phase) }
            $snapshot = Measure-State $target $i
            $snapshots += $snapshot
            Show-State $phase $snapshot
        }
        if ($Visual) { $visualProbe.Summary() }
        if ($FocusEvents) { $eventProbe.Summary() }
        if (-not $Visual -and -not $FocusEvents) { Compare-States $snapshots[0] $snapshots[1] $snapshots[2] }
    } finally {
        if ($null -ne $eventProbe) { $eventProbe.Dispose() }
    }
    Write-Output 'Done. No chat text read or entered. Phase labels describe the requested game states.'
    return
}

Write-Output "Return to the game within $DelaySeconds seconds, chat CLOSED. Do not type or send anything."
Write-Output "At ~$(($DelaySeconds + 4))s, open the empty chat box with Enter."
Write-Output "At ~$(($DelaySeconds + 11))s, close it with Esc. Stay in game until ~$(($DelaySeconds + 18))s."
Start-Sleep -Seconds $DelaySeconds
$before = Measure-State $null
Show-State 'closed-A' $before
Start-Sleep -Seconds 3
$open = Measure-State $null
Show-State 'open' $open
Start-Sleep -Seconds 3
$after = Measure-State $null
Show-State 'closed-B' $after
Compare-States $before $open $after
Write-Output 'Done. No input sent, no chat text read.'
