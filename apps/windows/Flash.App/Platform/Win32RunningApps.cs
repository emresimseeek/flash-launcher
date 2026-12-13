using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Windowing;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Accessibility;
using Windows.Win32.UI.HiDpi;

namespace Flash.App.Platform;

/// <summary>
/// The apps behind the visible top-level windows, named as the clipboard names them (AUMID, else the
/// lower-case exe name), for Auto-Quit, per-app paste keys and saved layouts. A close is a WM_CLOSE posted to
/// each of the app's windows, so an unsaved document still asks; no process is ever killed.
/// </summary>
internal sealed unsafe partial class Win32RunningApps : IRunningAppsSource, IDisposable
{
    private static Action<string?>? _onForeground;
    private static Win32RunningApps? _watching;

    private readonly SourceAppResolver _resolver = new();
    private HWINEVENTHOOK _foregroundHook;

    /// <summary>The app id of <paramref name="process"/>, or null.</summary>
    public string? AppIdOf(uint process) =>
        process == 0 ? null : _resolver.Aumid(process) ?? _resolver.ExeName(process)?.ToLowerInvariant();

    /// <summary>The executable path of <paramref name="process"/>, or null (Focus opens it again from there).</summary>
    public string? ExePathOf(uint process) => process == 0 ? null : _resolver.ExePath(process);

    /// <summary>The process of the window in front, or 0.</summary>
    public uint FrontmostProcess()
    {
        var front = PInvoke.GetForegroundWindow();
        return front.IsNull ? 0 : ProcessOf(front);
    }

    /// <summary>The app id of the window in front, or null.</summary>
    public string? FrontmostAppId()
    {
        var front = PInvoke.GetForegroundWindow();
        return front.IsNull ? null : AppIdOf(ProcessOf(front));
    }

    /// <summary>The app id of the process that owns <paramref name="window"/>, or null.</summary>
    public string? AppIdOfWindow(nint window) => window == 0 ? null : AppIdOf(ProcessOf(new HWND(window)));

    /// <inheritdoc />
    public IReadOnlyList<IdleAppCandidate> RunningApps()
    {
        var seen = new Dictionary<string, IdleAppCandidate>(StringComparer.OrdinalIgnoreCase);
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(HWND.Null))
        {
            if (AppIdOf(window.ProcessId) is { } id && !seen.ContainsKey(id))
            {
                seen[id] = new IdleAppCandidate(id, window.ProcessId);
            }
        }
        return seen.Values.ToList();
    }

    /// <inheritdoc />
    public bool RequestClose(IdleAppCandidate app)
    {
        var posted = false;
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(HWND.Null))
        {
            if (Win32WindowManager.TryParseToken(window.Token, out var hwnd)
                && string.Equals(AppIdOf(window.ProcessId), app.AppId, StringComparison.OrdinalIgnoreCase))
            {
                posted |= PInvoke.PostMessage(hwnd, PInvoke.WM_CLOSE, default, default);
            }
        }
        return posted;
    }

    /// <summary>The visible windows and the displays, for a saved layout; Flash's own windows are left out by the caller.</summary>
    public (IReadOnlyList<WindowScreen> Screens, IReadOnlyList<CapturedWindow> Windows) CaptureLayout()
    {
        var screens = Screens();
        var windows = new List<CapturedWindow>();
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(HWND.Null))
        {
            if (!Win32WindowManager.TryParseToken(window.Token, out var hwnd) || !PInvoke.GetWindowRect(hwnd, out var rect)
                || AppIdOf(window.ProcessId) is not { } id)
            {
                continue;
            }
            windows.Add(new CapturedWindow(id, new WindowRect(rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top), PInvoke.IsIconic(hwnd)));
        }
        return (screens, windows);
    }

    /// <summary>The displays in enumeration order with their work areas and scale, as a saved layout records them.</summary>
    public static IReadOnlyList<WindowScreen> Screens()
    {
        var screens = new List<WindowScreen>();
        var handle = GCHandle.Alloc(screens);
        try
        {
            _ = PInvoke.EnumDisplayMonitors(HDC.Null, null, &OnMonitor, GCHandle.ToIntPtr(handle));
        }
        finally
        {
            handle.Free();
        }
        return screens;
    }

    /// <summary>Calls <paramref name="activated"/> on the UI thread each time another app comes to the front; one
    /// watcher at a time, and none until asked (Auto-Quit off costs nothing).</summary>
    public bool WatchForeground(Action<string?> activated)
    {
        if (!_foregroundHook.IsNull)
        {
            _onForeground = activated;
            return true;
        }
        _onForeground = activated;
        _watching = this;
        _foregroundHook = PInvoke.SetWinEventHook(
            PInvoke.EVENT_SYSTEM_FOREGROUND, PInvoke.EVENT_SYSTEM_FOREGROUND, HMODULE.Null, &OnForegroundEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        return !_foregroundHook.IsNull;
    }

    /// <summary>Stops the foreground watcher.</summary>
    public void StopWatching()
    {
        if (!_foregroundHook.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_foregroundHook);
            _foregroundHook = default;
        }
        _onForeground = null;
        _watching = null;
    }

    public void Dispose() => StopWatching();

    private static uint ProcessOf(HWND window)
    {
        uint process = 0;
        _ = PInvoke.GetWindowThreadProcessId(window, &process);
        return process;
    }

    // Out-of-context events arrive on the thread that set the hook, the UI thread, through its message loop.
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnForegroundEvent(HWINEVENTHOOK hook, uint eventId, HWND hwnd, int objectId, int childId, uint threadId, uint timeMs)
    {
        try
        {
            if (_watching is { } self && _onForeground is { } activated && !hwnd.IsNull)
            {
                activated(self.AppIdOf(ProcessOf(hwnd)));
            }
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call; the next tick still sees the front app.
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static BOOL OnMonitor(HMONITOR monitor, HDC dc, RECT* bounds, LPARAM state)
    {
        try
        {
            if (GCHandle.FromIntPtr(state.Value).Target is not List<WindowScreen> screens)
            {
                return false;
            }
            var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
            if (!PInvoke.GetMonitorInfo(monitor, ref info))
            {
                return true;
            }
            var scale = PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0
                ? dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI
                : 1.0;
            screens.Add(new WindowScreen(Rect(info.rcMonitor), Rect(info.rcWork), scale));
            return true;
        }
        catch (Exception)
        {
            return false;
        }
    }

    private static WindowRect Rect(RECT r) => new(r.left, r.top, r.right - r.left, r.bottom - r.top);
}
