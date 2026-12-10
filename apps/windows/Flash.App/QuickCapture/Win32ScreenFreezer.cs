using Flash.App.Settings;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;

namespace Flash.App.QuickCapture;

/// <summary>
/// Freezes the monitor under the pointer with a GDI copy of the screen. GDI needs no capability, draws no
/// capture border and no consent prompt, which Windows.Graphics.Capture would; the process is per-monitor
/// DPI aware, so the copy is in physical pixels at the monitor's own resolution.
/// </summary>
internal static class Win32ScreenFreezer
{
    private const uint BiRgb = 0;
    private const ushort BitsPerPixel = 32;

    // A popup menu's window class, and the window a menu leaves behind while it fades out.
    private static readonly string[] _menuClasses = ["#32768", "SysFader"];

    /// <summary>The monitor under the pointer: its whole bounds in physical pixels and its scale.</summary>
    public static QuickCaptureScreen CursorScreen()
    {
        var (display, scale) = WindowGlue.CursorDisplay();
        var bounds = display.OuterBounds;
        return new QuickCaptureScreen(new PixelRect(bounds.X, bounds.Y, bounds.Width, bounds.Height), scale);
    }

    /// <summary>Whether a menu, or the fade of one closing, is still on screen.</summary>
    public static bool IsMenuOnScreen()
    {
        foreach (var name in _menuClasses)
        {
            HWND window = default;
            while (!(window = PInvoke.FindWindowEx(default, window, name, null)).IsNull)
            {
                if (PInvoke.IsWindowVisible(window))
                {
                    return true;
                }
            }
        }
        return false;
    }

    /// <summary>The pixels of <paramref name="screen"/>, top-down BGRA with opaque alpha, or null when the screen could not be read (a secure desktop, a lost session).</summary>
    public static unsafe QuickCaptureFrame? Freeze(QuickCaptureScreen screen)
    {
        var bounds = screen.Bounds;
        if (bounds.IsEmpty)
        {
            return null;
        }
        HDC screenDc = default;
        HDC memDc = default;
        HBITMAP bitmap = default;
        HGDIOBJ previous = default;
        try
        {
            screenDc = PInvoke.GetDC(default);
            if (screenDc.IsNull)
            {
                return null;
            }
            memDc = PInvoke.CreateCompatibleDC(screenDc);
            bitmap = memDc.IsNull ? default : PInvoke.CreateCompatibleBitmap(screenDc, bounds.Width, bounds.Height);
            if (bitmap.IsNull)
            {
                return null;
            }
            previous = PInvoke.SelectObject(memDc, new HGDIOBJ(bitmap.Value));
            // CAPTUREBLT takes layered windows too, so other apps' overlays are in the frozen frame as seen.
            if (!PInvoke.BitBlt(memDc, 0, 0, bounds.Width, bounds.Height, screenDc, bounds.X, bounds.Y, ROP_CODE.SRCCOPY | ROP_CODE.CAPTUREBLT))
            {
                AppLog.Warn("quick_capture action=freeze_blt_failed");
                return null;
            }
            var info = new BITMAPINFO
            {
                bmiHeader = new BITMAPINFOHEADER
                {
                    biSize = (uint)sizeof(BITMAPINFOHEADER),
                    biWidth = bounds.Width,
                    // A negative height asks for top-down rows, the order the image uses.
                    biHeight = -bounds.Height,
                    biPlanes = 1,
                    biBitCount = BitsPerPixel,
                    biCompression = BiRgb,
                },
            };
            var pixels = new byte[bounds.Width * bounds.Height * CaptureImage.BytesPerPixel];
            fixed (byte* p = pixels)
            {
                // The bitmap is deselected first: GetDIBits must not read a bitmap selected into a DC.
                _ = PInvoke.SelectObject(memDc, previous);
                previous = default;
                // A partial copy would leave black rows that read as part of the screen.
                if (PInvoke.GetDIBits(memDc, bitmap, 0, (uint)bounds.Height, p, &info, DIB_USAGE.DIB_RGB_COLORS) != bounds.Height)
                {
                    AppLog.Warn("quick_capture action=freeze_rows_short");
                    return null;
                }
            }
            var image = new CaptureImage(bounds.Width, bounds.Height, pixels);
            QuickCapturePixels.MakeOpaque(image);
            return new QuickCaptureFrame(screen, image);
        }
        finally
        {
            if (!previous.IsNull)
            {
                _ = PInvoke.SelectObject(memDc, previous);
            }
            if (!bitmap.IsNull)
            {
                _ = PInvoke.DeleteObject(new HGDIOBJ(bitmap.Value));
            }
            if (!memDc.IsNull)
            {
                _ = PInvoke.DeleteDC(memDc);
            }
            if (!screenDc.IsNull)
            {
                _ = PInvoke.ReleaseDC(default, screenDc);
            }
        }
    }
}
