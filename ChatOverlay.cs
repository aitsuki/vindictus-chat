using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class ChatOverlay : NativeWindow, IDisposable
{
    const int Hotkey = 1, BackupHotkey = 2;
    const int Limit = 1024;
    static readonly Size MinimumEditorSize = new Size(400, 224);
    static readonly string PlacementFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Noban", "ChatOverlay", "window-placement.txt");
    sealed class EditorForm : Form
    {
        public bool PassiveShow { get; set; }
        protected override bool ShowWithoutActivation { get { return PassiveShow; } }
    }

    readonly NotifyIcon tray = new NotifyIcon();
    readonly EditorForm form = new EditorForm();
    readonly Timer followTimer = new Timer { Interval = 125 };
    bool gameWasForeground;
    Rectangle? savedBounds;
    readonly TextBox draft = new TextBox();
    readonly CheckBox allowMasking = new CheckBox();
    readonly RichTextBox preview = new RichTextBox();
    readonly Label previewLabel = new Label();
    readonly Button send = new Button();
    DraftWordFilter wordFilter;
    DraftWordFilter.Result checkedDraft;
    readonly Label status = new Label();
    string shortcuts;
    bool sendShortcutAvailable;
    IntPtr game;
    uint pid, thread;
    IntPtr gameFocus;
    bool registered, backupRegistered, busy;

    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct GuiInfo {
        public int Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public int Left, Top, Right, Bottom;
    }
    [StructLayout(LayoutKind.Sequential)] struct Key { public ushort Vk, Scan; public uint Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] struct Mouse { public int X, Y; public uint Data, Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] struct Data {
        [FieldOffset(0)] public Key Key;
        [FieldOffset(0)] public Mouse Mouse;
    }
    [StructLayout(LayoutKind.Sequential)] struct Input { public uint Type; public Data Data; }

    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--check") {
            if (IntPtr.Size != 8 || Marshal.SizeOf(typeof(Input)) != 40 ||
                !Valid("\u4f60\u597d") || Valid(" /w Bob hi") || Valid("x\r\ny") ||
                Valid("\0") || Valid("  ") || Valid(new string('x', Limit + 1)) ||
                !DraftWordFilter.Check() || !CheckEditor()) return 1;
            Console.WriteLine("Chat overlay checks passed; no hotkey or input sent.");
            return 0;
        }
        if (args.Length != 0) return 2;
        Application.EnableVisualStyles();
        try { using (var app = new ChatOverlay()) { app.Start(); Application.Run(); } }
        catch (Exception ex) { MessageBox.Show(ex.Message, "聊天悬浮框"); return 1; }
        return 0;
    }

    static bool CheckEditor()
    {
        using (var app = new ChatOverlay()) {
            app.wordFilter = new DraftWordFilter(new[] { "fixture" });
            app.BuildEditor();
            app.ConfigureSendMode();
            app.draft.Text = "a fixture";
            if (app.preview.Text != "a fixture" || app.form.AcceptButton != null || app.send.Enabled) return false;
            app.allowMasking.Checked = true;
            if (app.preview.Text != "a *******" || app.form.TopMost || app.followTimer.Enabled) return false;
            var oldPreview = app.preview.Size;
            app.form.ClientSize = new Size(app.form.ClientSize.Width + 80, app.form.ClientSize.Height + 60);
            return app.preview.Size == new Size(oldPreview.Width + 80, oldPreview.Height + 60) && CheckPlacement();
        }
    }

    void Start()
    {
        wordFilter = DraftWordFilter.LoadLocal();
        savedBounds = LoadPlacement();
        CreateHandle(new CreateParams { Caption = "Heroes chat overlay hotkey" });
        registered = RegisterHotKey(Handle, Hotkey, 0x4000, 0x2D); // Insert, no repeat
        backupRegistered = RegisterHotKey(Handle, BackupHotkey, 0x4003, 0x49); // Ctrl+Alt+I

        BuildEditor();
        ConfigureTray();
    }

    void BuildEditor()
    {
        form.Text = "聊天悬浮框";
        form.FormBorderStyle = FormBorderStyle.SizableToolWindow;
        form.StartPosition = FormStartPosition.Manual;
        form.ClientSize = new Size(490, 216);
        form.MinimumSize = MinimumEditorSize;
        form.ResizeEnd += (s, e) => { if (form.WindowState == FormWindowState.Normal) SavePlacement(form.Bounds); };
        form.ClientSizeChanged += (s, e) => ResizeStatus();
        form.ShowInTaskbar = false;
        form.KeyPreview = true;
        form.KeyDown += (s, e) => { if (e.KeyCode == Keys.Escape) { e.SuppressKeyPress = true; HideEditor(); } };
        form.FormClosing += (s, e) => { if (e.CloseReason == CloseReason.UserClosing) { e.Cancel = true; HideEditor(); } };
        followTimer.Tick += (s, e) => FollowGame();
        draft.SetBounds(12, 14, 466, 25);
        draft.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        draft.AccessibleName = "聊天草稿";
        draft.MaxLength = Limit;
        draft.TextChanged += (s, e) => {
            checkedDraft = wordFilter.Analyze(draft.Text);
            UpdatePreview();
            if (!busy) status.Text = EditorStatus();
        };
        allowMasking.SetBounds(12, 47, 185, 24);
        allowMasking.Text = "允许自动替换";
        allowMasking.CheckedChanged += (s, e) => {
            UpdatePreview();
            if (!busy) status.Text = EditorStatus();
        };
        previewLabel.SetBounds(12, 77, 466, 20);
        previewLabel.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        preview.SetBounds(12, 98, 466, 53);
        preview.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        preview.ReadOnly = true;
        preview.TabStop = false;
        preview.DetectUrls = false;
        preview.BackColor = SystemColors.Window;
        preview.AccessibleName = "发送预览";
        send.SetBounds(366, 169, 112, 31);
        send.Anchor = AnchorStyles.Bottom | AnchorStyles.Right;
        send.Text = "发送";
        send.Click += async (s, e) => await SendDraft();
        status.SetBounds(12, 167, 345, 43);
        status.Anchor = AnchorStyles.Bottom | AnchorStyles.Left;
        form.Controls.AddRange(new Control[] { draft, allowMasking, previewLabel, preview, status, send });
        checkedDraft = wordFilter.Analyze(draft.Text);
        UpdatePreview();
    }

    void ConfigureTray()
    {
        tray.Icon = SystemIcons.Application;
        sendShortcutAvailable = registered || backupRegistered;
        shortcuts = registered ? (backupRegistered ? "Ins / Ctrl+Alt+I" : "Ins") : "Ctrl+Alt+I";
        tray.Text = sendShortcutAvailable ? "聊天悬浮框：" + shortcuts : "聊天悬浮框：快捷键未注册";
        tray.MouseClick += (s, e) => {
            if (!busy && e.Button == MouseButtons.Left) ShowPreview(null, IntPtr.Zero);
        };
        tray.ContextMenuStrip = new ContextMenuStrip();
        tray.ContextMenuStrip.Items.Add("退出", null, (s, e) => { if (!busy) Application.ExitThread(); });
        tray.Visible = true;
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0312 && (m.WParam.ToInt32() == Hotkey || m.WParam.ToInt32() == BackupHotkey)) {
            if (!busy) OpenFromGame();
            return;
        }
        base.WndProc(ref m);
    }

    void OpenFromGame()
    {
        var window = GetForegroundWindow();
        if (form.Visible && window == form.Handle) { HideEditor(); return; }
        uint process;
        uint targetThread = GetWindowThreadProcessId(window, out process);
        if (!string.Equals(ProcessName(process), "heroes_x64", StringComparison.OrdinalIgnoreCase)) return;
        IntPtr focus = FocusOf(targetThread);
        if (focus == IntPtr.Zero || GetForegroundWindow() != window) {
            ShowPreview("未确认原游戏焦点；不会发送。", window);
            return;
        }
        game = window;
        pid = process;
        thread = targetThread;
        gameFocus = focus;
        ShowEditor(EditorStatus(), window);
        gameWasForeground = false;
        followTimer.Start();
    }

    void HideEditor()
    {
        followTimer.Stop();
        form.Hide();
        if (!busy) game = IntPtr.Zero;
    }

    void ShowPreview(string message, IntPtr anchor)
    {
        followTimer.Stop();
        game = IntPtr.Zero;
        ShowEditor(message ?? EditorStatus(), anchor);
    }

    string EditorStatus()
    {
        if (game != IntPtr.Zero) return "按 Enter 发送。游戏输入框无需提前打开，已有草稿可能被取消。";
        return sendShortcutAvailable
            ? "仅预览。请在游戏内按 " + shortcuts + " 打开可发送的悬浮窗。"
            : "仅预览。快捷键未注册，请释放热键后重启工具。";
    }

    void UpdatePreview()
    {
        var result = checkedDraft;
        if (result == null) return;
        bool mask = allowMasking.Checked;
        previewLabel.Text = !result.HasMatches ? "发送预览" : mask ? "发送预览 · 已替换高亮文字" : "发送预览 · 有命中，不会发送";
        preview.Text = mask ? result.Masked : result.Original;
        preview.SelectAll();
        preview.SelectionBackColor = SystemColors.Window;
        preview.SelectionColor = SystemColors.WindowText;
        bool[] marks = mask ? result.MaskedMarks : result.OriginalMarks;
        for (int i = 0; i < marks.Length;) {
            if (!marks[i]) { ++i; continue; }
            int start = i++;
            while (i < marks.Length && marks[i]) ++i;
            preview.Select(start, i - start);
            preview.SelectionBackColor = SystemInformation.HighContrast ? SystemColors.Highlight : Color.Khaki;
            if (SystemInformation.HighContrast) preview.SelectionColor = SystemColors.HighlightText;
        }
        preview.Select(0, 0);
    }

    void ConfigureSendMode()
    {
        bool canSend = game != IntPtr.Zero;
        send.Visible = canSend;
        send.Enabled = canSend;
        ResizeStatus();
        form.AcceptButton = canSend ? send : null;
    }

    void ResizeStatus()
    {
        int buttonSpace = game == IntPtr.Zero ? 0 : send.Width + status.Left;
        status.Width = Math.Max(0, form.ClientSize.Width - buttonSpace - status.Left * 2);
    }

    void ShowEditor(string message, IntPtr anchor)
    {
        status.Text = message;
        ConfigureSendMode();
        PlaceEditor(anchor);
        form.Show();
        form.Activate();
        SetForegroundWindow(form.Handle);
        draft.Focus();
    }

    void PlaceEditor(IntPtr anchor)
    {
        var area = (anchor == IntPtr.Zero ? Screen.FromPoint(Cursor.Position) : Screen.FromHandle(anchor)).WorkingArea;
        if (savedBounds.HasValue) {
            Rectangle target = savedBounds.Value;
            var savedArea = Screen.FromRectangle(target).WorkingArea;
            if (savedArea.IntersectsWith(target)) area = savedArea;
            else target.Location = new Point(area.Left + (area.Width - target.Width) / 2,
                                             area.Top + (area.Height - target.Height) / 2);
            form.Bounds = FitBounds(target, area);
            return;
        }
        Rect rect;
        Point center = anchor != IntPtr.Zero && GetWindowRect(anchor, out rect)
            ? new Point(rect.Left + (rect.Right - rect.Left) / 2, rect.Top + (rect.Bottom - rect.Top) / 2)
            : new Point(area.Left + area.Width / 2, area.Top + area.Height / 2);
        form.Bounds = FitBounds(new Rectangle(center.X - form.Width / 2, center.Y - form.Height / 2, form.Width, form.Height), area);
    }

    static Rectangle FitBounds(Rectangle bounds, Rectangle area)
    {
        int width = Math.Min(area.Width, Math.Max(bounds.Width, MinimumEditorSize.Width));
        int height = Math.Min(area.Height, Math.Max(bounds.Height, MinimumEditorSize.Height));
        int x = Math.Max(area.Left, Math.Min(bounds.Left, area.Right - width));
        int y = Math.Max(area.Top, Math.Min(bounds.Top, area.Bottom - height));
        return new Rectangle(x, y, width, height);
    }

    static Rectangle? ParsePlacement(string value)
    {
        var parts = value.Split(',');
        if (parts.Length != 4) return null;
        var values = new int[4];
        for (int i = 0; i < values.Length; ++i)
            if (!int.TryParse(parts[i], NumberStyles.Integer, CultureInfo.InvariantCulture, out values[i])) return null;
        if (values[0] < -100000 || values[0] > 100000 || values[1] < -100000 || values[1] > 100000 ||
            values[2] < MinimumEditorSize.Width || values[2] > 32000 || values[3] < MinimumEditorSize.Height || values[3] > 32000)
            return null;
        return new Rectangle(values[0], values[1], values[2], values[3]);
    }

    static Rectangle? LoadPlacement()
    {
        try { return ParsePlacement(File.ReadAllText(PlacementFile)); }
        catch (IOException) { return null; }
        catch (UnauthorizedAccessException) { return null; }
    }

    void SavePlacement(Rectangle bounds)
    {
        if (savedBounds == bounds) return;
        savedBounds = bounds;
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(PlacementFile));
            File.WriteAllText(PlacementFile, FormatPlacement(bounds));
        } catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    static string FormatPlacement(Rectangle bounds)
    {
        return string.Format(CultureInfo.InvariantCulture, "{0},{1},{2},{3}", bounds.X, bounds.Y, bounds.Width, bounds.Height);
    }

    static bool CheckPlacement()
    {
        var desired = new Rectangle(-1450, 30, 640, 300);
        var area = new Rectangle(-1280, 0, 1280, 720);
        return ParsePlacement(FormatPlacement(desired)) == desired && ParsePlacement("1,2,3,4") == null &&
            ParsePlacement("2147483647,0,640,300") == null &&
            FitBounds(desired, area) == new Rectangle(-1280, 30, 640, 300) &&
            FitBounds(new Rectangle(5, 8, 2000, 1000), area) == area;
    }

    void FollowGame()
    {
        if (busy) return;
        uint process;
        if (game == IntPtr.Zero || GetWindowThreadProcessId(game, out process) != thread || process != pid) {
            HideEditor();
            return;
        }
        IntPtr foreground = GetForegroundWindow();
        bool gameForeground = foreground == game;
        if (IsIconic(game) || (!gameForeground && foreground != form.Handle)) {
            if (form.Visible) form.Hide();
            gameWasForeground = false;
            return;
        }
        if (gameForeground && !gameWasForeground) {
            if (!form.Visible) {
                PlaceEditor(game);
                form.PassiveShow = true;
                try { form.Show(); }
                finally { form.PassiveShow = false; }
            }
            // Raise in the ordinary window stack, never into the topmost band.
            const uint noMoveNoSizeNoActivate = 0x0001 | 0x0002 | 0x0010;
            if (GetForegroundWindow() == game)
                SetWindowPos(form.Handle, IntPtr.Zero, 0, 0, 0, 0, noMoveNoSizeNoActivate);
        }
        gameWasForeground = gameForeground;
    }

    static string ProcessName(uint process)
    {
        if (process == 0) return null;
        try { using (var p = Process.GetProcessById((int)process)) return p.ProcessName; }
        catch (ArgumentException) { return null; }
        catch (Win32Exception) { return null; }
        catch (InvalidOperationException) { return null; }
    }

    static bool Down(int key) { return (GetAsyncKeyState(key) & 0x8000) != 0; }

    static IntPtr FocusOf(uint targetThread)
    {
        var gui = new GuiInfo { Size = Marshal.SizeOf(typeof(GuiInfo)) };
        return GetGUIThreadInfo(targetThread, ref gui) && (gui.Flags & ~1) == 0 ? gui.Focus : IntPtr.Zero;
    }

    bool GameWindowCurrent()
    {
        uint process;
        return game != IntPtr.Zero && GetForegroundWindow() == game &&
            GetWindowThreadProcessId(game, out process) == thread && process == pid;
    }

    bool TargetCurrent()
    {
        return GameWindowCurrent() && FocusOf(thread) == gameFocus && GetForegroundWindow() == game;
    }

    void RefreshGameFocus()
    {
        if (!GameWindowCurrent()) throw new InvalidOperationException("游戏窗口已变更，已停止。");
        IntPtr focus = FocusOf(thread);
        if (focus == IntPtr.Zero) throw new InvalidOperationException("无法确认游戏焦点，已停止。");
        gameFocus = focus;
        RequireTarget();
    }

    void RequireTarget()
    {
        if (!TargetCurrent()) throw new InvalidOperationException("游戏窗口或焦点已变更，已停止。");
        foreach (int key in new[] { 0x10, 0x11, 0x12, 0x5B, 0x5C, 0x0D, 0x1B, 0x01, 0x02 })
            if ((GetAsyncKeyState(key) & 0x8000) != 0) throw new InvalidOperationException("检测到按键或鼠标仍按住，已停止。");
    }

    static bool Valid(string value)
    {
        return !string.IsNullOrWhiteSpace(value) && value.Length <= Limit &&
            !value.TrimStart().StartsWith("/", StringComparison.Ordinal) && !Array.Exists(value.ToCharArray(), char.IsControl);
    }

    async Task SendDraft()
    {
        if (busy || game == IntPtr.Zero || GetForegroundWindow() != form.Handle) return;
        if (!Valid(draft.Text)) {
            status.Text = "只接受非空的单行正文，不执行斜杠命令。";
            return;
        }
        string text = checkedDraft.SendText(allowMasking.Checked);
        if (text == null) {
            status.Text = "命中本地词表，未发送。可修改高亮文字，或勾选「允许自动替换」。";
            System.Media.SystemSounds.Beep.Play();
            return;
        }
        busy = true;
        send.Enabled = false;
        draft.ReadOnly = true;
        allowMasking.Enabled = false;
        string stage = "等待确认键释放";
        try {
            // Keep the physical Enter in the overlay until it is released, then
            // send a fresh key stroke to the checked game window.
            var release = Stopwatch.StartNew();
            while (Down(0x0D) && form.Visible && GetForegroundWindow() == form.Handle && release.ElapsedMilliseconds < 1500)
                await Task.Delay(15);
            if (Down(0x0D) || !form.Visible || GetForegroundWindow() != form.Handle)
                throw new InvalidOperationException("回车未松开，或悬浮窗已失去焦点。");
            stage = "切回游戏并检查焦点";
            SetForegroundWindow(game);
            form.Hide();
            await Task.Delay(120);
            RequireTarget();
            // Escape normalizes the in-game chat state before Enter opens it.
            stage = "按 Esc 重置游戏聊天框";
            Press(0x1B);
            await Task.Delay(150);
            RefreshGameFocus();
            stage = "按回车打开游戏聊天框";
            Press(0x0D);
            await Task.Delay(180);
            RefreshGameFocus();
            stage = "准备剪贴板并请求粘贴";
            Clipboard.SetText(text, TextDataFormat.UnicodeText);
            uint pasted = GetClipboardSequenceNumber();
            RequireTarget();
            if (GetClipboardSequenceNumber() != pasted) throw new InvalidOperationException("剪贴板已变更，已停止。");
            Press(0x56, true); // Ctrl+V
            stage = "粘贴后准备按回车";
            await Task.Delay(250);
            RequireTarget();
            if (GetClipboardSequenceNumber() != pasted) throw new InvalidOperationException("剪贴板已变更，已停止。");
            Press(0x0D);
            draft.Clear();
        } catch (Exception ex) {
            tray.ShowBalloonTip(4000, "聊天悬浮框", stage + "：" + ex.Message + " 草稿已保留。", ToolTipIcon.Warning);
        } finally {
            busy = false;
            draft.ReadOnly = false;
            allowMasking.Enabled = true;
            if (!form.Visible) {
                followTimer.Stop();
                game = IntPtr.Zero;
            }
            ConfigureSendMode();
        }
    }

    static Input Stroke(ushort key, bool up)
    {
        return new Input { Type = 1, Data = new Data { Key = new Key { Vk = key, Flags = up ? 2u : 0u } } };
    }

    static void Press(ushort key, bool control = false)
    {
        const ushort ctrl = 0xA2;
        var down = Stroke(key, false);
        var up = Stroke(key, true);
        var ctrlUp = Stroke(ctrl, true);
        var input = control ? new[] { Stroke(ctrl, false), down, up, ctrlUp } : new[] { down, up };
        int size = Marshal.SizeOf(typeof(Input));
        uint count = SendInput((uint)input.Length, input, size);
        if (count == input.Length) return;
        if (count != 0) {
            var release = !control ? new[] { up } : (count == 2 ? new[] { up, ctrlUp } : new[] { ctrlUp });
            SendInput((uint)release.Length, release, size);
        }
        throw new InvalidOperationException("Windows 没有完整接收按键，未重试。");
    }

    public void Dispose()
    {
        if (registered) UnregisterHotKey(Handle, Hotkey);
        if (backupRegistered) UnregisterHotKey(Handle, BackupHotkey);
        if (Handle != IntPtr.Zero) DestroyHandle();
        tray.Visible = false;
        if (tray.ContextMenuStrip != null) tray.ContextMenuStrip.Dispose();
        tray.Dispose();
        followTimer.Dispose();
        form.Dispose();
    }
}
