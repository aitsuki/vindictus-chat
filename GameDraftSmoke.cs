using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

// One-shot, opt-in visual test. No keyboard hooks or send key. Only a fixed
// synthetic fixture in the foreground game draft can be replaced.
internal static class GameDraftSmoke
{
    private const string Fixture = "test ABC 123";
    private static readonly string Replacement = Fixture.Replace("ABC", "***");
    private const ushort Control = 0xA2;

    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct GuiInfo
    {
        public int Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Key
    {
        public ushort VirtualKey, Scan;
        public uint Flags, Time;
        public UIntPtr Extra;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Mouse
    {
        public int X, Y;
        public uint Data, Flags, Time;
        public UIntPtr Extra;
    }
    [StructLayout(LayoutKind.Explicit)] private struct InputData
    {
        [FieldOffset(0)] public Key Key;
        [FieldOffset(0)] public Mouse Mouse;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Input { public uint Type; public InputData Data; }

    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int virtualKey);
    [DllImport("user32.dll")] private static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] private static extern uint SendInput(uint count, Input[] input, int size);

    private sealed class Target
    {
        public IntPtr Window, Focus;
        public uint Pid, Thread;
        public bool Current()
        {
            uint pid;
            var info = new GuiInfo { Size = Marshal.SizeOf(typeof(GuiInfo)) };
            return GetForegroundWindow() == Window && GetWindowThreadProcessId(Window, out pid) == Thread && pid == Pid &&
                   GetGUIThreadInfo(Thread, ref info) && info.Focus == Focus && (info.Flags & ~1) == 0;
        }
    }

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--check")
        {
            if (IntPtr.Size != 8 || Marshal.SizeOf(typeof(Input)) != 40 || Replacement != "test *** 123") return 1;
            Console.WriteLine("Game draft smoke test: input layout and fixture passed; no input sent.");
            return 0;
        }
        if (args.Length != 1 || args[0] != "--replace-fixture") return 2;
        try
        {
            Target target = WaitForForeground();
            if (target == null) throw new InvalidOperationException("Game foreground and focus not established; no input sent.");
            using (var owner = new NativeWindowOwner())
            {
                var lease = new ClipboardDraftDesktopLease(owner.Handle);
                try
                {
                    uint copied = CopyAndMatch(target, lease, lease.InitialSequence, Fixture);
                    RequireTarget(target);
                    if (!lease.PutText(copied, Replacement)) throw new InvalidOperationException("Clipboard changed before paste.");
                    uint pasted = GetClipboardSequenceNumber();
                    RequireTarget(target);
                    if (GetClipboardSequenceNumber() != pasted) throw new InvalidOperationException("Clipboard changed before paste.");
                    Chord(0x56); // Ctrl+V, never Enter.
                    Thread.Sleep(180);
                    CopyAndMatch(target, lease, pasted, Replacement);
                    Console.WriteLine("Game draft readback matched replacement; no Enter was sent.");
                }
                finally
                {
                    lease.Dispose();
                    Console.WriteLine("Clipboard cleanup: " + lease.Cleanup);
                }
            }
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error.Message);
            return 1;
        }
    }

    private static Target WaitForForeground()
    {
        var limit = Stopwatch.StartNew();
        while (limit.ElapsedMilliseconds < 45000)
        {
            var window = GetForegroundWindow();
            uint pid;
            uint thread = GetWindowThreadProcessId(window, out pid);
            if (thread != 0)
            {
                try
                {
                    using (var process = Process.GetProcessById((int)pid))
                    {
                        var info = new GuiInfo { Size = Marshal.SizeOf(typeof(GuiInfo)) };
                        if (string.Equals(process.ProcessName, "heroes_x64", StringComparison.OrdinalIgnoreCase) &&
                            GetGUIThreadInfo(thread, ref info) && info.Focus != IntPtr.Zero && (info.Flags & ~1) == 0)
                        {
                            // Let the window-switch click finish, then wait for a
                            // separate click in the game to signal draft readiness.
                            Thread.Sleep(300);
                            bool released = false, clicked = false;
                            while (GetForegroundWindow() == window && limit.ElapsedMilliseconds < 45000)
                            {
                                bool button = (GetAsyncKeyState(1) & 0x8000) != 0;
                                if (released && button) clicked = true;
                                if (!button && clicked)
                                {
                                    Thread.Sleep(100);
                                    if (GetForegroundWindow() == window && GetGUIThreadInfo(thread, ref info) &&
                                        info.Focus != IntPtr.Zero && (info.Flags & ~1) == 0)
                                    {
                                        var target = new Target { Window = window, Pid = pid, Thread = thread, Focus = info.Focus };
                                        if (target.Current()) return target;
                                    }
                                    break;
                                }
                                if (!button) released = true;
                                Thread.Sleep(12);
                            }
                        }
                    }
                }
                catch (ArgumentException) { }
            }
            Thread.Sleep(50);
        }
        return null;
    }

    private static void RequireTarget(Target target)
    {
        if (!target.Current()) throw new InvalidOperationException("Game focus changed; stopped.");
        foreach (int key in new[] { 0x10, 0x11, 0x12, 0x5B, 0x5C, 0x0D })
            if ((GetAsyncKeyState(key) & 0x8000) != 0)
                throw new InvalidOperationException("A modifier or Enter is held; stopped.");
    }

    private static uint CopyAndMatch(Target target, ClipboardDraftDesktopLease lease, uint previous, string expected)
    {
        RequireTarget(target);
        if (GetClipboardSequenceNumber() != previous) throw new InvalidOperationException("Clipboard changed before copy.");
        Chord(0x41, 0x43); // Ctrl+A, Ctrl+C in the same queued batch.
        var limit = Stopwatch.StartNew();
        while (limit.ElapsedMilliseconds < 1600)
        {
            RequireTarget(target);
            uint fresh;
            bool? matched = lease.AdoptGameCopy(previous, target.Pid, expected, out fresh);
            if (matched == true) return fresh;
            if (matched == false) throw new InvalidOperationException("Game copy did not match the test fixture; stopped.");
            Thread.Sleep(35);
        }
        throw new InvalidOperationException("No fresh clipboard copy from the game; stopped.");
    }

    private static Input Stroke(ushort vk, bool up)
    {
        return new Input { Type = 1, Data = new InputData { Key = new Key { VirtualKey = vk, Flags = up ? 2u : 0u } } };
    }

    private static void Chord(params ushort[] keys)
    {
        var input = new Input[keys.Length * 2 + 2];
        input[0] = Stroke(Control, false);
        for (int i = 0; i < keys.Length; ++i)
        {
            input[i * 2 + 1] = Stroke(keys[i], false);
            input[i * 2 + 2] = Stroke(keys[i], true);
        }
        input[input.Length - 1] = Stroke(Control, true);
        uint count = SendInput((uint)input.Length, input, Marshal.SizeOf(typeof(Input)));
        if (count != input.Length)
        {
            if (count != 0)
            {
                var release = (count & 1) == 0 ? new[] { Stroke(keys[(count - 2) / 2], true), Stroke(Control, true) }
                                               : new[] { Stroke(Control, true) };
                SendInput((uint)release.Length, release, Marshal.SizeOf(typeof(Input)));
            }
            throw new InvalidOperationException("Windows did not accept the shortcut; stopped.");
        }
    }

    private sealed class NativeWindowOwner : NativeWindow, IDisposable
    {
        public NativeWindowOwner() { CreateHandle(new CreateParams { Caption = "Game draft smoke test" }); }
        public void Dispose() { if (Handle != IntPtr.Zero) DestroyHandle(); }
    }
}
