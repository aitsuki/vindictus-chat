# Read-only inventory of visible Windows windows owned by the installed game process.
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class ChatWindowInventory {
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    delegate bool EnumProc(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr state);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder buffer, int count);

    public static string[] Read(uint[] processIds) {
        var rows = new List<string>();
        var wanted = new HashSet<uint>(processIds);
        IntPtr foreground = GetForegroundWindow();
        EnumWindows(delegate(IntPtr window, IntPtr state) {
            uint process;
            uint thread = GetWindowThreadProcessId(window, out process);
            if (!wanted.Contains(process) || !IsWindowVisible(window)) return true;
            var name = new StringBuilder(256);
            GetClassName(window, name, name.Capacity);
            Rect client;
            string size = GetClientRect(window, out client) ? (client.Right - client.Left) + "x" + (client.Bottom - client.Top) : "unknown";
            rows.Add(string.Format("pid={0} thread={1} hwnd=0x{2:X} owner=0x{3:X} class={4} foreground={5} client={6}",
                process, thread, window.ToInt64(), GetWindow(window, 4).ToInt64(), name, window == foreground, size));
            return true;
        }, IntPtr.Zero);
        rows.Insert(0, "Visible game top-level windows: " + rows.Count);
        return rows.ToArray();
    }
}
'@
$pids = @(Get-Process -Name heroes_x64,heroes -ErrorAction SilentlyContinue | ForEach-Object { [uint32]$_.Id })
if ($pids.Count -eq 0) { Write-Output 'No game process found.'; return }
[ChatWindowInventory]::Read([uint32[]]$pids)
