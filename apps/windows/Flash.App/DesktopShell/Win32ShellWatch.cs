using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.DesktopShell;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Accessibility;
using Windows.Win32.UI.HiDpi;

namespace Flash.App.DesktopShell;

/// <summary>A monitor as the shell surfaces place themselves on it.</summary>
/// <param name="Bounds">The whole monitor in physical pixels.</param>
/// <param name="Scale">Its effective scale (1 at 96 DPI).</param>
/// <param name="IsPrimary">Whether it is the primary monitor.</param>
/// <param name="Work">Its work area (the monitor less the taskbar and any reserved strips).</param>
internal readonly record struct ShellMonitor(ShellRect Bounds, double Scale, bool IsPrimary, ShellRect Work = default);

/// <summary>The attached monitors, read with the Win32 enumeration (the projected DisplayArea list does not cast
/// under NativeAOT, as the launcher found).</summary>
internal static unsafe class Win32Monitors
{
    /// <summary>Every attached monitor, the primary one first.</summary>
    public static IReadOnlyList<ShellMonitor> All()
    {
        var list = new List<ShellMonitor>();
        var handle = GCHandle.Alloc(list);
        try
        {
            _ = PInvoke.EnumDisplayMonitors(HDC.Null, null, &OnMonitor, (LPARAM)GCHandle.ToIntPtr(handle));
        }
        finally
        {
            handle.Free();
        }
        return list.OrderByDescending(m => m.IsPrimary).ToList();
    }

    /// <summary>The primary monitor, or null when none could be read.</summary>
    public static ShellMonitor? Primary() => All() is { Count: > 0 } all ? all[0] : null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static BOOL OnMonitor(HMONITOR monitor, HDC dc, RECT* clip, LPARAM data)
    {
        try
        {
            var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
            if (GCHandle.FromIntPtr(data.Value).Target is List<ShellMonitor> list && PInvoke.GetMonitorInfo(monitor, ref info))
            {
                var scale = PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0
                    ? dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI
                    : 1.0;
                var r = info.rcMonitor;
                var w = info.rcWork;
                list.Add(new ShellMonitor(ShellRect.FromEdges(r.left, r.top, r.right, r.bottom), scale, (info.dwFlags & PInvoke.MONITORINFOF_PRIMARY) != 0,
                    ShellRect.FromEdges(w.left, w.top, w.right, w.bottom)));
            }
        }
        catch (Exception)
        {
            // Nothing may cross back into the enumeration; a monitor not read is left out.
        }
        return true;
    }
}

/// <summary>
/// Follows the foreground window with an out-of-context <c>EVENT_SYSTEM_FOREGROUND</c> hook on the UI thread (the
/// events arrive as messages there; nothing is injected into other processes), so the bar learns of an app switch
/// the moment it happens and never polls. Only the process id leaves this class.
/// </summary>
internal sealed unsafe partial class Win32ForegroundWatch : IDisposable
{
    // The hook's callback is a static function; it reaches the one watch running through this.
    private static Win32ForegroundWatch? _running;

    private readonly Action<uint, nint> _changed;
    private HWINEVENTHOOK _hook;

    /// <summary>Creates the watch; <paramref name="changed"/> gets the new foreground process and window.</summary>
    public Win32ForegroundWatch(Action<uint, nint> changed) => _changed = changed;

    /// <summary>Whether the hook is installed.</summary>
    public bool IsRunning => !_hook.IsNull;

    /// <summary>Installs the hook and reports the window in front now; false when the hook was refused.</summary>
    public bool Start()
    {
        if (!_hook.IsNull)
        {
            return true;
        }
        _running = this;
        _hook = PInvoke.SetWinEventHook(PInvoke.EVENT_SYSTEM_FOREGROUND, PInvoke.EVENT_SYSTEM_FOREGROUND,
            HMODULE.Null, &OnEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        if (_hook.IsNull)
        {
            _running = null;
            return false;
        }
        Report(PInvoke.GetForegroundWindow());
        return true;
    }

    /// <summary>Removes the hook.</summary>
    public void Stop()
    {
        if (!_hook.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_hook);
            _hook = default;
        }
        if (ReferenceEquals(_running, this))
        {
            _running = null;
        }
    }

    /// <inheritdoc />
    public void Dispose() => Stop();

    private void Report(HWND window)
    {
        if (window.IsNull)
        {
            return;
        }
        uint pid = 0;
        _ = PInvoke.GetWindowThreadProcessId(window, &pid);
        _changed(pid, (nint)window.Value);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnEvent(HWINEVENTHOOK hook, uint eventId, HWND hwnd, int objectId, int childId, uint threadId, uint timeMs)
    {
        try
        {
            _running?.Report(hwnd);
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call; the next foreground change reads again.
        }
    }
}
