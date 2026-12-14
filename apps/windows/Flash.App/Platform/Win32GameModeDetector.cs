using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.GameMode;
using Flash.Kit.Paste;
using Microsoft.UI.Dispatching;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Accessibility;

namespace Flash.App.Platform;

/// <summary>
/// The Win32 side of the Game Mode Guard. It reads the shell's notification state (SHQueryUserNotificationState)
/// and whether the foreground window covers its whole monitor, and it re-reads only when the foreground changes
/// (an out-of-context EVENT_SYSTEM_FOREGROUND hook on the UI thread) plus two one-shot checks shortly after, since
/// a game reaches fullscreen and the shell's state a moment after it takes the foreground. No polling loop.
/// </summary>
internal sealed unsafe partial class Win32GameModeDetector : IGameModeDetector
{
    // A game switches mode and the shell updates its state after the foreground event; these catch both.
    private static readonly TimeSpan[] _settleChecks = [TimeSpan.FromMilliseconds(800), TimeSpan.FromMilliseconds(2500)];

    // The hook's callback is a static function; it reaches the one detector watching through this.
    private static Win32GameModeDetector? _watching;

    private readonly ForegroundProbe _front = new();
    private readonly SourceAppResolver _processes = new();
    private readonly DispatcherQueue _queue = DispatcherQueue.GetForCurrentThread();
    private readonly List<DispatcherQueueTimer> _timers = [];
    private HWINEVENTHOOK _foregroundHook;
    private HWINEVENTHOOK _minimizeHook;

    /// <inheritdoc />
    public event Action? Changed;

    /// <inheritdoc />
    public bool Start()
    {
        if (!_foregroundHook.IsNull)
        {
            return true;
        }
        _watching = this;
        // Out of context, the events arrive as messages on this (the UI) thread, which has the message loop
        // the SetWinEventHook page asks for; no DLL is injected into the game.
        _foregroundHook = PInvoke.SetWinEventHook(PInvoke.EVENT_SYSTEM_FOREGROUND, PInvoke.EVENT_SYSTEM_FOREGROUND,
            HMODULE.Null, &OnEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        // A game restored from the taskbar becomes the foreground again only after its minimize ends.
        _minimizeHook = PInvoke.SetWinEventHook(PInvoke.EVENT_SYSTEM_MINIMIZEEND, PInvoke.EVENT_SYSTEM_MINIMIZEEND,
            HMODULE.Null, &OnEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        if (_foregroundHook.IsNull)
        {
            Stop();
            return false;
        }
        foreach (var delay in _settleChecks)
        {
            var timer = _queue.CreateTimer();
            timer.IsRepeating = false;
            timer.Interval = delay;
            timer.Tick += (_, _) => Changed?.Invoke();
            _timers.Add(timer);
        }
        return true;
    }

    /// <inheritdoc />
    public void Stop()
    {
        foreach (var timer in _timers)
        {
            timer.Stop();
        }
        _timers.Clear();
        if (!_foregroundHook.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_foregroundHook);
            _foregroundHook = default;
        }
        if (!_minimizeHook.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_minimizeHook);
            _minimizeHook = default;
        }
        if (ReferenceEquals(_watching, this))
        {
            _watching = null;
        }
    }

    /// <inheritdoc />
    public GameModeProbe Probe()
    {
        var state = UserNotificationState.Unknown;
        if (PInvoke.SHQueryUserNotificationState(out var quns).Succeeded)
        {
            state = (UserNotificationState)(int)quns;
        }
        var kind = _front.Front();
        if (kind != FrontKind.App)
        {
            return new GameModeProbe(state, false, null, IsOwnOrShell: true);
        }
        var window = PInvoke.GetForegroundWindow();
        uint pid = 0;
        _ = PInvoke.GetWindowThreadProcessId(window, &pid);
        return new GameModeProbe(state, CoversMonitor(window), _processes.ExeName(pid));
    }

    /// <inheritdoc />
    public void Dispose() => Stop();

    // A minimized window keeps a frame, but it is not in front of anything.
    private static bool CoversMonitor(HWND window)
    {
        if (window.IsNull || PInvoke.IsIconic(window) || !PInvoke.GetWindowRect(window, out var frame))
        {
            return false;
        }
        var monitor = PInvoke.MonitorFromWindow(window, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        if (monitor.IsNull || !PInvoke.GetMonitorInfo(monitor, ref info))
        {
            return false;
        }
        var screen = info.rcMonitor;
        return frame.left <= screen.left && frame.top <= screen.top && frame.right >= screen.right && frame.bottom >= screen.bottom;
    }

    private void Raised()
    {
        Changed?.Invoke();
        foreach (var timer in _timers)
        {
            // A restart moves the one-shot check after this newest change.
            timer.Stop();
            timer.Start();
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnEvent(HWINEVENTHOOK hook, uint eventId, HWND hwnd, int objectId, int childId, uint threadId, uint timeMs)
    {
        try
        {
            _watching?.Raised();
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call; the next foreground change reads again.
        }
    }
}
