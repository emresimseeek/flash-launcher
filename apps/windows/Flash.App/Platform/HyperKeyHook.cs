using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.HotKey;
using Flash.Kit.Paste;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// The Hyper key's low-level keyboard hook, on a thread of its own like the overlays' hooks, so a busy UI thread
/// never delays a key or lets Windows drop the hook. It exists only while <c>hyperkey.enabled</c> is on: no hook,
/// thread or timer otherwise. Flash's own injected keys (tagged with <see cref="InputTag"/>) pass untouched, so
/// the chords and taps it sends are never read back as the user's.
/// </summary>
internal sealed unsafe partial class HyperKeyHook : IDisposable
{
    // Read and written by the hook thread and the UI thread; every access holds the lock.
    private static readonly object _gate = new();
    private static readonly HyperKeyMapper _mapper = new();
    private static readonly SendInputInjector _injector = new();

    private KeyboardHookThread? _thread;

    /// <summary>The diagnostics line Settings shows.</summary>
    public string Status { get; private set; } = "Off";

    /// <summary>Whether the hook is installed.</summary>
    public bool IsRunning => _thread is not null;

    /// <summary>Applies <paramref name="settings"/>: on installs the hook, off removes it.</summary>
    public void Apply(HyperKeySettings settings)
    {
        lock (_gate)
        {
            _mapper.Apply(settings);
        }
        if (!settings.IsEnabled)
        {
            Stop();
            Status = "Off";
            return;
        }
        if (_thread is null)
        {
            Start();
        }
    }

    /// <summary>Removes and installs the hook again (Settings' Restart, or after a wake).</summary>
    public void Restart()
    {
        bool enabled;
        lock (_gate)
        {
            enabled = _mapper.IsEnabled;
            _mapper.Reset();
        }
        Stop();
        if (enabled)
        {
            Start();
        }
    }

    /// <summary>Forgets a held Hyper key (session lock, suspend): nothing stays held across them.</summary>
    public void Reset()
    {
        lock (_gate)
        {
            _mapper.Reset();
        }
    }

    public void Dispose()
    {
        Stop();
        Reset();
    }

    private void Start()
    {
        _thread = KeyboardHookThread.Start("hyper key hook", &LowLevelKeyboardProc);
        Status = _thread is null ? "Could not start the keyboard hook" : "Running";
        if (_thread is null)
        {
            AppLog.Warn("hyper key hook not started");
        }
    }

    private void Stop()
    {
        _thread?.Dispose();
        _thread = null;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT LowLevelKeyboardProc(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0)
        {
            try
            {
                var info = (KBDLLHOOKSTRUCT*)lParam.Value;
                if (info->dwExtraInfo != InputTag.Value)
                {
                    var isUp = (info->flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_UP) != 0;
                    HyperKeyDecision decision;
                    bool includeShift;
                    lock (_gate)
                    {
                        decision = _mapper.ProcessKey((int)info->vkCode, !isUp, Environment.TickCount64);
                        includeShift = _mapper.IncludeShift;
                    }
                    switch (decision.Outcome)
                    {
                        case HyperKeyOutcome.Suppress:
                            return new LRESULT(1);
                        case HyperKeyOutcome.TriggerChord:
                            _ = _injector.Send(HyperKeyMapper.ChordStrokes(decision.VirtualKey, includeShift));
                            return new LRESULT(1);
                        case HyperKeyOutcome.EmitEscapeTap:
                        case HyperKeyOutcome.EmitCapsLockTap:
                            _ = _injector.Send(HyperKeyMapper.TapStrokes(decision.Outcome));
                            return new LRESULT(1);
                    }
                }
            }
            catch (Exception)
            {
                // Nothing may cross back into the system's call; the key goes on.
            }
        }
        return PInvoke.CallNextHookEx(HHOOK.Null, code, wParam, lParam);
    }
}
