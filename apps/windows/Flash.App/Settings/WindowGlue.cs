using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.HiDpi;

namespace Flash.App.Settings;

/// <summary>
/// What the settings, What's New and welcome windows share: Mica, the content extended into the title
/// bar, the package icon, the theme from the appearance setting, and a size in epx times the scale of
/// the monitor under the cursor, centred there.
/// </summary>
internal static class WindowGlue
{
    /// <summary>Applies the glue; <paramref name="titleBar"/> is the element that drags the window.</summary>
    public static OverlappedPresenter Apply(Window window, UIElement titleBar, double width, double height, bool resizable)
    {
        window.SystemBackdrop = new MicaBackdrop();
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(titleBar);
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));
        var presenter = OverlappedPresenter.Create();
        presenter.IsResizable = resizable;
        presenter.IsMaximizable = resizable;
        presenter.IsMinimizable = true;
        window.AppWindow.SetPresenter(presenter);
        var (area, scale) = CursorMonitor();
        var w = (int)Math.Round(width * scale);
        var h = (int)Math.Round(height * scale);
        if (resizable)
        {
            presenter.PreferredMinimumWidth = (int)Math.Round(SettingsLayout.MinWidth * scale);
            presenter.PreferredMinimumHeight = (int)Math.Round(SettingsLayout.MinHeight * scale);
        }
        // The tokens size the client area, as the Mac's content size does; the window's frame (its
        // invisible resize borders) comes on top. ResizeClient would also add a caption, which the
        // content here draws itself, so the frame is measured: sized once, then grown by what the
        // client lacks, and centred by the whole size.
        window.AppWindow.Resize(new SizeInt32(w, h));
        var client = window.AppWindow.ClientSize;
        window.AppWindow.Resize(new SizeInt32(w + (w - client.Width), h + (h - client.Height)));
        var size = window.AppWindow.Size;
        window.AppWindow.Move(new PointInt32(area.X + ((area.Width - size.Width) / 2), area.Y + ((area.Height - size.Height) / 2)));
        return presenter;
    }

    /// <summary>Locks the window root to Space Black; Windows High Contrast still overrides via its
    /// ThemeDictionary when active.</summary>
    public static void ApplyAppearance(FrameworkElement root, string? appearance)
    {
        _ = appearance;
        root.RequestedTheme = ElementTheme.Dark;
    }

    /// <summary>The work area and scale of the monitor under the cursor.</summary>
    public static (RectInt32 Area, double Scale) CursorMonitor()
    {
        _ = PInvoke.GetCursorPos(out var cursor);
        return MonitorAt(cursor.X, cursor.Y);
    }

    /// <summary>The work area and scale of the monitor at screen point <paramref name="x"/>, <paramref name="y"/>.</summary>
    public static unsafe (RectInt32 Area, double Scale) MonitorAt(int x, int y)
    {
        var area = DisplayArea.GetFromPoint(new PointInt32(x, y), DisplayAreaFallback.Nearest).WorkArea;
        var at = new RECT { left = x, top = y, right = x + 1, bottom = y + 1 };
        var monitor = PInvoke.MonitorFromRect(&at, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var scale = PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0
            ? dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI
            : 1;
        return (area, scale);
    }

    /// <summary>How long a window opened from the tray or a key may take to become the foreground on its own.</summary>
    public static readonly TimeSpan ForegroundLimit = TimeSpan.FromMilliseconds(500);

    /// <summary>Brings the window forward and reports whether it is the foreground within the limit.</summary>
    public static bool Activate(Window window)
    {
        window.Activate();
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        return PInvoke.GetForegroundWindow() == hwnd || PInvoke.SetForegroundWindow(hwnd);
    }
}
