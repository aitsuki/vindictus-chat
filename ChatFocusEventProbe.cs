using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;

// Windows accessibility event metadata only. OUTOFCONTEXT does not load code into the game.
public sealed class ChatFocusEventProbe : IDisposable
{
    const uint Quit = 0x0012;
    readonly object gate = new object();
    readonly ManualResetEventSlim ready = new ManualResetEventSlim(false);
    readonly uint process;
    readonly IntPtr targetWindow;
    readonly Thread worker;
    readonly WinEventProc callback;
    readonly List<string> events = new List<string>();
    uint workerId;
    string failure, phase = "baseline";
    int dropped;

    [StructLayout(LayoutKind.Sequential)] struct Message {
        public IntPtr Window;
        public uint Id;
        public UIntPtr WParam;
        public IntPtr LParam;
        public uint Time;
        public int X, Y;
        public uint Private;
    }
    delegate void WinEventProc(IntPtr hook, uint id, IntPtr window, int objectId, int childId, uint thread, uint time);
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetWinEventHook(uint first, uint last, IntPtr module,
        WinEventProc callback, uint process, uint thread, uint flags);
    [DllImport("user32.dll")] static extern bool UnhookWinEvent(IntPtr hook);
    [DllImport("user32.dll")] static extern bool PeekMessage(out Message msg, IntPtr window, uint first, uint last, uint remove);
    [DllImport("user32.dll")] static extern int GetMessage(out Message msg, IntPtr window, uint first, uint last);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessage(ref Message msg);
    [DllImport("user32.dll")] static extern bool PostThreadMessage(uint thread, uint msg, UIntPtr wparam, IntPtr lparam);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")] static extern uint GetCurrentProcessId();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowEx(uint exStyle, string windowClass,
        string title, uint style, int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr module, IntPtr param);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll")] static extern void NotifyWinEvent(uint id, IntPtr window, int objectId, int childId);

    public ChatFocusEventProbe(uint process, IntPtr targetWindow)
    {
        this.process = process;
        this.targetWindow = targetWindow;
        if (process == 0 || targetWindow == IntPtr.Zero) throw new ArgumentException("A game process and window are required.");
        callback = Receive;
        worker = new Thread(Listen) { IsBackground = true };
        worker.Start();
        ready.Wait();
        if (failure != null) { Dispose(); throw new InvalidOperationException(failure); }
    }

    void Listen()
    {
        var hooks = new List<IntPtr>();
        try {
            Message msg;
            workerId = GetCurrentThreadId();
            PeekMessage(out msg, IntPtr.Zero, 0, 0, 0);
            const uint outsideProcess = 0;
            hooks.Add(SetWinEventHook(0x8000, 0x800B, IntPtr.Zero, callback, process, 0, outsideProcess));
            hooks.Add(SetWinEventHook(0x8014, 0x8014, IntPtr.Zero, callback, process, 0, outsideProcess));
            if (hooks.Contains(IntPtr.Zero)) throw new InvalidOperationException("Could not register out-of-context accessibility events.");
            ready.Set();
            while (GetMessage(out msg, IntPtr.Zero, 0, 0) > 0) DispatchMessage(ref msg);
        } catch (Exception ex) { lock (gate) failure = ex.Message; }
        finally {
            foreach (var hook in hooks) if (hook != IntPtr.Zero) UnhookWinEvent(hook);
            ready.Set();
        }
    }

    static string EventName(uint id, int objectId)
    {
        if (id == 0x8005) return "focus";
        if (id == 0x8014) return "text-selection";
        if (objectId != -8) return null; // OBJID_CARET
        switch (id) {
            case 0x8000: return "caret-create";
            case 0x8001: return "caret-destroy";
            case 0x8002: return "caret-show";
            case 0x8003: return "caret-hide";
            case 0x800B: return "caret-move";
            default: return null;
        }
    }

    void Receive(IntPtr hook, uint id, IntPtr window, int objectId, int childId, uint thread, uint time)
    {
        string kind = EventName(id, objectId);
        if (kind == null) return;
        lock (gate) {
            if (events.Count >= 192) { ++dropped; return; }
            events.Add(string.Format("  {0}: {1} window={2} object={3} child={4}", phase, kind,
                window == targetWindow ? "main" : window == IntPtr.Zero ? "none" : "other-game-window", objectId, childId));
        }
    }

    public void Phase(string name) { lock (gate) phase = name; }

    public string[] Summary()
    {
        lock (gate) {
            var lines = new List<string> { "[Windows accessibility event observations]" };
            lines.AddRange(events);
            if (events.Count == 0) lines.Add("  No matching focus, caret, or text selection events observed.");
            if (dropped > 0) lines.Add("  Additional events omitted: " + dropped);
            if (failure != null) lines.Add("  Listener stopped: " + failure);
            return lines.ToArray();
        }
    }

    public static bool Check() {
        if (EventName(0x8005, -4) != "focus" || EventName(0x8014, -4) != "text-selection" ||
            EventName(0x800B, -8) != "caret-move" || EventName(0x800B, -4) != null) return false;
        IntPtr fixture = CreateWindowEx(0, "STATIC", "", 0, 0, 0, 1, 1, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        if (fixture == IntPtr.Zero) return false;
        try {
            using (var probe = new ChatFocusEventProbe(GetCurrentProcessId(), fixture)) {
                NotifyWinEvent(0x8005, fixture, -4, 0);
                for (int i = 0; i < 50; ++i) {
                    lock (probe.gate) if (probe.events.Contains("  baseline: focus window=main object=-4 child=0")) return true;
                    Thread.Sleep(20);
                }
                return false;
            }
        } finally { DestroyWindow(fixture); }
    }

    public void Dispose()
    {
        if (worker.IsAlive) {
            PostThreadMessage(workerId, Quit, UIntPtr.Zero, IntPtr.Zero);
            worker.Join();
        }
        ready.Dispose();
    }
}
