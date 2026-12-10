using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="BluetoothHudModel"/>, <see cref="WinRtBluetoothAudioDriver"/>, the lazy HUD window,
/// and the visibility-scoped refresh timer (0 windows, 0 timers, 0 scans, 0 CPU while hidden).
/// </summary>
internal sealed partial class BluetoothHudController : IBluetoothHudHost, IDisposable
{
    private readonly BluetoothHudModel _model = new();
    private readonly WinRtBluetoothAudioDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private readonly DispatcherQueueTimer? _pollTimer;
    private BluetoothHudWindow? _window;
    private CancellationTokenSource? _scanCts;
    private bool _disposed;

    public BluetoothHudController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();

        if (_queue is not null)
        {
            _pollTimer = _queue.CreateTimer();
            _pollTimer.Interval = TimeSpan.FromMilliseconds(BluetoothHudMetrics.VisiblePollIntervalMs);
            _pollTimer.IsRepeating = true;
            _pollTimer.Tick += OnPollTick;
        }
    }

    /// <summary>Toggles Bluetooth Audio HUD visibility.</summary>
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

    /// <summary>Opens the HUD (if hidden) and triggers an immediate paired-device refresh.</summary>
    public void RefreshNow()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            ShowHud();
            return;
        }
        TriggerRefresh();
    }

    /// <summary>Opens the HUD filtered to Audio devices only.</summary>
    public void ShowAudioOnly()
    {
        if (_disposed)
        {
            return;
        }
        _model.SetFilter(BluetoothDeviceFilter.Audio, this);
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        else
        {
            RenderHud();
            AppLog.Info(_model.FormatLogLine());
        }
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
        if (_disposed || _window is null)
        {
            return;
        }
        if (_queue is not null && !_queue.HasThreadAccess)
        {
            _ = _queue.TryEnqueue(() =>
            {
                if (!_disposed)
                {
                    _window?.Render(_model);
                }
            });
            return;
        }
        _window.Render(_model);
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        CancelInFlightScan();
        _pollTimer?.Stop();
        _model.Shutdown(host: null);
        _driver.Dispose();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void ShowHud()
    {
        var window = EnsureWindow();
        _model.Show(this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
        TriggerRefresh();
    }

    private void HideHud()
    {
        CancelInFlightScan();
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private BluetoothHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new BluetoothHudWindow(
            onRefresh: TriggerRefresh,
            onFilter: OnFilterChanged,
            onToggleConnection: TriggerToggleConnection,
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnFilterChanged(BluetoothDeviceFilter filter)
    {
        if (_disposed)
        {
            return;
        }
        _model.SetFilter(filter, this);
        AppLog.Info(_model.FormatLogLine());
    }

    private void OnPollTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed || !_model.IsVisible || _model.IsBusy)
        {
            return;
        }
        TriggerRefresh();
    }

    private void TriggerRefresh()
    {
        if (_disposed || !_model.IsVisible)
        {
            return;
        }
        CancelInFlightScan();
        var cts = new CancellationTokenSource();
        _scanCts = cts;
        _ = RunRefreshAsync(cts.Token);
    }

    private async Task RunRefreshAsync(CancellationToken ct)
    {
        await _model.RefreshAsync(_driver, this, ct).ConfigureAwait(false);
        if (_disposed || ct.IsCancellationRequested)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private void TriggerToggleConnection(string deviceId)
    {
        if (_disposed || !_model.IsVisible || string.IsNullOrWhiteSpace(deviceId))
        {
            return;
        }
        CancelInFlightScan();
        var cts = new CancellationTokenSource();
        _scanCts = cts;
        _ = RunToggleConnectionAsync(deviceId, cts.Token);
    }

    private async Task RunToggleConnectionAsync(string deviceId, CancellationToken ct)
    {
        var changed = await _model.ToggleConnectionAsync(deviceId, _driver, this, ct).ConfigureAwait(false);
        if (_disposed || ct.IsCancellationRequested)
        {
            return;
        }
        if (changed)
        {
            await _model.RefreshAsync(_driver, this, ct).ConfigureAwait(false);
        }
        if (_disposed || ct.IsCancellationRequested)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private void DispatchStatusAndLog()
    {
        var summary = _model.FormatSummary();
        var logLine = _model.FormatLogLine();
        if (_queue is not null && !_queue.HasThreadAccess)
        {
            _ = _queue.TryEnqueue(() =>
            {
                if (!_disposed)
                {
                    _setStatus(summary);
                    AppLog.Info(logLine);
                }
            });
            return;
        }
        _setStatus(summary);
        AppLog.Info(logLine);
    }

    private void CancelInFlightScan()
    {
        var prev = Interlocked.Exchange(ref _scanCts, null);
        if (prev is null)
        {
            return;
        }
        try
        {
            prev.Cancel();
        }
        catch
        {
            // Ignore cancellation races.
        }
        finally
        {
            prev.Dispose();
        }
    }
}
