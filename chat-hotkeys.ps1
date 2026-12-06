param([switch]$Check)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

public sealed class ChatHotkeys : NativeWindow, IDisposable {
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool RegisterHotKey(IntPtr window, int id, uint mod, uint key);
    [DllImport("user32.dll")]
    static extern bool UnregisterHotKey(IntPtr window, int id);

    readonly NotifyIcon tray = new NotifyIcon();
    readonly string node, script;
    string backup;
    bool rewriteRegistered, restoreRegistered;

    ChatHotkeys(string nodePath, string scriptPath) {
        node = nodePath;
        script = scriptPath;
    }

    public static void Run(string node, string script) {
        using (var app = new ChatHotkeys(node, script)) {
            app.Start();
            Application.Run();
        }
    }

    public static void VerifyBridge(string node, string script) {
        using (var app = new ChatHotkeys(node, script)) {
            if (app.Rewrite("\u8349w") != "\u613Avv")
                throw new InvalidOperationException("Unexpected rewrite result.");
        }
    }

    void Start() {
        CreateHandle(new CreateParams { Caption = "Heroes Chat Hotkeys" });
        const uint ctrlAltNoRepeat = 0x4003;
        rewriteRegistered = RegisterHotKey(Handle, 1, ctrlAltNoRepeat, 0x77); // F8
        restoreRegistered = RegisterHotKey(Handle, 2, ctrlAltNoRepeat, 0x78); // F9
        if (!rewriteRegistered || !restoreRegistered)
            throw new InvalidOperationException("Could not register Ctrl+Alt+F8/F9. Another copy or app may already use them.");

        tray.Icon = System.Drawing.SystemIcons.Application;
        tray.Text = "Heroes chat: Ctrl+Alt+F8 / F9";
        tray.ContextMenuStrip = new ContextMenuStrip();
        tray.ContextMenuStrip.Items.Add("Rewrite clipboard", null, (s, e) => Act(1));
        tray.ContextMenuStrip.Items.Add("Restore original", null, (s, e) => Act(2));
        tray.ContextMenuStrip.Items.Add("Exit", null, (s, e) => Application.ExitThread());
        tray.Visible = true;
        Notify("Ctrl+Alt+F8: rewrite clipboard. Ctrl+Alt+F9: restore original.");
    }

    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x0312) { Act(m.WParam.ToInt32()); return; }
        base.WndProc(ref m);
    }

    string Rewrite(string message) {
        var info = new ProcessStartInfo {
            FileName = node, Arguments = "\"" + script + "\"", UseShellExecute = false,
            CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true,
            RedirectStandardError = true, StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
        };
        using (var process = Process.Start(info)) {
            var stdout = process.StandardOutput.ReadToEndAsync();
            var stderr = process.StandardError.ReadToEndAsync();
            byte[] input = Encoding.UTF8.GetBytes(message);
            using (var stream = process.StandardInput.BaseStream) stream.Write(input, 0, input.Length);
            if (!process.WaitForExit(8000)) {
                process.Kill();
                throw new TimeoutException("Rewrite timed out; clipboard unchanged.");
            }
            if (process.ExitCode != 0) throw new InvalidOperationException("Rewrite failed; check replacements.json and the word list.");
            stderr.GetAwaiter().GetResult();
            return stdout.GetAwaiter().GetResult();
        }
    }

    void Act(int id) {
        try {
            if (id == 2) {
                if (backup == null) { Notify("No original text has been saved yet."); return; }
                Clipboard.SetText(backup);
                Notify("Original restored to clipboard.");
                return;
            }
            string original = Clipboard.GetText();
            if (original.Length == 0) { Notify("Copy the chat text first."); return; }
            if (original.Length > 32768) { Notify("Clipboard text is too long; unchanged."); return; }
            string result = Rewrite(original);
            if (result == original) { Notify("No matches in the local word list."); return; }
            if (Clipboard.GetText() != original) { Notify("Clipboard changed while checking; not overwritten."); return; }
            Clipboard.SetText(result);
            backup = original;
            Notify("Rewritten text copied. Paste to use; Ctrl+Alt+F9 restores the original.");
        } catch (Exception ex) { Notify(ex.Message); }
    }

    void Notify(string message) { tray.ShowBalloonTip(2500, "Heroes chat", message, ToolTipIcon.Info); }

    public void Dispose() {
        if (rewriteRegistered) UnregisterHotKey(Handle, 1);
        if (restoreRegistered) UnregisterHotKey(Handle, 2);
        if (Handle != IntPtr.Zero) DestroyHandle();
        tray.Visible = false;
        if (tray.ContextMenuStrip != null) tray.ContextMenuStrip.Dispose();
        tray.Dispose();
    }
}
'@
$node = (Get-Command node.exe -ErrorAction Stop).Source
$script = Join-Path $PSScriptRoot 'rewrite-chat.cjs'
if ($Check) {
    [ChatHotkeys]::VerifyBridge($node, $script)
    Write-Output 'Hotkey code compiled; UTF-8 rewrite round-trip passed.'
    exit
}
try {
    [ChatHotkeys]::Run($node, $script)
} catch {
    [void][System.Windows.Forms.MessageBox]::Show($_.Exception.GetBaseException().Message, 'Heroes Chat Hotkeys')
    exit 1
}
