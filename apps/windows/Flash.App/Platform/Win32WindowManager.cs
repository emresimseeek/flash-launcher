using System.Globalization;
using System.Runtime.InteropServices;
using Flash.Kit.Actions;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>One visible top-level window discovered via <c>EnumWindows</c>.</summary>
internal readonly record struct OpenWindowEntry(string Token, string Title, uint ProcessId);

/// <summary>
/// Win32 window enumeration, focus switching, and snapping/placement over the monitor work area.
/// </summary>
internal static unsafe class Win32WindowManager
{
    private const uint SwpPlacementFlags = (uint)(SET_WINDOW_POS_FLAGS.SWP_NOZORDER | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE);

    /// <summary>Enumerates visible, non-cloaked, non-tool top-level windows with titles.</summary>
    public static IReadOnlyList<OpenWindowEntry> EnumerateOpenWindows(HWND ownLauncher)
    {
        var results = new List<OpenWindowEntry>();
        var state = GCHandle.Alloc((ownLauncher, results));
        try
        {
            _ = PInvoke.EnumWindows(&CollectWindow, GCHandle.ToIntPtr(state));
        }
        finally
        {
            state.Free();
        }
        return results;
    }

    /// <summary>Brings the window identified by hex HWND <paramref name="token"/> to the foreground.</summary>
    public static string? FocusWindow(string token)
    {
        if (!TryParseToken(token, out var hwnd) || !PInvoke.IsWindow(hwnd))
        {
            return "That window is no longer open";
        }
        if (PInvoke.IsIconic(hwnd))
        {
            _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_RESTORE);
        }
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        return PInvoke.SetForegroundWindow(hwnd) ? null : "Could not switch to that window";
    }

    /// <summary>Applies a built-in window management placement command to <paramref name="target"/>.</summary>
    public static string? PlaceWindow(HWND target, string command) => PlaceWindow(target, command, 0);

    /// <summary>As <see cref="PlaceWindow(HWND, string)"/>, with <paramref name="screenGap"/> logical pixels kept clear of the
    /// screen edges, scaled to the window's DPI.</summary>
    public static string? PlaceWindow(HWND target, string command, int screenGap)
    {
        if (target == HWND.Null || !PInvoke.IsWindow(target))
        {
            return "No active window to move";
        }
        var monitor = PInvoke.MonitorFromWindow(target, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        if (!PInvoke.GetMonitorInfo(monitor, ref info))
        {
            AppLog.Warn("place window monitor info failed");
            return "Could not read display bounds";
        }
        if (!PInvoke.GetWindowRect(target, out var rect))
        {
            return "Could not read window position";
        }
        var work = new WorkRect(
            info.rcWork.left,
            info.rcWork.top,
            info.rcWork.right - info.rcWork.left,
            info.rcWork.bottom - info.rcWork.top);
        var current = new WorkRect(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top);
        var dpi = PInvoke.GetDpiForWindow(target);
        var gap = screenGap <= 0 ? 0 : (int)Math.Round(screenGap * (dpi == 0 ? 1.0 : dpi / 96.0));
        if (WindowPlacement.Compute(command, work, current, gap) is not { } placement)
        {
            AppLog.Info("window command not known");
            return null;
        }
        if (placement.Minimize)
        {
            _ = PInvoke.ShowWindow(target, SHOW_WINDOW_CMD.SW_MINIMIZE);
            return null;
        }
        if (placement.Maximize)
        {
            _ = PInvoke.ShowWindow(target, SHOW_WINDOW_CMD.SW_MAXIMIZE);
            return null;
        }
        if (placement.Restore)
        {
            _ = PInvoke.ShowWindow(target, SHOW_WINDOW_CMD.SW_RESTORE);
        }
        var b = placement.Bounds;
        _ = PInvoke.SetWindowPos(target, HWND.Null, b.Left, b.Top, b.Width, b.Height, (SET_WINDOW_POS_FLAGS)SwpPlacementFlags);
        return null;
    }

    /// <summary>Formats a window handle as an opaque hex token.</summary>
    public static string FormatToken(HWND hwnd) => ((ulong)(nint)hwnd).ToString("x", CultureInfo.InvariantCulture);

    /// <summary>Parses a hex window token back into an HWND.</summary>
    public static bool TryParseToken(string token, out HWND hwnd)
    {
        if (ulong.TryParse(token, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var raw) && raw != 0)
        {
            hwnd = new HWND((nint)raw);
            return true;
        }
        hwnd = HWND.Null;
        return false;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static BOOL CollectWindow(HWND hwnd, LPARAM lParam)
    {
        var handle = GCHandle.FromIntPtr(lParam.Value);
        if (handle.Target is not ValueTuple<HWND, List<OpenWindowEntry>> state)
        {
            return false;
        }
        if (hwnd == state.Item1 || !PInvoke.IsWindowVisible(hwnd))
        {
            return true;
        }
        var exStyle = (uint)PInvoke.GetWindowLong(hwnd, WINDOW_LONG_PTR_INDEX.GWL_EXSTYLE);
        if ((exStyle & (uint)WINDOW_EX_STYLE.WS_EX_TOOLWINDOW) != 0)
        {
            return true;
        }
        int cloaked = 0;
        if (PInvoke.DwmGetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE.DWMWA_CLOAKED, &cloaked, sizeof(int)).Succeeded && cloaked != 0)
        {
            return true;
        }
        var len = PInvoke.GetWindowTextLength(hwnd);
        if (len <= 0)
        {
            return true;
        }
        var buffer = new char[len + 1];
        fixed (char* ptr = buffer)
        {
            var copied = PInvoke.GetWindowText(hwnd, ptr, buffer.Length);
            if (copied <= 0)
            {
                return true;
            }
            var title = new string(ptr, 0, copied);
            uint pid = 0;
            _ = PInvoke.GetWindowThreadProcessId(hwnd, &pid);
            state.Item2.Add(new OpenWindowEntry(FormatToken(hwnd), title, pid));
        }
        return true;
    }
}
