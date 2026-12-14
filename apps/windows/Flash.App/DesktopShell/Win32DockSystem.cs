using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.App.Platform;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>A top-level window the dock may show, as the enumeration found it (before its app is resolved).</summary>
internal readonly record struct DockRawWindow(nint Handle, uint ProcessId, string Title, bool Minimized, ShellRect Bounds);

/// <summary>
/// The Win32 side of the dock: the app windows a taskbar would list (visible, not cloaked, unowned, not a tool
/// window, titled), their apps, and the few things a dock does to them: bring forward, minimize, ask to close
/// (<c>WM_CLOSE</c>, so an unsaved document still asks), start elevated, and the Recycle Bin. No title, path or
/// name is ever logged.
/// </summary>
internal static unsafe class Win32DockSystem
{
    private static readonly SourceAppResolver _resolver = new();
    private static readonly Dictionary<uint, (string? AppId, string? ExePath)> _processes = [];
    private static readonly Dictionary<nint, string?> _windowIds = [];

    /// <summary>The app windows now, in z-order, Flash's own left out.</summary>
    public static IReadOnlyList<DockRawWindow> Windows()
    {
        var list = new List<DockRawWindow>();
        var handle = GCHandle.Alloc(list);
        try
        {
            _ = PInvoke.EnumWindows(&Collect, GCHandle.ToIntPtr(handle));
        }
        finally
        {
            handle.Free();
        }
        return list;
    }

    /// <summary>The app of each window (cached per process and window, dropped for those gone).</summary>
    public static IReadOnlyList<DockWindow> Resolve(IReadOnlyList<DockRawWindow> windows, Func<string?, string?, string> appName)
    {
        var alive = new HashSet<uint>(windows.Select(w => w.ProcessId));
        foreach (var gone in _processes.Keys.Where(p => !alive.Contains(p)).ToList())
        {
            _ = _processes.Remove(gone);
        }
        var handles = new HashSet<nint>(windows.Select(w => w.Handle));
        foreach (var gone in _windowIds.Keys.Where(h => !handles.Contains(h)).ToList())
        {
            _ = _windowIds.Remove(gone);
        }
        var result = new List<DockWindow>(windows.Count);
        foreach (var w in windows)
        {
            if (!_processes.TryGetValue(w.ProcessId, out var process))
            {
                process = (_resolver.Aumid(w.ProcessId), _resolver.ExePath(w.ProcessId));
                _processes[w.ProcessId] = process;
            }
            if (!_windowIds.TryGetValue(w.Handle, out var own))
            {
                own = WindowAppId.Of(Win32WindowManager.FormatToken(new HWND(w.Handle)));
                _windowIds[w.Handle] = own;
            }
            var appId = own ?? process.AppId;
            result.Add(new DockWindow(w.Handle, w.ProcessId, appId, process.ExePath, appName(appId, process.ExePath), w.Title, w.Minimized));
        }
        return result;
    }

    /// <summary>Brings <paramref name="window"/> forward, restoring it when minimized.</summary>
    public static void Focus(nint window) => _ = Win32WindowManager.FocusWindow(Win32WindowManager.FormatToken(new HWND(window)));

    /// <summary>Minimizes <paramref name="window"/>.</summary>
    public static void Minimize(nint window)
    {
        var hwnd = new HWND(window);
        if (PInvoke.IsWindow(hwnd))
        {
            _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_MINIMIZE);
        }
    }

    /// <summary>Asks <paramref name="window"/> to close, as its close button would.</summary>
    public static void Close(nint window)
    {
        var hwnd = new HWND(window);
        if (PInvoke.IsWindow(hwnd))
        {
            _ = PInvoke.PostMessage(hwnd, PInvoke.WM_CLOSE, default, default);
        }
    }

    /// <summary>The window in front.</summary>
    public static nint Foreground() => PInvoke.GetForegroundWindow();

    /// <summary>The pointer's position in physical pixels, or null.</summary>
    public static (int X, int Y)? Cursor() => PInvoke.GetCursorPos(out var p) ? (p.X, p.Y) : null;

    /// <summary>Opens <paramref name="target"/> (a program, a shortcut, a folder or a shell link), elevated when asked
    /// (the shell then shows the consent prompt); false when it did not start.</summary>
    public static bool Open(string target, bool elevated = false)
    {
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        fixed (char* verb = elevated ? "runas" : "open")
        fixed (char* file = target)
        {
            var info = new SHELLEXECUTEINFOW
            {
                cbSize = (uint)sizeof(SHELLEXECUTEINFOW),
                fMask = PInvoke.SEE_MASK_NOASYNC | PInvoke.SEE_MASK_FLAG_NO_UI,
                lpVerb = verb,
                lpFile = file,
                nShow = (int)SHOW_WINDOW_CMD.SW_SHOWNORMAL,
            };
            var ok = PInvoke.ShellExecuteEx(&info);
            if (!ok)
            {
                AppLog.Info($"dock open not done elevated={elevated} error={Marshal.GetLastPInvokeError()}");
            }
            return ok;
        }
    }

    /// <summary>Whether the Recycle Bin on any drive holds something; null when it cannot be read.</summary>
    public static bool? RecycleBinFull()
    {
        var info = new SHQUERYRBINFO { cbSize = (uint)sizeof(SHQUERYRBINFO) };
        // A failed query says nothing about the bin; the caller keeps what it knew.
        return PInvoke.SHQueryRecycleBin(null, ref info).Succeeded ? info.i64NumItems > 0 : null;
    }

    /// <summary>Empties the Recycle Bin on every drive; the shell asks the user first and shows its progress.</summary>
    public static void EmptyRecycleBin(nint owner)
    {
        var hr = PInvoke.SHEmptyRecycleBin(new HWND(owner), null, 0);
        if (hr.Failed)
        {
            AppLog.Info($"dock recycle bin not emptied hr=0x{hr.Value:X8}");
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static BOOL Collect(HWND hwnd, LPARAM data)
    {
        try
        {
            if (GCHandle.FromIntPtr(data.Value).Target is not List<DockRawWindow> list || !PInvoke.IsWindowVisible(hwnd)
                || !PInvoke.GetWindow(hwnd, GET_WINDOW_CMD.GW_OWNER).IsNull)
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
            uint pid = 0;
            _ = PInvoke.GetWindowThreadProcessId(hwnd, &pid);
            if (pid == (uint)Environment.ProcessId)
            {
                return true;
            }
            var length = PInvoke.GetWindowTextLength(hwnd);
            if (length <= 0)
            {
                return true;
            }
            var buffer = new char[length + 1];
            int copied;
            fixed (char* text = buffer)
            {
                copied = PInvoke.GetWindowText(hwnd, text, buffer.Length);
            }
            if (copied <= 0)
            {
                return true;
            }
            _ = PInvoke.GetWindowRect(hwnd, out var r);
            list.Add(new DockRawWindow(hwnd, pid, new string(buffer, 0, copied), PInvoke.IsIconic(hwnd), ShellRect.FromEdges(r.left, r.top, r.right, r.bottom)));
        }
        catch (Exception)
        {
            // Nothing may cross back into the enumeration; a window not read is left out.
        }
        return true;
    }
}

/// <summary>
/// The Windows taskbar windows: <c>Shell_TrayWnd</c> on the primary monitor and a <c>Shell_SecondaryTrayWnd</c> per
/// other monitor, hidden and shown with <c>ShowWindow</c>, and Explorer's taskbar state read and set with
/// <c>ABM_GETSTATE</c> / <c>ABM_SETSTATE</c> (the second wants <c>cbSize</c> and <c>hWnd</c>, the state in
/// <c>lParam</c>; since Windows 7 the state never reports <c>ABS_ALWAYSONTOP</c>, so only the auto-hide bit is
/// compared). Only <see cref="NativeTaskbarGuard"/> calls this, and the app never builds it in a test launch.
/// </summary>
internal sealed unsafe class Win32TaskbarVisibility : INativeTaskbarVisibility
{
    private const string Primary = "Shell_TrayWnd";

    /// <summary>Whether any taskbar window shows now.</summary>
    public static bool AnyShown()
    {
        foreach (var name in (string[])[Primary, "Shell_SecondaryTrayWnd"])
        {
            var after = HWND.Null;
            while (!(after = PInvoke.FindWindowEx(HWND.Null, after, name, null)).IsNull)
            {
                if (PInvoke.IsWindowVisible(after))
                {
                    return true;
                }
            }
        }
        return false;
    }

    /// <inheritdoc />
    public int Hide() => Each(SHOW_WINDOW_CMD.SW_HIDE).Found;

    /// <inheritdoc />
    public bool Show()
    {
        var (found, visible) = Each(SHOW_WINDOW_CMD.SW_SHOWNA);
        return !PInvoke.FindWindowEx(HWND.Null, HWND.Null, Primary, null).IsNull && found > 0 && visible == found;
    }

    /// <inheritdoc />
    public uint? ReadState()
    {
        if (PInvoke.FindWindowEx(HWND.Null, HWND.Null, Primary, null).IsNull)
        {
            return null;
        }
        var data = new APPBARDATA { cbSize = (uint)sizeof(APPBARDATA) };
        return (uint)PInvoke.SHAppBarMessage(PInvoke.ABM_GETSTATE, &data);
    }

    /// <inheritdoc />
    public bool WriteState(uint state)
    {
        var tray = PInvoke.FindWindowEx(HWND.Null, HWND.Null, Primary, null);
        if (tray.IsNull)
        {
            return false;
        }
        var data = new APPBARDATA { cbSize = (uint)sizeof(APPBARDATA), hWnd = tray, lParam = (LPARAM)(nint)state };
        _ = PInvoke.SHAppBarMessage(PInvoke.ABM_SETSTATE, &data);
        return ReadState() is { } now && (now & TaskbarState.AutoHide) == (state & TaskbarState.AutoHide);
    }

    private static (int Found, int Visible) Each(SHOW_WINDOW_CMD command)
    {
        var count = 0;
        var visible = 0;
        foreach (var name in (string[])[Primary, "Shell_SecondaryTrayWnd"])
        {
            var after = HWND.Null;
            while (true)
            {
                var window = PInvoke.FindWindowEx(HWND.Null, after, name, null);
                if (window.IsNull)
                {
                    break;
                }
                // Showing touches only a taskbar that is hidden, so a way-out run on a normal desktop changes nothing.
                if (command != SHOW_WINDOW_CMD.SW_SHOWNA || !PInvoke.IsWindowVisible(window))
                {
                    _ = PInvoke.ShowWindow(window, command);
                }
                count++;
                visible += PInvoke.IsWindowVisible(window) ? 1 : 0;
                after = window;
            }
        }
        return (count, visible);
    }
}
