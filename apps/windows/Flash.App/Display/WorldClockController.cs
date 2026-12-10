using Flash.App.Settings;
using Flash.Kit.Display;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>Owns <see cref="WorldClockModel"/>, the lazy strip HUD window, and the zero-when-hidden refresh timer.</summary>
internal sealed partial class WorldClockController : IWorldClockDriver, IDisposable
{
    private readonly WorldClockModel _model = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyText;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueueTimer? _timer;
    private WorldClockHudWindow? _window;
    private bool _disposed;

    public WorldClockController(
        Func<string?> appearance,
        Action<string> copyText,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _copyText = copyText;
        _setStatus = setStatus;

        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _timer = queue.CreateTimer();
            _timer.Interval = TimeSpan.FromMilliseconds(WorldClockMetrics.RefreshIntervalMs);
            _timer.IsRepeating = true;
            _timer.Tick += OnTick;
        }
    }

    /// <summary>Toggles strip HUD visibility.</summary>
    public void ToggleStrip()
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.Toggle(this);
        _setStatus(_model.FormatStatus(DateTimeOffset.UtcNow));
    }

    /// <summary>Copies the current multi-city time summary to the clipboard.</summary>
    public void CopyTimes()
    {
        if (_disposed)
        {
            return;
        }
        var summary = _model.FormatClipboardSummary(DateTimeOffset.UtcNow);
        _copyText(summary);
        _setStatus("World Clock \u00B7 Copied team times");
    }

    /// <summary>Applies updated appearance theme if the strip HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void ShowHud()
    {
        if (_disposed)
        {
            return;
        }
        var window = EnsureWindow();
        window.Render(_model, _model.Evaluate(DateTimeOffset.UtcNow));
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
    }

    /// <inheritdoc />
    public void UpdateHud()
    {
        if (!_disposed && _window is not null)
        {
            _window.Render(_model, _model.Evaluate(DateTimeOffset.UtcNow));
        }
    }

    /// <inheritdoc />
    public void HideHud() => _window?.AppWindow.Hide();

    /// <inheritdoc />
    public void SetRefreshing(bool active)
    {
        if (_timer is null || _disposed)
        {
            return;
        }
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
        window?.ForceClose();
    }

    private WorldClockHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new WorldClockHudWindow(_appearance());
        created.ScrubOffsetChanged += mins => _ = _model.SetScrubOffsetMinutes(mins, this);
        created.ResetScrubRequested += () => _model.ResetScrub(this);
        created.Toggle24HourRequested += () => _ = _model.Toggle24Hour(this);
        created.CyclePresetRequested += () => _ = _model.CyclePreset(this);
        created.CopyTimesRequested += CopyTimes;
        created.HideRequested += () => _model.Hide(this);
        _window = created;
        return created;
    }

    private void OnTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed || !_model.IsVisible)
        {
            sender.Stop();
            return;
        }
        UpdateHud();
    }
}
