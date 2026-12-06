// Controlled WPF test window. No desktop-wide input profile changes or key injection.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;

internal static class ChatTsfProbeHost
{
    private static Guid Clsid = new Guid("524ABAE2-06F1-49F5-8FF2-0216CCAF7011");
    private static Guid Profile = new Guid("524ABAE2-06F1-49F5-8FF2-0216CCAF7012");
    private static readonly Guid Profiles = new Guid("33C53A50-F456-4884-B049-85FD643ECFED");
    private const uint ForProcess = 0x10000000;
    private const uint DontCareCurrentLanguage = 4;
    private const uint EnableProfile = 1;
    private const uint DisableProfile = 2;

    [ComImport, Guid("AA80E801-2021-11D2-93E0-0060B067B86E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IThreadManager
    {
        [PreserveSig] int Activate(out uint client);
        [PreserveSig] int Deactivate();
    }

    [ComImport, Guid("71C6E74C-0F28-11D8-A82A-00065B84435C"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IProfileManager
    {
        [PreserveSig] int ActivateProfile(uint type, ushort lang, ref Guid clsid, ref Guid profile, IntPtr hkl, uint flags);
        [PreserveSig] int DeactivateProfile(uint type, ushort lang, ref Guid clsid, ref Guid profile, IntPtr hkl, uint flags);
    }

    [ComImport, Guid("AA80E7F0-2021-11D2-93E0-0060B067B86E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IKeystrokeManager
    {
        [PreserveSig] int AdviseKeyEventSink(uint client, IntPtr sink, int foreground);
        [PreserveSig] int UnadviseKeyEventSink(uint client);
        [PreserveSig] int GetForeground(out Guid clsid);
        [PreserveSig] int TestKeyDown(IntPtr key, IntPtr data, out int eaten);
        [PreserveSig] int TestKeyUp(IntPtr key, IntPtr data, out int eaten);
        [PreserveSig] int KeyDown(IntPtr key, IntPtr data, out int eaten);
        [PreserveSig] int KeyUp(IntPtr key, IntPtr data, out int eaten);
    }

    [DllImport("msctf.dll")] private static extern int TF_GetThreadMgr([MarshalAs(UnmanagedType.IUnknown)] out object manager);
    [DllImport("msctf.dll")] private static extern int TF_CreateThreadMgr([MarshalAs(UnmanagedType.IUnknown)] out object manager);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();

    [STAThread]
    private static int Main(string[] args)
    {
        bool enter = args.Length == 1 && args[0] == "Enter";
        bool fixture = args.Length == 1 && args[0] == "SendFixture";
        if (args.Length != 0 && !enter && !fixture) return 1;
        if (fixture)
        {
            Clsid = new Guid("524ABAE2-06F1-49F5-8FF2-0216CCAF7021");
            Profile = new Guid("524ABAE2-06F1-49F5-8FF2-0216CCAF7022");
        }
        string prefix = Path.Combine(Path.GetTempPath(), fixture ? "noban-chat-send-fixture"
                                      : enter ? "noban-chat-enter-probe" : "noban-chat-tsf-control");
        string armPath = prefix + ".armed", resultPath = prefix + ".result";
        if (File.Exists(armPath) || File.Exists(resultPath)) { Console.WriteLine("Probe path occupied; stopped."); return 1; }
        var app = new Application();
        var text = new TextBox { Text = fixture ? "\u4f60\u597d" : "74260", FontSize = 22, Margin = new Thickness(12) };
        var window = new Window { Title = "Local TSF diagnostic", Width = 350, Height = 115, Content = text };
        IProfileManager profiles = null;
        IThreadManager thread = null;
        IKeystrokeManager keys = null;
        bool threadActive = false;
        bool armed = false, activated = false;
        int exit = 1, ticks = 0;
        bool enterOwned = false;
        bool fixturePassed = false;
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(400) };
        timer.Tick += delegate
        {
            try
            {
                if (++ticks == 1)
                {
                    if (GetForegroundWindow() != new WindowInteropHelper(window).Handle)
                        throw new InvalidOperationException("Test window did not get foreground; no input was sent.");
                    text.Focus();
                    text.CaretIndex = fixture ? text.Text.Length : 4;
                    object manager;
                    Marshal.ThrowExceptionForHR(TF_CreateThreadMgr(out manager));
                    thread = (IThreadManager)manager;
                    uint client;
                    Marshal.ThrowExceptionForHR(thread.Activate(out client));
                    threadActive = true;
                    profiles = (IProfileManager)Activator.CreateInstance(Type.GetTypeFromCLSID(Profiles));
                    int hr = profiles.ActivateProfile(1, 0x0804, ref Clsid, ref Profile, IntPtr.Zero,
                                                      ForProcess | DontCareCurrentLanguage | EnableProfile);
                    Console.WriteLine("ActivateProfile=0x{0:X8}", hr);
                    if (hr != 0) throw new InvalidOperationException("Windows did not activate the probe profile.");
                    activated = true;
                }
                else if (ticks == 4)
                {
                    if (GetForegroundWindow() != new WindowInteropHelper(window).Handle || !text.IsKeyboardFocused)
                        throw new InvalidOperationException("Test window lost focus; no input was sent.");
                    object manager;
                    Marshal.ThrowExceptionForHR(TF_GetThreadMgr(out manager));
                    keys = (IKeystrokeManager)manager;
                    Guid active;
                    Marshal.ThrowExceptionForHR(keys.GetForeground(out active));
                    if (active != Clsid) throw new InvalidOperationException("Diagnostic profile is not the focused TSF service.");
                    using (var file = new FileStream(armPath, FileMode.CreateNew)) { armed = true; }
                    // Call only this process's TSF keystroke manager, not SendInput.
                    IntPtr key = new IntPtr(enter || fixture ? 0x0D : 0xBC);
                    IntPtr keyData = new IntPtr(enter || fixture ? 0x1C0001 : 0x330001);
                    int tested, down = 0;
                    Marshal.ThrowExceptionForHR(keys.TestKeyDown(key, keyData, out tested));
                    Console.WriteLine("TestKeyDown.eaten={0}", tested);
                    if (tested != 0) Marshal.ThrowExceptionForHR(keys.KeyDown(key, keyData, out down));
                    fixturePassed = fixture && tested == 0;
                    if (enter)
                    {
                        int repeat, testedUp, up = 0;
                        Marshal.ThrowExceptionForHR(keys.TestKeyDown(key, new IntPtr(0x401C0001), out repeat));
                        IntPtr upData = new IntPtr(unchecked((int)0xC01C0001));
                        Marshal.ThrowExceptionForHR(keys.TestKeyUp(key, upData, out testedUp));
                        if (testedUp != 0) Marshal.ThrowExceptionForHR(keys.KeyUp(key, upData, out up));
                        int unarmed;
                        Marshal.ThrowExceptionForHR(keys.TestKeyDown(key, keyData, out unarmed));
                        Console.WriteLine("Enter: down={0}, repeat={1}, test-up={2}, up={3}, unarmed={4}",
                                          down, repeat, testedUp, up, unarmed);
                        enterOwned = tested != 0 && down != 0 && repeat != 0 && testedUp != 0 && up != 0 && unarmed == 0;
                    }
                }
                else if (ticks > 4 && File.Exists(resultPath))
                {
                    string status = File.ReadAllText(resultPath);
                    Console.WriteLine("Text probe={0}", status);
                    bool unchanged = text.Text == "74260" && text.CaretIndex == 4 && text.SelectionLength == 0;
                    Console.WriteLine("Draft and caret unchanged={0}", unchanged);
                    bool pass = fixture
                        ? fixturePassed && status == "rewrite-verified" && text.Text == "\u8c22\u8c22"
                        : unchanged && (enter ? enterOwned && status == "enter-down-and-up-owned"
                                             : status == "left=-4/4/match right=1/1/match");
                    if (fixture) Console.WriteLine("Fixture rewritten and Return left to host={0}", pass);
                    exit = pass ? 0 : 1;
                    window.Close();
                }
                else if (ticks == 15) { Console.WriteLine("No text probe result."); window.Close(); }
            }
            catch (Exception e) { Console.WriteLine(e.Message); window.Close(); }
        };
        window.Loaded += delegate { text.Focus(); timer.Start(); };
        window.Closed += delegate
        {
            timer.Stop();
            if (profiles != null) profiles.DeactivateProfile(1, 0x0804, ref Clsid, ref Profile, IntPtr.Zero,
                                                              DisableProfile | (activated ? ForProcess : 0));
            if (threadActive) thread.Deactivate();
            if (armed) { File.Delete(armPath); File.Delete(resultPath); }
        };
        app.Run(window);
        return exit;
    }
}
