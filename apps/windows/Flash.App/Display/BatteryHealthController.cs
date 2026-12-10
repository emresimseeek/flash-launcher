using System.Globalization;
using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="BatteryHealthModel"/>, <see cref="WinRtBatteryHealthDriver"/>, the lazy HUD window,
/// and the 60-second polling timer (0 windows, 0 timers, 0 CPU when hidden and charge target is Off).
/// </summary>
internal sealed partial class BatteryHealthController : IBatteryHealthHost, IDisposable
{
    private readonly BatteryHealthModel _model;
    private readonly WinRtBatteryHealthDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueueTimer? _pollTimer;
    private BatteryHealthHudWindow? _window;
    private bool _disposed;

    public BatteryHealthController(
        IBatteryHealthStore store,
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _model = new BatteryHealthModel(store);
        _appearance = appearance;
        _setStatus = setStatus;

        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _pollTimer = queue.CreateTimer();
            _pollTimer.Interval = TimeSpan.FromMilliseconds(BatteryHealthMetrics.PollIntervalMs);
            _pollTimer.IsRepeating = true;
            _pollTimer.Tick += OnPollTick;
        }

        if (_model.ShouldPoll)
        {
            _model.Refresh(_driver, this);
        }
    }

    /// <summary>Toggles Battery Health HUD visibility.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsVisible)
        {
            HideHud();
        }
        else
        {
            ShowHud();
        }
    }

    /// <summary>Reads battery telemetry immediately and updates status/HUD.</summary>
    public void RefreshNow()
    {
        if (_disposed)
        {
            return;
        }
        _model.Refresh(_driver, this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Updates the charge-target alert threshold and persists it.</summary>
    public void SetChargeTarget(BatteryChargeTarget target)
    {
        if (_disposed)
        {
            return;
        }
        _model.SetChargeTarget(target, this);
        if (_model.ShouldPoll)
        {
            _model.Refresh(_driver, this);
        }
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Applies updated Flash appearance theme when the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void SetPollingActive(bool active)
    {
        if (_pollTimer is null || _disposed)
        {
            return;
        }
        if (active)
        {
            if (!_pollTimer.IsRunning)
            {
                _pollTimer.Start();
            }
        }
        else if (_pollTimer.IsRunning)
        {
            _pollTimer.Stop();
        }
    }

    /// <inheritdoc />
    public void RenderHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
        }
    }

    /// <inheritdoc />
    public void NotifyTargetReached(int currentPercent, int targetPercent)
    {
        if (_disposed)
        {
            return;
        }
        _setStatus(string.Format(
            CultureInfo.InvariantCulture,
            "Battery {0}% reached {1}% target - unplug to preserve battery",
            currentPercent,
            targetPercent));
        AppLog.Info(_model.FormatLogLine());
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _pollTimer?.Stop();
        _model.Shutdown(host: null);
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void ShowHud()
    {
        var window = EnsureWindow();
        _model.Show(this);
        _model.Refresh(_driver, this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void HideHud()
    {
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private BatteryHealthHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new BatteryHealthHudWindow(
            onRefresh: RefreshNow,
            onTargetChanged: SetChargeTarget,
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnPollTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed || !_model.ShouldPoll)
        {
            SetPollingActive(false);
            return;
        }
        _model.Refresh(_driver, this);
    }
}
