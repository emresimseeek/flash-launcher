using Flash.Kit.Apps;

namespace Flash.Kit.Audio;

/// <summary>
/// Sequences Mic Mute worker passes on the UI thread: one pass at a time, a toggle pressed during a pass
/// runs once afterwards, and while the muted LED is shown a re-read is scheduled after each applied result,
/// so reads never overlap. <paramref name="startPass"/> starts a pass off the UI thread (true for a toggle)
/// and its result comes back through <see cref="Finish"/>.
/// </summary>
public sealed class MicMutePassGate(IUiTimers timers, Action<bool> startPass)
{
    /// <summary>The wait between re-reads while the muted LED is shown.</summary>
    public static readonly TimeSpan PollInterval = TimeSpan.FromMilliseconds(MicMuteMetrics.PollIntervalMs);

    private IDisposable? _next;
    private bool _busy;
    private bool _toggleQueued;
    private bool _polling;
    private bool _closed;

    /// <summary>True while a pass is running on the worker.</summary>
    public bool IsBusy => _busy;

    /// <summary>True while re-reads are scheduled.</summary>
    public bool IsPolling => _polling;

    /// <summary>Starts a toggle pass now, or once the running pass finishes.</summary>
    public void RequestToggle()
    {
        if (_closed)
        {
            return;
        }
        if (_busy)
        {
            _toggleQueued = true;
            return;
        }
        Start(toggle: true);
    }

    /// <summary>The muted LED is shown: keep re-reading.</summary>
    public void StartPolling()
    {
        if (_closed)
        {
            return;
        }
        _polling = true;
        Arm();
    }

    /// <summary>The muted LED is gone: stop re-reading and ignore a re-read still on its way.</summary>
    public void StopPolling()
    {
        _polling = false;
        _next?.Dispose();
        _next = null;
    }

    /// <summary>Shutdown: nothing starts or applies after this.</summary>
    public void Close()
    {
        _closed = true;
        _toggleQueued = false;
        StopPolling();
    }

    /// <summary>
    /// A pass finished. <paramref name="apply"/> runs unless the gate closed, or the pass was a re-read and
    /// the LED was hidden meanwhile (applying it could show the LED again after the user closed it).
    /// </summary>
    public void Finish(bool toggle, Action apply)
    {
        ArgumentNullException.ThrowIfNull(apply);
        _busy = false;
        if (_closed)
        {
            return;
        }
        if (toggle || _polling)
        {
            apply();
        }
        if (_toggleQueued)
        {
            _toggleQueued = false;
            Start(toggle: true);
            return;
        }
        Arm();
    }

    private void Start(bool toggle)
    {
        _busy = true;
        _next?.Dispose();
        _next = null;
        startPass(toggle);
    }

    private void Arm()
    {
        if (!_polling || _busy || _closed)
        {
            return;
        }
        _next?.Dispose();
        _next = timers.Once(PollInterval, () =>
        {
            _next = null;
            if (_polling && !_busy && !_closed)
            {
                Start(toggle: false);
            }
        });
    }
}
