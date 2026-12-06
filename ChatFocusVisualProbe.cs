using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

// Diagnostic only: compare pixels in memory; no screenshot output or OCR.
public sealed class ChatFocusVisualProbe
{
    const int Width = 160, Height = 100, Tile = 10;
    const int LeftPercent = 0, TopPercent = 55, RightPercent = 65;
    readonly int[] phaseSamples = new int[5];
    readonly PixelRange closed = new PixelRange(), open = new PixelRange();
    Rectangle? region;
    bool sawImage;

    sealed class PixelRange
    {
        public readonly byte[] Min = new byte[Width * Height * 3];
        public readonly byte[] Max = new byte[Width * Height * 3];
        public PixelRange() { for (int i = 0; i < Min.Length; ++i) Min[i] = 255; }
        public void Add(int[] pixels)
        {
            for (int i = 0; i < pixels.Length; ++i) {
                for (int channel = 0; channel < 3; ++channel) {
                    int j = 3 * i + channel;
                    byte value = (byte)(pixels[i] >> (8 * channel));
                    if (value < Min[j]) Min[j] = value;
                    if (value > Max[j]) Max[j] = value;
                }
            }
        }
    }

    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct PointNative { public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref PointNative point);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);

    static bool IsTarget(IntPtr window, uint thread, uint process)
    {
        uint current;
        return window != IntPtr.Zero && GetForegroundWindow() == window &&
               GetWindowThreadProcessId(window, out current) == thread && current == process;
    }

    public void Sample(IntPtr window, uint thread, uint process, int phase)
    {
        if (phase < 0 || phase >= phaseSamples.Length) throw new ArgumentOutOfRangeException("phase");
        IntPtr previousDpi = IntPtr.Zero;
        try {
            try { previousDpi = SetThreadDpiAwarenessContext(new IntPtr(-4)); }
            catch (EntryPointNotFoundException) { }
            if (!IsTarget(window, thread, process)) throw new InvalidOperationException("Game left foreground before image sampling.");
            Rect rect;
            var origin = new PointNative();
            if (!GetClientRect(window, out rect) || !ClientToScreen(window, ref origin))
                throw new InvalidOperationException("Game client rectangle not available.");
            int left = rect.Right * LeftPercent / 100, top = rect.Bottom * TopPercent / 100;
            var roi = new Rectangle(origin.X + left, origin.Y + top, rect.Right * RightPercent / 100 - left, rect.Bottom - top);
            var desktop = new Rectangle(GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79));
            if (roi.Width < Width || roi.Height < Height || !desktop.Contains(roi))
                throw new InvalidOperationException("Game sampling region is too small or outside the visible desktop.");
            if (region.HasValue && roi != region.Value)
                throw new InvalidOperationException("The game moved or resized during the visual test.");
            region = roi;
            using (var image = new Bitmap(roi.Width, roi.Height, PixelFormat.Format32bppArgb))
            using (var reduced = new Bitmap(Width, Height, PixelFormat.Format32bppArgb)) {
                using (var screen = Graphics.FromImage(image))
                    screen.CopyFromScreen(roi.Location, Point.Empty, roi.Size, CopyPixelOperation.SourceCopy);
                if (!IsTarget(window, thread, process)) throw new InvalidOperationException("Game left foreground during image sampling.");
                using (var scaling = Graphics.FromImage(reduced)) {
                    scaling.InterpolationMode = InterpolationMode.Bilinear;
                    scaling.CompositingMode = CompositingMode.SourceCopy;
                    scaling.DrawImage(image, new Rectangle(0, 0, Width, Height), 0, 0, image.Width, image.Height, GraphicsUnit.Pixel);
                }
                var pixels = new int[Width * Height];
                var data = reduced.LockBits(new Rectangle(0, 0, Width, Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try {
                    for (int y = 0; y < Height; ++y) Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), pixels, y * Width, Width);
                } finally { reduced.UnlockBits(data); }
                if (!sawImage) sawImage = Array.Exists(pixels, c => (c & 0x00FFFFFF) != 0);
                ((phase & 1) == 0 ? closed : open).Add(pixels);
                ++phaseSamples[phase];
            }
        } finally {
            if (previousDpi != IntPtr.Zero) SetThreadDpiAwarenessContext(previousDpi);
        }
    }

    static bool StableChange(int aMin, int aMax, int bMin, int bMax)
    {
        return aMax - aMin <= 24 && bMax - bMin <= 24 &&
               (bMin - aMax >= 18 || aMin - bMax >= 18);
    }

    public string[] Summary()
    {
        var lines = new List<string> { "[visual candidates: 2 open / 3 closed phases]",
            "  client region: left 65%, bottom 45%; samples per phase: " + string.Join(",", phaseSamples) };
        if (!sawImage || Array.Exists(phaseSamples, n => n < 3)) {
            lines.Add("  Insufficient valid image samples. If full-screen, retry in borderless/windowed mode.");
            return lines.ToArray();
        }
        var tiles = new List<Tuple<int, int, int>>();
        for (int y = 0; y < Height; y += Tile) {
            for (int x = 0; x < Width; x += Tile) {
                int hits = 0;
                for (int j = y; j < y + Tile; ++j) for (int i = x; i < x + Tile; ++i) {
                    int offset = 3 * (j * Width + i);
                    for (int c = offset; c < offset + 3; ++c) {
                        if (!StableChange(closed.Min[c], closed.Max[c], open.Min[c], open.Max[c])) continue;
                        ++hits;
                        break;
                    }
                }
                if (hits >= 12) tiles.Add(Tuple.Create(hits, x, y));
            }
        }
        tiles.Sort((a, b) => b.Item1.CompareTo(a.Item1));
        lines.Add("  Matching tiles: " + tiles.Count);
        for (int i = 0; i < Math.Min(6, tiles.Count); ++i) {
            var tile = tiles[i];
            double x = LeftPercent + (RightPercent - LeftPercent) * (tile.Item2 + Tile / 2.0) / Width;
            double y = TopPercent + (100 - TopPercent) * (tile.Item3 + Tile / 2.0) / Height;
            lines.Add(string.Format(System.Globalization.CultureInfo.InvariantCulture,
                "  tile center: x={0:F1}% y={1:F1}% of client; stable changed pixels={2}%", x, y, tile.Item1));
        }
        return lines.ToArray();
    }

    public static bool Check() {
        return StableChange(50, 55, 80, 90) && StableChange(80, 90, 50, 55) &&
               !StableChange(50, 86, 100, 110) && !StableChange(50, 55, 54, 63);
    }
}
