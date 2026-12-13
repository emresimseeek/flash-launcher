using Flash.Core;
using Flash.Kit.Windowing;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// The Win32 side of a saved-layout restore. Windows and displays are found exactly as the capture found them
/// (<see cref="Win32WindowManager.EnumerateOpenWindows"/>, <see cref="Win32RunningApps.Screens"/>), so an entry
/// saved from one window names the same app id and display slot when it is restored. Runs off the UI thread:
/// a move is a message to another app's window, and a busy app must not freeze Flash.
/// </summary>
internal sealed unsafe class Win32LayoutWindowDriver(Win32RunningApps apps) : ILayoutWindowDriver
{
    private const SET_WINDOW_POS_FLAGS MoveFlags = SET_WINDOW_POS_FLAGS.SWP_NOZORDER | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE;

    /// <inheritdoc />
    public IReadOnlyList<WindowScreen> Screens() => Win32RunningApps.Screens();

    /// <inheritdoc />
    public IReadOnlyList<LayoutWindow> Windows()
    {
        var found = new List<LayoutWindow>();
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(HWND.Null))
        {
            if (!Win32WindowManager.TryParseToken(window.Token, out var hwnd) || apps.AppIdOf(window.ProcessId) is not { } id)
            {
                continue;
            }
            var minimized = PInvoke.IsIconic(hwnd);
            if (FrameOf(hwnd, minimized) is { } frame)
            {
                found.Add(new LayoutWindow(hwnd, id, frame, minimized));
            }
        }
        return found;
    }

    /// <inheritdoc />
    public WindowRect? Move(nint handle, WindowRect frame)
    {
        var hwnd = new HWND(handle);
        // A hung window would block the move until it answers; it is left where it is.
        if (!PInvoke.IsWindow(hwnd) || PInvoke.IsHungAppWindow(hwnd))
        {
            return null;
        }
        if (PInvoke.IsIconic(hwnd))
        {
            _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_SHOWNOACTIVATE);
        }
        if (PInvoke.IsZoomed(hwnd))
        {
            _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_RESTORE);
        }
        int x = (int)Math.Round(frame.X), y = (int)Math.Round(frame.Y);
        int w = (int)Math.Round(frame.Width), h = (int)Math.Round(frame.Height);
        if (!PInvoke.SetWindowPos(hwnd, HWND.Null, x, y, w, h, MoveFlags))
        {
            return null;
        }
        // A move onto a display with another scale makes the window rescale itself on WM_DPICHANGED, which
        // changes its size again; the second move sets the size at the new scale. PowerToys FancyZones does
        // the same (FancyZonesWindowUtils::SizeWindowToRect, "Do it again ... set correct scaling", issue #365).
        _ = PInvoke.SetWindowPos(hwnd, HWND.Null, x, y, w, h, MoveFlags);
        return PInvoke.GetWindowRect(hwnd, out var r) ? new WindowRect(r.left, r.top, r.right - r.left, r.bottom - r.top) : null;
    }

    /// <inheritdoc />
    public bool Minimize(nint handle)
    {
        var hwnd = new HWND(handle);
        if (!PInvoke.IsWindow(hwnd) || PInvoke.IsHungAppWindow(hwnd))
        {
            return false;
        }
        // ShowWindow answers whether the window was visible before, not whether it worked.
        _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_SHOWMINNOACTIVE);
        return PInvoke.IsIconic(hwnd);
    }

    // A minimized window's rectangle is the off-screen icon spot, so the frame it restores to stands in for it.
    private static WindowRect? FrameOf(HWND hwnd, bool minimized)
    {
        if (minimized)
        {
            var placement = new WINDOWPLACEMENT { length = (uint)sizeof(WINDOWPLACEMENT) };
            if (!PInvoke.GetWindowPlacement(hwnd, ref placement))
            {
                return null;
            }
            var n = placement.rcNormalPosition;
            return n.right > n.left && n.bottom > n.top ? new WindowRect(n.left, n.top, n.right - n.left, n.bottom - n.top) : null;
        }
        return PInvoke.GetWindowRect(hwnd, out var r) && r.right > r.left && r.bottom > r.top
            ? new WindowRect(r.left, r.top, r.right - r.left, r.bottom - r.top)
            : null;
    }
}
