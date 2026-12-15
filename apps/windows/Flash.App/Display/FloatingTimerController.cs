using System.Diagnostics;
using Flash.App.Settings;
using Flash.Kit.Display;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>Owns <see cref="FloatingTimerModel"/>, the lazy HUD pill window, and the zero-when-idle tick timer.</summary>
internal sealed partial class FloatingTimerController : IFloatingTimerDriver, IDisposable
{
    private readonly FloatingTimerModel _model = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueueTimer? _timer;
    private FloatingTimerHudWindow? _window;
    private bool _isVisible;
    private bool _disposed;

    public FloatingTimerController(Func<string?> appearance, Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _timer = queue.CreateTimer();
            _timer.Interval = TimeSpan.FromMilliseconds(FloatingTimerMetrics.TickIntervalMs);
            _timer.IsRepeating = true;
            _timer.Tick += OnTick;
        }
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatStatus();

    /// <summary>Whether the timer counts now.</summary>
    public bool IsRunning => _model.State == FloatingTimerState.Running;

    /// <summary>The timer as the desktop shell shows it.</summary>
    public Flash.Kit.DesktopShell.ShellTimer Snapshot => Flash.Kit.DesktopShell.ShellTimer.From(_model);

    /// <summary>Raised after the timer's state or readout may have changed (the shell compares what it shows).</summary>
    public event Action? Changed;

    /// <summary>Pauses a running timer or resumes a paused one.</summary>
    public void TogglePlayPause()
    {
        if (_disposed || _model.State is not (FloatingTimerState.Running or FloatingTimerState.Paused))
        {
            return;
        }
        _model.TogglePlayPause(NowMs(), this);
        Changed?.Invoke();
    }

    /// <summary>Stops the timer and hides the pill (a Focus session that started it ended).</summary>
    public void Stop()
    {
        if (_disposed)
        {
            return;
        }
        _model.Reset(this);
        HideHud();
        Changed?.Invoke();
    }

    /// <summary>Toggles pill visibility, starting the default timer if idle and hidden.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_isVisible)
        {
            _model.Pause(NowMs(), this);
            HideHud();
        }
        else
        {
            ShowHud();
            if (_model.State == FloatingTimerState.Idle)
            {
                _model.Start(NowMs(), this);
            }
        }
        _setStatus(_model.FormatStatus());
    }

    /// <summary>Starts a countdown preset immediately.</summary>
    public void StartPreset(int seconds, string label)
    {
        if (_disposed)
        {
            return;
        }
        _model.ConfigureCountdown(seconds, label, NowMs(), autoStart: true, this);
        _setStatus(_model.FormatStatus());
    }

    /// <summary>Adds <paramref name="seconds"/> to a running or paused countdown.</summary>
    public void Extend(int seconds)
    {
        if (_disposed || _model.State is not (FloatingTimerState.Running or FloatingTimerState.Paused))
        {
            return;
        }
        _model.Extend(seconds, this);
        Changed?.Invoke();
    }

    /// <summary>Switches to Stopwatch mode and starts counting.</summary>
    public void StartStopwatch()
    {
        if (_disposed)
        {
            return;
        }
        _model.SwitchMode(FloatingTimerMode.Stopwatch, NowMs(), this);
        _model.Start(NowMs(), this);
        _setStatus(_model.FormatStatus());
    }

    /// <summary>Applies updated appearance theme if the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void ShowHud()
    {
        if (_disposed)
        {
            return;
        }
        var window = EnsureWindow();
        window.Render(_model);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _isVisible = true;
    }

    /// <inheritdoc />
    public void UpdateHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
        }
        Changed?.Invoke();
    }

    /// <inheritdoc />
    public void HideHud()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
        Changed?.Invoke();
    }

    /// <inheritdoc />
    public void SetTicking(bool active)
    {
        if (_timer is null || _disposed)
        {
            return;
        }
        Changed?.Invoke();
        if (active)
        {
            if (!_timer.IsRunning)
            {
                _timer.Start();
            }
        }
        else if (_timer.IsRunning)
        {
            _timer.Stop();
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _timer?.Stop();
        _model.Shutdown(driver: null);
        var window = _window;
        _window = null;
        _isVisible = false;
        window?.ForceClose();
    }

    private FloatingTimerHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new FloatingTimerHudWindow(_appearance());
        created.PlayPauseRequested += () => _model.TogglePlayPause(NowMs(), this);
        created.ExtendRequested += seconds => _model.Extend(seconds, this);
        created.ResetRequested += () => _model.Reset(this);
        created.AuxRequested += OnAuxRequested;
        created.HideRequested += () =>
        {
            _model.Pause(NowMs(), this);
            HideHud();
        };
        _window = created;
        return created;
    }

    private void OnAuxRequested()
    {
        if (_model.Mode == FloatingTimerMode.Stopwatch && _model.State == FloatingTimerState.Running)
        {
            _ = _model.RecordLap(this);
        }
        else
        {
            var next = _model.Mode == FloatingTimerMode.Countdown
                ? FloatingTimerMode.Stopwatch
                : FloatingTimerMode.Countdown;
            _model.SwitchMode(next, NowMs(), this);
        }
    }

    private void OnTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed)
        {
            sender.Stop();
            return;
        }
        _model.Tick(NowMs(), this);
        if (_model.JustCompleted)
        {
            _setStatus(_model.FormatStatus());
        }
    }

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;
}
