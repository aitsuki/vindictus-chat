# One-shot read-only check. No text is printed or stored; only marker equality is reported.
param([ValidatePattern('^UIA-[0-9]{4}$')][string]$Marker = 'UIA-7426')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ChatProbeWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    public static uint ForegroundProcessId() {
        uint processId;
        GetWindowThreadProcessId(GetForegroundWindow(), out processId);
        return processId;
    }
}
'@
$gameIds = @((Get-Process -Name heroes_x64 -ErrorAction SilentlyContinue).Id)
$foregroundId = [ChatProbeWindow]::ForegroundProcessId()
if ($foregroundId -eq 0 -or $foregroundId -notin $gameIds) {
    Write-Output 'status=game-not-foreground; no UIA query made'
    exit
}
$timer = [System.Diagnostics.Stopwatch]::StartNew()
$element = [System.Windows.Automation.AutomationElement]::FocusedElement
$focusMs = [math]::Round($timer.Elapsed.TotalMilliseconds, 1)
if ($null -eq $element -or $element.Current.ProcessId -ne $foregroundId -or $element.Current.IsPassword) {
    Write-Output "status=no-eligible-game-focus; focusMs=$focusMs; no text read"
    exit
}
$controlType = $element.Current.ControlType.ProgrammaticName
$valueStatus = 'unsupported'
$textStatus = 'unsupported'
$pattern = $null
if ([ChatProbeWindow]::ForegroundProcessId() -ne $foregroundId) {
    Write-Output 'status=focus-changed; no text read'
    exit
}
if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
    $valueStatus = if ($pattern.Current.Value -ceq $Marker) { 'marker-match' } else { 'marker-not-found' }
}
if ($valueStatus -ne 'marker-match' -and [ChatProbeWindow]::ForegroundProcessId() -eq $foregroundId) {
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$pattern)) {
        $text = $pattern.DocumentRange.GetText(128)
        $textStatus = if ($null -ne $text -and $text.TrimEnd("`r", "`n") -ceq $Marker) { 'marker-match' } else { 'marker-not-found' }
    }
}
$elapsed = [math]::Round($timer.Elapsed.TotalMilliseconds, 1)
Write-Output "status=checked; control=$controlType; value=$valueStatus; text=$textStatus; focusMs=$focusMs; totalUiaMs=$elapsed"
