using Flash.App.DesktopShell;
using Flash.App.Settings;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Microsoft.UI.Windowing;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;

namespace Flash.App.QuickCapture;

/// <summary>
/// Freezes a monitor with a GDI copy of the screen. GDI needs no capability, draws no capture border and no
/// consent prompt, which Windows.Graphics.Capture would; the process is per-monitor DPI aware, so the copy is
/// in physical pixels at the monitor's own resolution.
/// </summary>
internal static class Win32ScreenFreezer
{
    private const uint BiRgb = 0;
    private const ushort BitsPerPixel = 32;

    // A popup menu's window class, and the window a menu leaves behind while it fades out.
    private static readonly string[] _menuClasses = ["#32768", "SysFader"];

    /// <summary>The monitor under the pointer: its whole bounds and work area in physical pixels, and its scale.</summary>
    public static QuickCaptureScreen CursorScreen()
    {
        var (display, scale) = WindowGlue.CursorDisplay();
        return ScreenOf(display, scale);
    }

    /// <summary>Every monitor but <paramref name="except"/>, each with its own scale and work area, for the
    /// overlays that follow the first one. Read with the Win32 enumeration: the projected DisplayArea list does
    /// not cast under NativeAOT.</summary>
    public static IReadOnlyList<QuickCaptureScreen> OtherScreens(QuickCaptureScreen except)
    {
        var screens = new List<QuickCaptureScreen>();
        foreach (var monitor in Win32Monitors.All())
        {
            var bounds = new PixelRect(monitor.Bounds.X, monitor.Bounds.Y, monitor.Bounds.Width, monitor.Bounds.Height);
            if (bounds == except.Bounds || bounds.IsEmpty)
            {
                continue;
            }
            screens.Add(new QuickCaptureScreen(bounds, monitor.Scale)
            {
                WorkArea = new PixelRect(monitor.Work.X, monitor.Work.Y, monitor.Work.Width, monitor.Work.Height),
            });
        }
        return screens;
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

    /// <summary>
    /// The pixels of <paramref name="screen"/>, top-down BGRA with opaque alpha, or null when the screen could
    /// not be read (a secure desktop, a lost session). The copy lands in a DIB section, whose bits are read in
    /// place: no second pass through GetDIBits, which is most of a frame on a large monitor.
    /// </summary>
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
            if (memDc.IsNull)
            {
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
            void* bits = null;
            bitmap = PInvoke.CreateDIBSection(memDc, &info, DIB_USAGE.DIB_RGB_COLORS, &bits, HANDLE.Null, 0);
            if (bitmap.IsNull || bits is null)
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
            // GDI may still be writing the bits when BitBlt returns; they are read directly next.
            _ = PInvoke.GdiFlush();
            var length = bounds.Width * bounds.Height * CaptureImage.BytesPerPixel;
            // Every byte is overwritten by the copy below, so the array is not zeroed first.
            var pixels = GC.AllocateUninitializedArray<byte>(length);
            new ReadOnlySpan<byte>(bits, length).CopyTo(pixels);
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

    private static QuickCaptureScreen ScreenOf(DisplayArea display, double scale)
    {
        var bounds = display.OuterBounds;
        var work = display.WorkArea;
        return new QuickCaptureScreen(new PixelRect(bounds.X, bounds.Y, bounds.Width, bounds.Height), scale)
        {
            WorkArea = new PixelRect(work.X, work.Y, work.Width, work.Height),
        };
    }
}
