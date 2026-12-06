using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

// Test-only lease. Only use an empty clipboard or this harness's disposable
// fixture. Never overwrite the clipboard after an outside change.
internal sealed class ClipboardDraftDesktopLease : IDisposable
{
    private const uint UnicodeText = 13;
    private const uint Moveable = 2;
    private readonly IntPtr window;
    private readonly List<Format> initial = new List<Format>();
    private readonly uint initialSequence;
    private bool wrote;
    private IntPtr adoptedOwner;
    private uint adoptedSequence;

    private sealed class Format
    {
        public readonly uint Id;
        public readonly byte[] Bytes;
        public Format(uint id, byte[] bytes) { Id = id; Bytes = bytes; }
    }

    [DllImport("user32.dll", SetLastError = true)] private static extern bool OpenClipboard(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool CloseClipboard();
    [DllImport("user32.dll", SetLastError = true)] private static extern uint EnumClipboardFormats(uint previous);
    [DllImport("user32.dll", SetLastError = true)] private static extern IntPtr GetClipboardData(uint format);
    [DllImport("user32.dll", SetLastError = true)] private static extern IntPtr SetClipboardData(uint format, IntPtr data);
    [DllImport("user32.dll", SetLastError = true)] private static extern bool EmptyClipboard();
    [DllImport("user32.dll")] private static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] private static extern IntPtr GetClipboardOwner();
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern IntPtr GlobalAlloc(uint flags, UIntPtr size);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern IntPtr GlobalLock(IntPtr data);
    [DllImport("kernel32.dll")] private static extern bool GlobalUnlock(IntPtr data);
    [DllImport("kernel32.dll")] private static extern IntPtr GlobalFree(IntPtr data);
    [DllImport("kernel32.dll")] private static extern UIntPtr GlobalSize(IntPtr data);

    public ClipboardDraftDesktopLease(IntPtr hwnd)
    {
        window = hwnd;
        Open();
        try
        {
            var formats = new List<uint>();
            uint id = 0;
            for (;;)
            {
                id = EnumClipboardFormats(id);
                if (id == 0)
                {
                    if (Marshal.GetLastWin32Error() != 0) throw new Win32Exception();
                    break;
                }
                if (id != 1 && id != 7 && id != UnicodeText && id != 16)
                    throw new InvalidOperationException("Desktop clipboard has a non-text format; left untouched.");
                formats.Add(id);
            }
            if (formats.Count != 0)
            {
                if (!formats.Contains(UnicodeText))
                    throw new InvalidOperationException("Desktop clipboard is not empty or a test fixture; left untouched.");
                byte[] bytes = ReadFormat(UnicodeText);
                try
                {
                    if (!StartsWithTerminatedText(bytes, "test ABC 123") &&
                        !StartsWithTerminatedText(bytes, "test *** 123"))
                        throw new InvalidOperationException("Desktop clipboard is not empty or a test fixture; left untouched.");
                }
                finally { Array.Clear(bytes, 0, bytes.Length); }
            }
            foreach (uint format in formats) initial.Add(new Format(format, ReadFormat(format)));
            initialSequence = GetClipboardSequenceNumber();
        }
        finally { CloseClipboard(); }
    }

    public string Cleanup { get; private set; }
    public uint InitialSequence { get { return initialSequence; } }

    // Called only by the game smoke test immediately after its own Copy command.
    // Returns null if there was no new copy from the intended process. The test
    // never exports clipboard text, only whether it was the expected fixture.
    public bool? AdoptGameCopy(uint previous, uint processId, string fixture, out uint sequence)
    {
        sequence = previous;
        Open();
        try
        {
            if (GetClipboardSequenceNumber() == previous) return null;
            IntPtr owner = GetClipboardOwner();
            uint ownerPid;
            if (owner == IntPtr.Zero || GetWindowThreadProcessId(owner, out ownerPid) == 0 || ownerPid != processId)
                return null;
            wrote = true;
            adoptedOwner = owner;
            adoptedSequence = GetClipboardSequenceNumber();
            byte[] bytes = ReadFormat(UnicodeText);
            try { return StartsWithTerminatedText(bytes, fixture); }
            finally
            {
                sequence = adoptedSequence = GetClipboardSequenceNumber();
                Array.Clear(bytes, 0, bytes.Length);
            }
        }
        finally { CloseClipboard(); }
    }

    public bool PutText(uint expected, string text)
    {
        if (!wrote && initialSequence != expected) return false;
        return Replace(expected, new[] { new Format(UnicodeText, Encoding.Unicode.GetBytes(text + '\0')) }, false);
    }

    private void Open()
    {
        for (var attempt = 0; attempt != 10; ++attempt)
        {
            if (OpenClipboard(window)) return;
            System.Threading.Thread.Sleep(20);
        }
        throw new InvalidOperationException("Could not acquire the desktop clipboard.");
    }

    private static bool StartsWithTerminatedText(byte[] bytes, string text)
    {
        byte[] expected = Encoding.Unicode.GetBytes(text + '\0');
        if (bytes.Length < expected.Length) return false;
        for (int i = 0; i != expected.Length; ++i)
            if (bytes[i] != expected[i]) return false;
        return true;
    }

    private static byte[] ReadFormat(uint format)
    {
        IntPtr value = GetClipboardData(format);
        if (value == IntPtr.Zero) throw new InvalidOperationException("Could not back up a clipboard text format.");
        ulong size = GlobalSize(value).ToUInt64();
        if (size == 0 || size > 1024 * 1024)
            throw new InvalidOperationException("Clipboard text format cannot be safely backed up.");
        var raw = new byte[(int)size];
        IntPtr source = GlobalLock(value);
        if (source == IntPtr.Zero) throw new Win32Exception();
        try { Marshal.Copy(source, raw, 0, raw.Length); }
        finally { GlobalUnlock(value); }
        return raw;
    }

    private bool Replace(uint expected, IList<Format> formats, bool restoring)
    {
        var prepared = new IntPtr[formats.Count];
        try
        {
            for (int i = 0; i != prepared.Length; ++i)
            {
                byte[] bytes = formats[i].Bytes;
                prepared[i] = GlobalAlloc(Moveable, new UIntPtr((uint)bytes.Length));
                if (prepared[i] == IntPtr.Zero) throw new Win32Exception();
                IntPtr dest = GlobalLock(prepared[i]);
                if (dest == IntPtr.Zero) throw new Win32Exception();
                try { Marshal.Copy(bytes, 0, dest, bytes.Length); }
                finally { GlobalUnlock(prepared[i]); }
            }

            Open();
            try
            {
                // Reading synthesized formats can advance the sequence without
                // anyone copying. For cleanup check ownership under the lock.
                IntPtr owner = GetClipboardOwner();
                uint sequence = GetClipboardSequenceNumber();
                if (wrote && owner != window &&
                    (owner == IntPtr.Zero || owner != adoptedOwner || sequence != adoptedSequence)) return false;
                if (!restoring && GetClipboardSequenceNumber() != expected) return false;
                if (!EmptyClipboard()) throw new Win32Exception();
                wrote = true;
                for (int i = 0; i != prepared.Length; ++i)
                {
                    if (SetClipboardData(formats[i].Id, prepared[i]) == IntPtr.Zero) throw new Win32Exception();
                    prepared[i] = IntPtr.Zero; // The clipboard owns the allocation now.
                }
                return true;
            }
            finally { CloseClipboard(); }
        }
        finally
        {
            foreach (IntPtr data in prepared) if (data != IntPtr.Zero) GlobalFree(data);
        }
    }

    public void Dispose()
    {
        if (Cleanup != null) return;
        try
        {
            Cleanup = !wrote ? "no-write"
                : Replace(0, initial, true) ? "restored" : "external-change-preserved";
        }
        finally
        {
            // Never retain the user's clipboard outside this process or beyond the test.
            foreach (var format in initial) Array.Clear(format.Bytes, 0, format.Bytes.Length);
            initial.Clear();
        }
    }
}
