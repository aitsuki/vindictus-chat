using System;
using System.ComponentModel;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

// A private, non-interactive window station has its own clipboard. Never fall
// back to WinSta0: the test must not change the user's desktop clipboard.
internal static class ClipboardDraftLocalHost
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateWindowStation(string name, uint flags, uint access, IntPtr attributes);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetProcessWindowStation(IntPtr station);
    [DllImport("user32.dll")]
    private static extern IntPtr GetProcessWindowStation();
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr devmode, uint flags, uint access,
                                               IntPtr attributes);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32.dll")]
    private static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")]
    private static extern uint CountClipboardFormats();

    private static string Encode(string value) { return Convert.ToBase64String(Encoding.UTF8.GetBytes(value)); }
    private static string Decode(string value) { return Encoding.UTF8.GetString(Convert.FromBase64String(value)); }

    [STAThread]
    private static int Main(string[] args)
    {
        try
        {
            if (args.Length == 1 && args[0] == "--desktop-clipboard") return RunDesktop();
            if (args.Length != 0) throw new InvalidOperationException("Unknown test mode.");
            var original = GetProcessWindowStation();
            const uint stationAccess = 0x0001 | 0x0002 | 0x0004 | 0x0008; // enumerate, read attributes, clipboard, create desktop
            var station = CreateWindowStation("DraftTest-" + Guid.NewGuid().ToString("N"), 0, stationAccess, IntPtr.Zero);
            if (station == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateWindowStation");
            if (!SetProcessWindowStation(station))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "SetProcessWindowStation");
            if (GetProcessWindowStation() != station || station == original)
                throw new InvalidOperationException("Private window station was not selected.");
            var desktop = CreateDesktop("DraftTest", IntPtr.Zero, IntPtr.Zero, 0, 0x1ff, IntPtr.Zero);
            if (desktop == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateDesktop");
            if (!SetThreadDesktop(desktop)) throw new Win32Exception(Marshal.GetLastWin32Error(), "SetThreadDesktop");
            if (CountClipboardFormats() != 0)
                throw new InvalidOperationException("Private clipboard was unexpectedly occupied.");

            using (var draft = new TextBox { Text = "test ABC 123" })
            {
                var handle = draft.Handle;
                RunOperations(draft, null);
            }
            // The station and desktop are private to this short-lived process and close on exit.
            return 0;
        }
        catch (Exception error)
        {
            var win32 = error as Win32Exception;
            Console.Error.WriteLine(win32 == null ? error.GetType().Name + ": " + error.Message
                                                : error.Message + " failed (Win32 " + win32.NativeErrorCode + ").");
            return 1;
        }
    }

    private static int RunDesktop()
    {
        using (var draft = new TextBox { Text = "test ABC 123" })
        {
            var lease = new ClipboardDraftDesktopLease(draft.Handle);
            using (lease) { RunOperations(draft, lease); }
            Console.WriteLine("cleanup " + lease.Cleanup);
            return 0;
        }
    }

    private static void RunOperations(TextBox draft, ClipboardDraftDesktopLease lease)
    {
        Console.WriteLine("ready " + GetClipboardSequenceNumber());
        string line;
        while ((line = Console.ReadLine()) != null && line != "quit")
        {
            var parts = line.Split(' ');
            if (line == "draft")
            {
                Console.WriteLine("draft " + Encode(draft.Text));
                continue;
            }
            uint expected;
            if (parts.Length < 2 || !uint.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out expected) ||
                expected != GetClipboardSequenceNumber())
            {
                Console.WriteLine("stale");
                continue;
            }
            draft.SelectAll();
            if (parts[0] == "copy" && parts.Length == 2)
            {
                if (lease == null) draft.Copy();
                else if (!lease.PutText(expected, draft.SelectedText)) { Console.WriteLine("stale"); continue; }
                uint sequence = GetClipboardSequenceNumber();
                string observed = Clipboard.GetText();
                if (sequence != GetClipboardSequenceNumber() || observed != draft.SelectedText)
                {
                    Console.WriteLine("stale");
                    continue;
                }
                Console.WriteLine("copied " + sequence + " " + Encode(observed));
            }
            else if (parts[0] == "paste" && parts.Length == 3)
            {
                string replacement = Decode(parts[2]);
                if (lease == null) Clipboard.SetText(replacement);
                else if (!lease.PutText(expected, replacement)) { Console.WriteLine("stale"); continue; }
                uint sequence = GetClipboardSequenceNumber();
                draft.Paste();
                Console.WriteLine("pasted " + sequence);
            }
            else
            {
                throw new InvalidOperationException("Unknown test operation.");
            }
        }
    }
}
