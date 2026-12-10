using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Keys;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// The key thread, alive only while a snippet can expand: its own hidden window and message loop, the
/// key source's events, the key mapping and the core's key call, which must come from one thread. It
/// does nothing else, so no other work of Flash's can delay it, and it never sits in the input chain,
/// so it cannot delay the user's typing either.
/// </summary>
internal sealed unsafe partial class KeyThread : IDisposable
{
    private const string ClassName = "Flash.Keys";
    internal const uint WakeMessage = PInvoke.WM_APP + 1;
    private const uint StopMessage = PInvoke.WM_APP + 2;
    private const uint VerifyMessage = PInvoke.WM_APP + 3;
    private static KeyThread? _current;
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _started = new();
    private readonly Func<KeyThread, IKeySource> _makeSource;
    private readonly SnippetWatcher _watcher;
    private readonly TimingProbe _timing;
    private readonly int _stallMs;
    private IKeySource? _source;

    /// <summary>The key thread's window.</summary>
    public HWND Handle { get; private set; }

    /// <summary>The OS id of the thread, for the timing line.</summary>
    public uint OsThreadId { get; private set; }

    /// <summary>The source that runs, or none when it could not start.</summary>
    public KeySourceKind Kind { get; private set; }

    /// <summary>How many raw input classes the process had registered before the key thread's own.</summary>
    public int RegisteredBefore { get; private set; }

    /// <summary>Raised on the key thread when the raw input registration no longer names this window.</summary>
    public Action? RegistrationLost { get; set; }

    public KeyThread(Func<KeyThread, IKeySource> makeSource, SnippetWatcher watcher, TimingProbe timing, int stallMs)
    {
        _makeSource = makeSource;
        _watcher = watcher;
        _timing = timing;
        _stallMs = stallMs;
        _current = this;
        _thread = new Thread(Loop) { IsBackground = true, Name = "keys" };
        _thread.Start();
        _ = _started.Wait(TimeSpan.FromSeconds(2));
    }

    private void Loop()
    {
        OsThreadId = PInvoke.GetCurrentThreadId();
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
            AppLog.Error($"key thread window not created error={Marshal.GetLastPInvokeError()}");
            _started.Set();
            return;
        }
        var source = _makeSource(this);
        if (source is RawInputKeySource raw)
        {
            RegisteredBefore = raw.RegisteredBefore();
        }
        if (!source.Start(OnKey, _watcher.OnMouseDown, out var error) && source.Kind == KeySourceKind.Raw)
        {
            // Raw input is not free in this process (or failed): the backup source takes over.
            AppLog.Warn($"raw input not used error={error}: keys=hook");
            source = new LowLevelHookKeySource(this);
            _ = source.Start(OnKey, _watcher.OnMouseDown, out error);
        }
        if (error == 0)
        {
            _source = source;
            Kind = source.Kind;
        }
        else
        {
            AppLog.Error($"key source not started kind={source.Kind} error={error}");
        }
        _started.Set();
        MSG msg;
        while (PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
        {
            _ = PInvoke.DispatchMessage(&msg);
        }
        fixed (char* name = ClassName)
        {
            _ = PInvoke.UnregisterClass(name, (HINSTANCE)module.Value);
        }
    }

    // Timing mode only: each press's stamp is kept and the lines are written in batches. A write per key
    // was a fifth of the key path's cost in the typing check and made the rest slower too, since the
    // thread came back from the file system with cold caches; the harness reads the stamps, not the
    // time a line arrives.
    private readonly long[] _stamps = new long[64];
    private int _stampCount;
    private readonly System.Text.StringBuilder _stampLines = new();
    private const nuint StampTimer = 1;
    private const uint StampFlushMs = 50;

    private void Stamp()
    {
        _stamps[_stampCount++] = TimingProbe.Now();
        if (_stampCount == _stamps.Length)
        {
            FlushStamps();
        }
        else if (_stampCount == 1)
        {
            _ = PInvoke.SetTimer(Handle, StampTimer, StampFlushMs, null);
        }
    }

    private void FlushStamps()
    {
        _ = PInvoke.KillTimer(Handle, StampTimer);
        if (_stampCount == 0)
        {
            return;
        }
        _stampLines.Clear();
        for (var i = 0; i < _stampCount; i++)
        {
            if (i > 0)
            {
                _stampLines.Append('\n');
            }
            _stampLines.Append("keys t_input=").Append(_stamps[i]);
        }
        _stampCount = 0;
        _timing.Line(_stampLines.ToString());
    }

    private void OnKey(RawKey key)
    {
        if (_timing.IsOn && !key.Up)
        {
            Stamp();
        }
        if (_stallMs > 0)
        {
            // The stalled run of the typing check: proves a slow key thread never delays the typing.
            Thread.Sleep(_stallMs);
        }
        _watcher.OnKey(key);
    }

    /// <summary>Checks the raw input registration on the key thread after a Flash window showed.</summary>
    public void Verify()
    {
        if (!Handle.IsNull)
        {
            _ = PInvoke.PostMessage(Handle, VerifyMessage, default, default);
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
                case PInvoke.WM_INPUT:
                    (self._source as RawInputKeySource)?.OnInput(lParam);
                    // Input that arrived while Flash was in front needs the default cleanup.
                    return KeyFacts.RawInputCode(wParam.Value) == 0
                        ? PInvoke.DefWindowProc(hwnd, msg, wParam, lParam)
                        : new LRESULT(0);
                case PInvoke.WM_TIMER when wParam.Value == StampTimer:
                    self.FlushStamps();
                    return new LRESULT(0);
                case WakeMessage:
                    (self._source as LowLevelHookKeySource)?.Drain();
                    return new LRESULT(0);
                case VerifyMessage:
                    if (self._source is RawInputKeySource raw && !raw.RegistrationHolds())
                    {
                        self.RegistrationLost?.Invoke();
                    }
                    return new LRESULT(0);
                case StopMessage:
                    self.FlushStamps();
                    // One "other" resets the core's keyword window before the source goes.
                    self._watcher.SendStop();
                    self._source?.Stop();
                    self._source = null;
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
            AppLog.Error($"key thread message {msg} failed: {e.GetType().Name}");
            return new LRESULT(0);
        }
    }

    /// <summary>Stops the source, destroys the window and joins the thread (bounded).</summary>
    public void Dispose()
    {
        if (!Handle.IsNull)
        {
            _ = PInvoke.PostMessage(Handle, StopMessage, default, default);
        }
        if (!_thread.Join(TimeSpan.FromSeconds(1)))
        {
            AppLog.Warn("key thread did not end in time");
        }
        if (_current == this)
        {
            _current = null;
        }
        _started.Dispose();
    }
}
