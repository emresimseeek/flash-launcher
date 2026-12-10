using Flash.App.Platform;
using Flash.App.Settings;
using Flash.Kit.Audio;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Audio;

/// <summary>
/// Owns <see cref="MicMuteModel"/>, <see cref="Win32MicMuteDriver"/>, and the lazy LED pill window. Core Audio
/// calls run on a worker (an audio service restart can stall them) and results are applied on the UI thread;
/// <see cref="MicMutePassGate"/> decides when a pass runs, including the re-reads while the muted LED is
/// shown that catch a change made outside Flash.
/// </summary>
internal sealed class MicMuteController : IMicMuteIndicator
{
    private readonly MicMuteModel _model = new();
    private readonly Win32MicMuteDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue _queue;
    private readonly MicMutePassGate _gate;
    private MicMuteIndicatorWindow? _window;
    private DispatcherQueueTimer? _dismissTimer;
    private bool _closed;

    public MicMuteController(Func<string?> appearance, Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
        _gate = new MicMutePassGate(new UiTimers(_queue), StartPass);
    }

    /// <summary>Toggles global microphone mute; the status line and LED update when the pass completes.</summary>
    public void Toggle() => _gate.RequestToggle();

    /// <summary>Applies updated appearance theme if the indicator window has been created.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Stops the re-reads and permanently closes the LED indicator window on shutdown.</summary>
    public void Close()
    {
        _closed = true;
        _gate.Close();
        _model.Shutdown(this);
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    /// <inheritdoc />
    public void ShowMuted(string label)
    {
        if (_closed)
        {
            return;
        }
        _dismissTimer?.Stop();
        var window = EnsureWindow();
        window.Render(label);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _gate.StartPolling();
    }

    /// <inheritdoc />
    public void ShowLiveTransient(string label)
    {
        if (_closed)
        {
            return;
        }
        _gate.StopPolling();
        var window = EnsureWindow();
        window.Render(label);
        window.AppWindow.Show(activateWindow: false);
        StartDismissTimer();
    }

    /// <inheritdoc />
    public void Hide()
    {
        _gate.StopPolling();
        _dismissTimer?.Stop();
        _window?.AppWindow.Hide();
    }

    private void StartPass(bool toggle)
    {
        var owned = _model.OwnedSnapshot();
        var driver = _driver;
        var queue = _queue;
        _ = Task.Run(() =>
        {
            MicMuteResult result;
            try
            {
                result = toggle ? MicMuteOps.Toggle(driver, owned) : MicMuteOps.Poll(driver, owned);
            }
            catch (Exception e)
            {
                AppLog.Warn($"mic mute pass failed kind={e.GetType().Name}");
                result = MicMuteOps.Unknown(owned, toggle ? MicMuteOp.None : MicMuteOp.Poll);
            }
            // A false return means the app is shutting down and there is nothing left to update.
            _ = queue.TryEnqueue(() => _gate.Finish(toggle, () => Apply(toggle, result)));
        });
    }

    private void Apply(bool toggle, MicMuteResult result)
    {
        var changed = _model.Apply(result, this);
        if (toggle || changed)
        {
            _setStatus(_model.FormatSummary());
        }
    }

    private MicMuteIndicatorWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new MicMuteIndicatorWindow(_appearance());
        created.ToggleRequested += Toggle;
        created.HideRequested += Hide;
        _window = created;
        return created;
    }

    private void StartDismissTimer()
    {
        if (_dismissTimer is null)
        {
            _dismissTimer = _queue.CreateTimer();
            _dismissTimer.IsRepeating = false;
            _dismissTimer.Interval = TimeSpan.FromMilliseconds(MicMuteMetrics.LiveDismissDelayMs);
            _dismissTimer.Tick += (_, _) => Hide();
        }
        _dismissTimer.Stop();
        _dismissTimer.Start();
    }
}
