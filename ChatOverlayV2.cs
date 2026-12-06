using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

// Display-only prototype. No keyboard hook, hotkey registration, or SendInput.
internal sealed class ChatOverlayV2 : ApplicationContext
{
    sealed class ChatEstimate
    {
        bool enterDown, escapeDown;
        public bool Open { get; private set; }

        public void Reset(bool enter, bool escape)
        {
            enterDown = enter;
            escapeDown = escape;
            Open = false;
        }

        public bool IsNewEnter(bool enter) { return enter && !enterDown; }

        public bool Observe(bool enter, bool escape, bool modified, bool allowOpen = true)
        {
            bool enterPressed = IsNewEnter(enter);
            bool escapePressed = escape && !escapeDown;
            enterDown = enter;
            escapeDown = escape;
            if (escapePressed) Open = false;
            else if (enterPressed && !modified && !escape && (Open || allowOpen)) Open = !Open;
            return Open;
        }
    }

    sealed class PassiveWindow : Form
    {
        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams {
            get {
                const int noActivate = 0x08000000;
                var style = base.CreateParams;
                style.ExStyle |= noActivate;
                return style;
            }
        }
    }

    readonly Timer timer = new Timer { Interval = 15 };
    readonly Timer previewTimer = new Timer { Interval = 7000 };
    static readonly string ReportPath = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "status.log");
    int reportLines;
    readonly ChatEstimate estimate = new ChatEstimate();
    readonly PassiveWindow window = new PassiveWindow();
    readonly NotifyIcon tray = new NotifyIcon();
    IntPtr observedWindow;
    uint gameProcess;

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct CursorInfo {
        public int Size, Flags;
        public IntPtr Cursor;
        public int X, Y;
    }
    [StructLayout(LayoutKind.Sequential)] struct GuiInfo {
        public int Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CursorInfo info);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--check") {
            if (!Check() || !CheckCardPaint()) return 1;
            Console.WriteLine("V2 state and card paint checks passed; no key state queried or input sent.");
            return 0;
        }
        if (args.Length != 0) return 2;
        Application.EnableVisualStyles();
        using (var app = new ChatOverlayV2()) Application.Run(app);
        return 0;
    }

    static void ConfigureCard(PassiveWindow window)
    {
        window.Text = "聊天悬浮窗 V2（实验）";
        window.FormBorderStyle = FormBorderStyle.FixedToolWindow;
        window.ControlBox = false;
        window.StartPosition = FormStartPosition.Manual;
        window.ShowInTaskbar = false;
        window.ClientSize = new Size(350, 70);
        window.Controls.Add(new Label {
            Text = "推断：聊天框已打开\n仅测试弹窗，不会输入或发送。",
            AutoSize = false, TextAlign = ContentAlignment.MiddleCenter, Dock = DockStyle.Fill
        });
    }

    static bool CheckCardPaint()
    {
        using (var card = new PassiveWindow()) {
            ConfigureCard(card);
            var displayArea = SystemInformation.VirtualScreen;
            card.Location = new Point(displayArea.Left - card.Width - 32, displayArea.Top);
            card.Show(); // Render our own card off-screen without activating it.
            var label = card.Controls[0];
            using (var image = new Bitmap(label.Width, label.Height)) {
                label.DrawToBitmap(image, new Rectangle(Point.Empty, label.Size));
                var background = image.GetPixel(5, 5).ToArgb();
                for (int y = 5; y < label.Height - 5; ++y)
                    for (int x = 20; x < label.Width - 20; ++x)
                        if (image.GetPixel(x, y).ToArgb() != background) return true;
            }
            return false;
        }
    }

    ChatOverlayV2()
    {
        ConfigureCard(window);
        try { File.WriteAllText(ReportPath, "V2 started. No chat text is collected.\r\n"); }
        catch (IOException) { } catch (UnauthorizedAccessException) { }
        tray.Icon = SystemIcons.Information;
        tray.Text = "聊天悬浮窗 V2（左键预览）";
        tray.MouseClick += (s, e) => {
            if (e.Button != MouseButtons.Left) return;
            previewTimer.Stop();
            var area = Screen.FromPoint(Cursor.Position).WorkingArea;
            window.TopMost = true; // Only for the explicit desktop display test.
            window.Location = new Point(area.Left + (area.Width - window.Width) / 2, area.Top + (area.Height - window.Height) / 2);
            window.Show();
            Report("desktop preview: visible=" + IsWindowVisible(window.Handle) + " bounds=" + window.Bounds);
            previewTimer.Start();
        };
        previewTimer.Tick += (s, e) => {
            previewTimer.Stop();
            observedWindow = IntPtr.Zero;
            HidePreview();
        };
        tray.ContextMenuStrip = new ContextMenuStrip();
        tray.ContextMenuStrip.Items.Add("退出 V2", null, (s, e) => ExitThread());
        tray.Visible = true;
        timer.Tick += (s, e) => SampleForeground();
        timer.Start();
    }

    static bool Down(int key) { return (GetAsyncKeyState(key) & 0x8000) != 0; }

    static uint GetGameProcess(IntPtr candidate)
    {
        uint pid;
        if (candidate == IntPtr.Zero || GetWindowThreadProcessId(candidate, out pid) == 0) return 0;
        try {
            using (var p = Process.GetProcessById((int)pid)) {
                return string.Equals(p.ProcessName, "heroes_x64", StringComparison.OrdinalIgnoreCase) ? pid : 0;
            }
        } catch (ArgumentException) { return 0; }
        catch (InvalidOperationException) { return 0; }
        catch (System.ComponentModel.Win32Exception) { return 0; }
    }

    void SampleForeground()
    {
        if (previewTimer.Enabled) return;
        IntPtr active = GetForegroundWindow();
        if (active != observedWindow) {
            observedWindow = active;
            var previousGame = gameProcess;
            gameProcess = GetGameProcess(active);
            if (gameProcess != 0 || previousGame != 0)
                Report(gameProcess != 0 ? "game foreground" : "game left foreground");
            HidePreview();
            // Starting a new foreground visit assumes the chat box is closed.
            // Take the key baseline so a key held during an app switch is not an event.
            estimate.Reset(gameProcess != 0 && Down(0x0D), gameProcess != 0 && Down(0x1B));
            return;
        }
        if (gameProcess == 0) return;
        bool enter = Down(0x0D), escape = Down(0x1B);
        bool modified = enter && (Down(0x10) || Down(0x11) || Down(0x12) || Down(0x5B) || Down(0x5C));
        uint pid;
        uint thread = GetWindowThreadProcessId(active, out pid);
        if (GetForegroundWindow() != active || thread == 0 || pid != gameProcess) {
            observedWindow = IntPtr.Zero;
            HidePreview();
            return;
        }
        bool wasOpen = estimate.Open;
        bool allowOpen = !wasOpen && !modified && !escape && estimate.IsNewEnter(enter) && TryGameplayContext(thread);
        bool isOpen = estimate.Observe(enter, escape, modified, allowOpen);
        if (wasOpen != isOpen) Report(isOpen ? "game Enter observed; opening preview" : "chat estimated closed");
        if (isOpen) ShowPreview(active);
        else HidePreview();
    }

    bool TryGameplayContext(uint thread)
    {
        var cursor = new CursorInfo { Size = Marshal.SizeOf(typeof(CursorInfo)) };
        var gui = new GuiInfo { Size = Marshal.SizeOf(typeof(GuiInfo)) };
        bool gotCursor = GetCursorInfo(ref cursor), gotGui = GetGUIThreadInfo(thread, ref gui);
        bool allowed = gotCursor && gotGui && AllowsOpen(cursor.Flags, gui.Flags);
        Report("Enter context: cursorFlags=" + (gotCursor ? "0x" + cursor.Flags.ToString("X") : "unavailable") +
               " guiFlags=" + (gotGui ? "0x" + gui.Flags.ToString("X") : "unavailable") +
               " result=" + (allowed ? "candidate" : "suppressed"));
        return allowed;
    }

    // Negative signals only. A game-drawn dialog may expose neither flag.
    static bool AllowsOpen(int cursorFlags, int guiFlags)
    {
        const int cursorShowing = 0x01;
        const int menuOrMove = 0x1E;
        return (cursorFlags & cursorShowing) == 0 && (guiFlags & menuOrMove) == 0;
    }

    void ShowPreview(IntPtr game)
    {
        if (window.Visible || GetForegroundWindow() != game) return;
        var workArea = Screen.FromHandle(game).WorkingArea;
        Rect bounds;
        var gameArea = GetWindowRect(game, out bounds)
            ? Rectangle.Intersect(workArea, Rectangle.FromLTRB(bounds.Left, bounds.Top, bounds.Right, bounds.Bottom))
            : workArea;
        if (gameArea.Width < window.Width || gameArea.Height < window.Height) gameArea = workArea;
        window.Location = new Point(gameArea.Left + (gameArea.Width - window.Width) / 2,
                                    gameArea.Top + Math.Min(64, Math.Max(0, gameArea.Height - window.Height)));
        // Only keep the test card above the game while its window is foreground.
        window.TopMost = true;
        window.Show();
        if (GetForegroundWindow() == game) {
            const uint noMoveNoSizeNoActivate = 0x0013;
            bool raised = SetWindowPos(window.Handle, new IntPtr(-1), 0, 0, 0, 0, noMoveNoSizeNoActivate);
            Report("game preview: visible=" + IsWindowVisible(window.Handle) + " raised=" + raised +
                   " bounds=" + window.Bounds + " gameArea=" + gameArea);
        } else {
            Report("game foreground lost while showing preview");
            HidePreview();
        }
    }

    void HidePreview()
    {
        if (window.Visible) window.Hide();
        if (window.TopMost) window.TopMost = false;
    }

    void Report(string message)
    {
        if (reportLines++ >= 100) return;
        try { File.AppendAllText(ReportPath, DateTime.Now.ToString("HH:mm:ss.fff") + " " + message + Environment.NewLine); }
        catch (IOException) { } catch (UnauthorizedAccessException) { }
    }

    static bool Check()
    {
        var state = new ChatEstimate();
        if (!AllowsOpen(0, 0) || AllowsOpen(1, 0) || AllowsOpen(0, 4)) return false;
        state.Reset(false, false);
        if (state.Observe(true, false, false, false) || state.Observe(true, false, false, true)) return false;
        state.Reset(true, false);
        if (state.Observe(true, false, false) || state.Observe(false, false, false)) return false;
        if (state.Observe(true, false, true) || state.Observe(false, false, false)) return false;
        if (!state.Observe(true, false, false) || !state.Observe(true, false, false)) return false;
        if (!state.Observe(false, false, false) || state.Observe(true, false, false)) return false;
        state.Observe(false, false, false);
        if (!state.Observe(true, false, false) || state.Observe(false, true, false)) return false;
        state.Observe(false, false, false);
        if (!state.Observe(true, false, false)) return false;
        state.Reset(false, false);
        return !state.Open;
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) {
            timer.Dispose();
            previewTimer.Dispose();
            tray.Visible = false;
            tray.ContextMenuStrip.Dispose();
            tray.Dispose();
            window.Dispose();
        }
        base.Dispose(disposing);
    }
}
