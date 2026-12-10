using System.Runtime.InteropServices;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// A low-level keyboard hook on a thread of its own for the display overlays. The system calls the hook
/// by sending this thread a message, so a stall on the UI thread can no longer delay typing in other
/// apps or let the system drop the hook. The thread pumps messages, can run a timer on its own queue, and
/// removes everything it installed when it stops.
/// </summary>
internal sealed unsafe partial class KeyboardHookThread : IDisposable
{
    private static readonly TimeSpan _startWait = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan _stopWait = TimeSpan.FromSeconds(1);

    private readonly Thread _thread;
    private readonly ManualResetEventSlim _started = new();
    private readonly delegate* unmanaged[Stdcall]<int, WPARAM, LPARAM, LRESULT> _callback;
    private readonly uint _tickMs;
    private readonly Action? _tick;
    private readonly Func<bool>? _setUp;
    private readonly Action? _tearDown;
    private volatile bool _stopping;
    private volatile bool _ready;
    private volatile uint _threadId;

    private KeyboardHookThread(
        string name,
        delegate* unmanaged[Stdcall]<int, WPARAM, LPARAM, LRESULT> callback,
        uint tickMs,
        Action? tick,
        Func<bool>? setUp,
        Action? tearDown)
    {
        _callback = callback;
        _tickMs = tickMs;
        _tick = tick;
        _setUp = setUp;
        _tearDown = tearDown;
        _thread = new Thread(Loop) { IsBackground = true, Name = name };
    }

    /// <summary>
    /// Starts the thread and waits (bounded) until its hook is in. <paramref name="setUp"/> and
    /// <paramref name="tearDown"/> run on the thread, for work that must belong to it; <paramref name="tick"/>
    /// runs there every <paramref name="tickMs"/> when that is above 0. Null when any part failed: nothing
    /// is then left installed.
    /// </summary>
    public static KeyboardHookThread? Start(
        string name,
        delegate* unmanaged[Stdcall]<int, WPARAM, LPARAM, LRESULT> callback,
        uint tickMs = 0,
        Action? tick = null,
        Func<bool>? setUp = null,
        Action? tearDown = null)
    {
        var hook = new KeyboardHookThread(name, callback, tickMs, tick, setUp, tearDown);
        hook._thread.Start();
        if (hook._started.Wait(_startWait) && hook._ready)
        {
            return hook;
        }
        hook.Dispose();
        return null;
    }

    private void Loop()
    {
        MSG msg;
        // A thread gets its message queue on its first User call; the stop message must have one to land in.
        _ = PInvoke.PeekMessage(&msg, HWND.Null, PInvoke.WM_USER, PInvoke.WM_USER, PEEK_MESSAGE_REMOVE_TYPE.PM_NOREMOVE);
        _threadId = PInvoke.GetCurrentThreadId();
        nuint timer = 0;
        var hook = HHOOK.Null;
        try
        {
            if (_setUp is not null && !_setUp())
            {
                AppLog.Warn($"{_thread.Name} not started: set-up failed");
                return;
            }
            if (_tickMs > 0)
            {
                timer = PInvoke.SetTimer(HWND.Null, 0, _tickMs, null);
                if (timer == 0)
                {
                    AppLog.Warn($"{_thread.Name} not started: timer error={Marshal.GetLastPInvokeError()}");
                    return;
                }
            }
            // The exe holds the callback's code: a global low-level hook takes the module that contains it.
            var module = PInvoke.GetModuleHandle((PCWSTR)null);
            hook = PInvoke.SetWindowsHookEx(WINDOWS_HOOK_ID.WH_KEYBOARD_LL, _callback, (HINSTANCE)module.Value, 0);
            if (hook.IsNull)
            {
                AppLog.Warn($"{_thread.Name} not started: hook error={Marshal.GetLastPInvokeError()}");
                return;
            }
            _ready = true;
            _started.Set();
            while (!_stopping && PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
            {
                // A thread timer has no window, so its message never reaches a window procedure.
                if (msg.message == PInvoke.WM_TIMER && msg.hwnd.IsNull && msg.wParam.Value == timer)
                {
                    RunTick();
                    continue;
                }
                _ = PInvoke.DispatchMessage(&msg);
            }
        }
        finally
        {
            if (!hook.IsNull && !PInvoke.UnhookWindowsHookEx(hook))
            {
                AppLog.Warn($"{_thread.Name} hook not removed error={Marshal.GetLastPInvokeError()}");
            }
            if (timer != 0)
            {
                _ = PInvoke.KillTimer(HWND.Null, timer);
            }
            try
            {
                _tearDown?.Invoke();
            }
            catch (Exception e)
            {
                AppLog.Warn($"{_thread.Name} tear-down failed: {e.GetType().Name}");
            }
            _started.Set();
        }
    }

    private void RunTick()
    {
        try
        {
            _tick?.Invoke();
        }
        catch (Exception e)
        {
            AppLog.Warn($"{_thread.Name} tick failed: {e.GetType().Name}");
        }
    }

    /// <summary>Stops the pump, which removes the hook, the timer and the set-up work on the thread
    /// (bounded wait).</summary>
    public void Dispose()
    {
        _stopping = true;
        if (_threadId != 0)
        {
            _ = PInvoke.PostThreadMessage(_threadId, PInvoke.WM_QUIT, default, default);
        }
        if (!_thread.Join(_stopWait))
        {
            // Still running: the event stays for it.
            AppLog.Warn($"{_thread.Name} did not end in time");
            return;
        }
        _started.Dispose();
    }
}
