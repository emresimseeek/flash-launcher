using System.Diagnostics;
using Flash.Kit.Display;
using Windows.ApplicationModel.DataTransfer;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;

namespace Flash.App.Display;

/// <summary>
/// Pure CsWin32 (<c>PInvoke.*</c>) GDI screen capture driver for the Quick Animated GIF Screen Recorder.
/// Zero hand-written <c>[LibraryImport]</c>/<c>[DllImport]</c>, zero external tools, and guaranteed GDI
/// handle cleanup in <c>finally</c> blocks.
/// </summary>
internal sealed class Win32ScreenRecorderDriver : IScreenRecorderDriver
{
    private const uint BiRgb = 0;

    /// <summary>Last non-Flash foreground window HWND snapshotted before activating the recorder HUD.</summary>
    public nint PreferredTargetHwnd { get; set; }

    /// <summary>Snapshots the current foreground window HWND if it belongs to another process.</summary>
    public unsafe nint CaptureForegroundTargetHwnd()
    {
        var fg = PInvoke.GetForegroundWindow();
        if (fg.Value == null)
        {
            return nint.Zero;
        }
        uint pid = 0;
        _ = PInvoke.GetWindowThreadProcessId(fg, &pid);
        if (pid == 0 || pid == (uint)Environment.ProcessId)
        {
            return nint.Zero;
        }
        return (nint)fg.Value;
    }

    /// <inheritdoc />
    public unsafe GifFrame? CaptureFrame(
        ScreenRecorderRegion region,
        nint excludeHwnd,
        int maxOutputWidth,
        int delayCentiseconds)
    {
        var rect = ResolveCaptureRect(region, excludeHwnd);
        var width = rect.right - rect.left;
        var height = rect.bottom - rect.top;
        if (width <= 0 || height <= 0)
        {
            return null;
        }

        HDC screenDc = default;
        HDC memDc = default;
        HBITMAP bitmap = default;
        HGDIOBJ oldObj = default;

        try
        {
            screenDc = PInvoke.GetDC(default);
            if (screenDc.Value == null)
            {
                return null;
            }

            memDc = PInvoke.CreateCompatibleDC(screenDc);
            if (memDc.Value == null)
            {
                return null;
            }

            bitmap = PInvoke.CreateCompatibleBitmap(screenDc, width, height);
            if (bitmap.Value == null)
            {
                return null;
            }

            oldObj = PInvoke.SelectObject(memDc, new HGDIOBJ(bitmap.Value));
            if (!PInvoke.BitBlt(memDc, 0, 0, width, height, screenDc, rect.left, rect.top, ROP_CODE.SRCCOPY))
            {
                return null;
            }

            var bmi = new BITMAPINFO
            {
                bmiHeader = new BITMAPINFOHEADER
                {
                    biSize = (uint)sizeof(BITMAPINFOHEADER),
                    biWidth = width,
                    biHeight = -height, // Top-down BGRA32
                    biPlanes = 1,
                    biBitCount = 32,
                    biCompression = BiRgb,
                },
            };

            var pixels = new byte[width * height * 4];
            fixed (byte* pPixels = pixels)
            {
                var lines = PInvoke.GetDIBits(
                    memDc,
                    bitmap,
                    0,
                    (uint)height,
                    pPixels,
                    &bmi,
                    DIB_USAGE.DIB_RGB_COLORS);
                if (lines == 0)
                {
                    return null;
                }
            }

            var raw = new GifFrame(width, height, pixels, delayCentiseconds);
            return AnimatedGifEncoder.DownscaleIfNeeded(raw, maxOutputWidth, ScreenRecorderMetrics.MaxOutputHeight);
        }
        catch
        {
            return null;
        }
        finally
        {
            if (memDc.Value != null && oldObj.Value != null)
            {
                _ = PInvoke.SelectObject(memDc, oldObj);
            }
            if (bitmap.Value != null)
            {
                _ = PInvoke.DeleteObject(new HGDIOBJ(bitmap.Value));
            }
            if (memDc.Value != null)
            {
                _ = PInvoke.DeleteDC(memDc);
            }
            if (screenDc.Value != null)
            {
                _ = PInvoke.ReleaseDC(default, screenDc);
            }
        }
    }

    /// <inheritdoc />
    public async Task<bool> WriteGifFileAsync(string outputPath, byte[] gifBytes, CancellationToken ct = default)
    {
        if (string.IsNullOrWhiteSpace(outputPath) || gifBytes.Length == 0)
        {
            return false;
        }
        try
        {
            var dir = Path.GetDirectoryName(outputPath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var temp = string.Concat(outputPath, ".", Guid.NewGuid().ToString("N")[..8], ".tmp");
            await File.WriteAllBytesAsync(temp, gifBytes, ct).ConfigureAwait(false);
            File.Move(temp, outputPath, overwrite: false);
            return true;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool RevealFile(string outputPath)
    {
        if (string.IsNullOrWhiteSpace(outputPath) || !File.Exists(outputPath))
        {
            return false;
        }
        try
        {
            var psi = new ProcessStartInfo("explorer.exe") { UseShellExecute = false };
            psi.ArgumentList.Add("/select," + outputPath);
            _ = Process.Start(psi);
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool CopyPathToClipboard(string outputPath)
    {
        if (string.IsNullOrWhiteSpace(outputPath))
        {
            return false;
        }
        try
        {
            var pkg = new DataPackage();
            pkg.SetText(outputPath);
            Clipboard.SetContent(pkg);
            Clipboard.Flush();
            return true;
        }
        catch
        {
            return false;
        }
    }

    private unsafe RECT ResolveCaptureRect(ScreenRecorderRegion region, nint excludeHwnd)
    {
        var primary = GetPrimaryMonitorRect();
        if (region == ScreenRecorderRegion.ActiveWindow)
        {
            var fg = PInvoke.GetForegroundWindow();
            if (TryGetValidWindowRect(fg, excludeHwnd, out var fgRect))
            {
                return fgRect;
            }
            if (PreferredTargetHwnd != nint.Zero
                && TryGetValidWindowRect(new HWND((void*)PreferredTargetHwnd), excludeHwnd, out var savedRect))
            {
                return savedRect;
            }
            return primary;
        }

        if (region == ScreenRecorderRegion.Center960x540)
        {
            return CenterSubRect(primary, 960, 540);
        }

        if (region == ScreenRecorderRegion.Center640x480)
        {
            return CenterSubRect(primary, 640, 480);
        }

        return primary;
    }

    private static unsafe bool TryGetValidWindowRect(HWND hwnd, nint excludeHwnd, out RECT rect)
    {
        rect = default;
        if (hwnd.Value == null || (nint)hwnd.Value == excludeHwnd || !PInvoke.IsWindow(hwnd) || !PInvoke.IsWindowVisible(hwnd))
        {
            return false;
        }
        uint pid = 0;
        _ = PInvoke.GetWindowThreadProcessId(hwnd, &pid);
        if (pid == 0 || pid == (uint)Environment.ProcessId)
        {
            return false;
        }
        return PInvoke.GetWindowRect(hwnd, out rect)
            && rect.right - rect.left >= 64
            && rect.bottom - rect.top >= 64;
    }

    private static unsafe RECT GetPrimaryMonitorRect()
    {
        var mon = PInvoke.MonitorFromWindow(default, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTOPRIMARY);
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        if (mon.Value != null && PInvoke.GetMonitorInfo(mon, ref info))
        {
            return info.rcMonitor;
        }
        return new RECT(0, 0, 1280, 720);
    }

    private static RECT CenterSubRect(RECT bounds, int w, int h)
    {
        var actualW = Math.Min(w, Math.Max(1, bounds.right - bounds.left));
        var actualH = Math.Min(h, Math.Max(1, bounds.bottom - bounds.top));
        var left = bounds.left + ((bounds.right - bounds.left - actualW) / 2);
        var top = bounds.top + ((bounds.bottom - bounds.top - actualH) / 2);
        return new RECT(left, top, left + actualW, top + actualH);
    }
}
