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
    /// <summary>A window's opening size and smallest size in epx, and whether the user may resize it.</summary>
    internal readonly record struct WindowSizing(double Width, double Height, bool IsResizable, double MinWidth, double MinHeight);

    /// <summary>Applies the glue; <paramref name="titleBar"/> is the element that drags the window. A resizable
    /// window gets the settings window's smallest size.</summary>
    public static OverlappedPresenter Apply(Window window, UIElement titleBar, double width, double height, bool resizable) =>
        Apply(window, titleBar, new WindowSizing(width, height, resizable, SettingsLayout.MinWidth, SettingsLayout.MinHeight));

    /// <summary>Applies the glue with the window's own size and, when it is resizable, its own smallest size.</summary>
    public static OverlappedPresenter Apply(Window window, UIElement titleBar, WindowSizing sizing)
    {
        var (width, height, resizable) = (sizing.Width, sizing.Height, sizing.IsResizable);
        window.SystemBackdrop = new MicaBackdrop();
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(titleBar);
        ApplyCaption(window);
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
            presenter.PreferredMinimumWidth = (int)Math.Round(sizing.MinWidth * scale);
            presenter.PreferredMinimumHeight = (int)Math.Round(sizing.MinHeight * scale);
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

    /// <summary>Gives the window root the active theme's polarity: light for Warm Cream, Warm Paper and System in
    /// light mode, dark for every other theme. The theme decides, not <paramref name="appearance"/>; Windows High
    /// Contrast still overrides it.</summary>
    public static void ApplyAppearance(FrameworkElement root, string? appearance)
    {
        _ = appearance;
        root.RequestedTheme = Look.ThemeApplier.ElementTheme;
    }

    /// <summary>Gives the caption buttons drawn over extended content the active theme's polarity: they follow the
    /// app's mode otherwise, which left white glyphs on a light theme's window.</summary>
    public static void ApplyCaption(Window window) =>
        window.AppWindow.TitleBar.PreferredTheme = Flash.Kit.Look.ActiveTheme.Current.IsDark ? TitleBarTheme.Dark : TitleBarTheme.Light;

    /// <summary>The work area and scale of the monitor under the cursor.</summary>
    public static (RectInt32 Area, double Scale) CursorMonitor()
    {
        _ = PInvoke.GetCursorPos(out var cursor);
        return MonitorAt(cursor.X, cursor.Y);
    }

    /// <summary>The work area and scale of the monitor at screen point <paramref name="x"/>, <paramref name="y"/>.</summary>
    public static (RectInt32 Area, double Scale) MonitorAt(int x, int y)
    {
        var (display, scale) = DisplayAt(x, y);
        return (display.WorkArea, scale);
    }

    /// <summary>The monitor under the cursor and its scale.</summary>
    public static (DisplayArea Display, double Scale) CursorDisplay()
    {
        _ = PInvoke.GetCursorPos(out var cursor);
        return DisplayAt(cursor.X, cursor.Y);
    }

    private static unsafe (DisplayArea Display, double Scale) DisplayAt(int x, int y)
    {
        var display = DisplayArea.GetFromPoint(new PointInt32(x, y), DisplayAreaFallback.Nearest);
        var at = new RECT { left = x, top = y, right = x + 1, bottom = y + 1 };
        var monitor = PInvoke.MonitorFromRect(&at, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var scale = PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0
            ? dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI
            : 1;
        return (display, scale);
    }

    /// <summary>How long a window opened from the tray or a key may take to become the foreground on its own.</summary>
    public static readonly TimeSpan ForegroundLimit = TimeSpan.FromMilliseconds(500);

    /// <summary>Whether <paramref name="window"/> is the foreground window.</summary>
    public static bool IsForeground(Window window) =>
        PInvoke.GetForegroundWindow() == new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));

    /// <summary>Brings the window forward and reports whether it is the foreground within the limit.</summary>
    public static bool Activate(Window window)
    {
        window.Activate();
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        return PInvoke.GetForegroundWindow() == hwnd || PInvoke.SetForegroundWindow(hwnd);
    }
}
