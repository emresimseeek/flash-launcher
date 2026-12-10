using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Apps;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// The one thread that touches the clipboard. Another app can hold the clipboard open or render a format
/// slowly, so no clipboard call may run on the UI thread. The thread owns a hidden top-level window (the
/// clipboard's owner when Flash writes) and a message loop; work arrives as posted messages and every
/// wait is a timer, so the loop never sleeps. A window timer fires at the system tick (15.6 ms here), so a
/// short wait, such as the 5 ms between tries to open a clipboard another app holds, runs on a
/// high-resolution waitable timer the loop waits on beside its messages.
/// </summary>
internal sealed unsafe partial class ClipboardThread : IUiTimers, IDisposable
{
    private const string ClassName = "Flash.Clipboard";
    private const uint RunMessage = PInvoke.WM_APP + 1;
    private const uint StopMessage = PInvoke.WM_APP + 2;
    private static ClipboardThread? _current;
    private readonly ConcurrentQueue<Action> _work = new();
    private readonly Dictionary<nuint, Action> _timers = [];
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _started = new();
    private nuint _nextTimer = 1;
    private HANDLE _fine;
    private readonly List<(long Due, nuint Id, Action Action)> _fineTimers = [];

    // Below this a window timer would be late by up to a whole tick.
    private static readonly TimeSpan _fineBelow = TimeSpan.FromMilliseconds(16);
    private volatile bool _stopping;

    /// <summary>The thread's window, the clipboard owner of Flash's writes; null until started.</summary>
    public HWND Handle { get; private set; }

    /// <summary>The managed id of the thread, for checks that a call runs here.</summary>
    public int ThreadId { get; private set; }

    /// <summary>The error number when the window could not be created, else 0.</summary>
    public int StartError { get; private set; }

    public ClipboardThread()
    {
        _current = this;
        _thread = new Thread(Loop) { IsBackground = true, Name = "clipboard" };
        _thread.Start();
        _ = _started.Wait(TimeSpan.FromSeconds(2));
    }

    private bool _listening;

    /// <summary>Runs on the thread for each clipboard update once the listener is on.</summary>
    public Action? Updated { get; set; }

    /// <summary>Puts the thread's window on the clipboard listener list (on the thread); 0, or the error.</summary>
    public int StartListener()
    {
        if (PInvoke.AddClipboardFormatListener(Handle))
        {
            _listening = true;
            return 0;
        }
        return Math.Max(Marshal.GetLastPInvokeError(), 1);
    }

    /// <summary>Queues work for the thread; false once it is stopping or never started.</summary>
    public bool Post(Action work)
    {
        if (_stopping || Handle.IsNull)
        {
            return false;
        }
        _work.Enqueue(work);
        return PInvoke.PostMessage(Handle, RunMessage, default, default);
    }

    /// <inheritdoc />
    /// <remarks>Called on the clipboard thread only, which owns the window the timer belongs to.</remarks>
    public IDisposable Once(TimeSpan delay, Action action)
    {
        var id = _nextTimer++;
        if (_nextTimer == 0)
        {
            _nextTimer = 1;
        }
        if (!_fine.IsNull && delay < _fineBelow)
        {
            _fineTimers.Add((TimingProbe.Now() + (long)(delay.TotalSeconds * TimingProbe.Frequency), id, action));
            ArmFine();
            return new Stopper(this, id);
        }
        _timers[id] = action;
        if (PInvoke.SetTimer(Handle, id, (uint)Math.Max(1, delay.TotalMilliseconds), null) == 0)
        {
            AppLog.Warn($"clipboard timer not set error={Marshal.GetLastPInvokeError()}");
            _ = _timers.Remove(id);
        }
        return new Stopper(this, id);
    }

    // The waitable timer is set for the earliest short wait, or cancelled when none is left.
    private void ArmFine()
    {
        if (_fineTimers.Count == 0)
        {
            _ = PInvoke.CancelWaitableTimer(_fine);
            return;
        }
        var due = _fineTimers.Min(t => t.Due);
        // Negative: relative, in 100 ns units.
        var relative = -Math.Max(1, (due - TimingProbe.Now()) * 10_000_000 / TimingProbe.Frequency);
        if (!PInvoke.SetWaitableTimer(_fine, &relative, 0, null, null, false))
        {
            AppLog.Warn($"clipboard short timer not set error={Marshal.GetLastPInvokeError()}");
        }
    }

    // One due wait at a time, each taken off the list just before it runs: a callback that stops
    // another due wait is honoured, as KillTimer is for a window timer. These run straight from the
    // loop, outside WndProc, so each gets the same barrier: a throw must not end the thread (and with it
    // the process) or skip the waits due after it.
    private void RunDueFine()
    {
        var now = TimingProbe.Now();
        while (true)
        {
            var at = _fineTimers.FindIndex(t => t.Due <= now);
            if (at < 0)
            {
                break;
            }
            var action = _fineTimers[at].Action;
            _fineTimers.RemoveAt(at);
            try
            {
                action();
            }
            catch (Exception e)
            {
                AppLog.Error($"clipboard short timer failed: {e.GetType().Name}");
            }
        }
        ArmFine();
    }

    // Messages and the short-wait timer together; false once WM_QUIT arrived.
    private bool Pump()
    {
        var timer = _fine;
        var woke = PInvoke.MsgWaitForMultipleObjectsEx(1, &timer, PInvoke.INFINITE, QUEUE_STATUS_FLAGS.QS_ALLINPUT, MSG_WAIT_FOR_MULTIPLE_OBJECTS_EX_FLAGS.MWMO_INPUTAVAILABLE);
        if (woke == WAIT_EVENT.WAIT_OBJECT_0)
        {
            RunDueFine();
        }
        else if (woke == WAIT_EVENT.WAIT_FAILED)
        {
            AppLog.Error($"clipboard thread wait failed error={Marshal.GetLastPInvokeError()}");
            return false;
        }
        MSG msg;
        while (PInvoke.PeekMessage(&msg, HWND.Null, 0, 0, PEEK_MESSAGE_REMOVE_TYPE.PM_REMOVE))
        {
            if (msg.message == PInvoke.WM_QUIT)
            {
                return false;
            }
            _ = PInvoke.DispatchMessage(&msg);
        }
        return true;
    }

    private void Loop()
    {
        ThreadId = Environment.CurrentManagedThreadId;
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* name = ClassName)
        {
            var cls = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &WndProc,
                hInstance = (HINSTANCE)module.Value,
                lpszClassName = name,
            };
            _ = PInvoke.RegisterClassEx(&cls);
            Handle = PInvoke.CreateWindowEx(0, name, name, WINDOW_STYLE.WS_OVERLAPPED, 0, 0, 0, 0,
                HWND.Null, HMENU.Null, (HINSTANCE)module.Value, null);
        }
        if (Handle.IsNull)
        {
            StartError = Marshal.GetLastPInvokeError();
            _started.Set();
            return;
        }
        // Windows 10 1803 and later; without it every wait stays a window timer.
        _fine = PInvoke.CreateWaitableTimerEx(null, (PCWSTR)null, PInvoke.CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, (uint)Windows.Win32.System.Threading.SYNCHRONIZATION_ACCESS_RIGHTS.TIMER_ALL_ACCESS);
        _started.Set();
        if (_fine.IsNull)
        {
            MSG msg;
            while (PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
            {
                _ = PInvoke.DispatchMessage(&msg);
            }
        }
        else
        {
            while (Pump())
            {
            }
            _fineTimers.Clear();
            _ = PInvoke.CloseHandle(_fine);
            _fine = HANDLE.Null;
        }
        fixed (char* name = ClassName)
        {
            _ = PInvoke.UnregisterClass(name, (HINSTANCE)module.Value);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        var self = _current;
        if (self is null || hwnd != self.Handle)
        {
            return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
        }
        try
        {
            switch (msg)
            {
                case RunMessage:
                    while (self._work.TryDequeue(out var work))
                    {
                        work();
                    }
                    return new LRESULT(0);
                case PInvoke.WM_CLIPBOARDUPDATE:
                    self.Updated?.Invoke();
                    return new LRESULT(0);
                case PInvoke.WM_TIMER:
                    var id = wParam.Value;
                    _ = PInvoke.KillTimer(hwnd, id);
                    if (self._timers.Remove(id, out var action))
                    {
                        action();
                    }
                    return new LRESULT(0);
                case StopMessage:
                    // Work queued before the stop still runs, so a started paste finishes.
                    while (self._work.TryDequeue(out var last))
                    {
                        last();
                    }
                    foreach (var timer in self._timers.Keys)
                    {
                        _ = PInvoke.KillTimer(hwnd, timer);
                    }
                    self._timers.Clear();
                    self._fineTimers.Clear();
                    // The window leaves the listener list before it goes.
                    if (self._listening && !PInvoke.RemoveClipboardFormatListener(hwnd))
                    {
                        AppLog.Warn($"clipboard listener not removed error={Marshal.GetLastPInvokeError()}");
                    }
                    self._listening = false;
                    _ = PInvoke.DestroyWindow(hwnd);
                    self.Handle = HWND.Null;
                    PInvoke.PostQuitMessage(0);
                    return new LRESULT(0);
                default:
                    return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
            }
        }
        catch (Exception e)
        {
            // An exception must never cross back into the native message loop.
            AppLog.Error($"clipboard thread message {msg} failed: {e.GetType().Name}");
            return new LRESULT(0);
        }
    }

    /// <summary>Runs the queued work, destroys the window and joins the thread (bounded).</summary>
    public void Dispose()
    {
        if (!_stopping && !Handle.IsNull)
        {
            _stopping = true;
            _ = PInvoke.PostMessage(Handle, StopMessage, default, default);
        }
        _stopping = true;
        if (!_thread.Join(TimeSpan.FromSeconds(1)))
        {
            AppLog.Warn("clipboard thread did not end in time");
        }
        _started.Dispose();
    }

    private sealed partial class Stopper(ClipboardThread owner, nuint id) : IDisposable
    {
        public void Dispose()
        {
            if (owner._timers.Remove(id))
            {
                _ = PInvoke.KillTimer(owner.Handle, id);
            }
            else if (owner._fineTimers.RemoveAll(t => t.Id == id) > 0)
            {
                owner.ArmFine();
            }
        }
    }
}
