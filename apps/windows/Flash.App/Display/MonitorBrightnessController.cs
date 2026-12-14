using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="MonitorBrightnessModel"/>, <see cref="Win32MonitorBrightnessDriver"/>, and the lazy HUD window.
/// Runs blocking DDC/CI enumeration and writes off the UI thread while keeping dimmer windows on the UI thread.
/// </summary>
internal sealed partial class MonitorBrightnessController : IMonitorBrightnessHost, IDisposable
{
    private readonly MonitorBrightnessModel _model;
    private readonly Win32MonitorBrightnessDriver _driver = new();
    private readonly AsyncDdcDriverAdapter _asyncDriver;
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private MonitorBrightnessHudWindow? _window;
    private long _refreshGeneration;
    private bool _disposed;

    public MonitorBrightnessController(
        IMonitorBrightnessStore store,
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _model = new MonitorBrightnessModel(store);
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
        _asyncDriver = new AsyncDdcDriverAdapter(_driver);
    }

    /// <summary>Toggles Monitor Brightness HUD visibility.</summary>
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

    /// <summary>Resets all displays to 100% brightness and closes all dimmer windows.</summary>
    public void ResetAll()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.Displays.Count == 0)
        {
            TriggerRefreshAsync(afterRefresh: () =>
            {
                _ = _model.ResetAll(_asyncDriver, this);
                _setStatus(_model.FormatSummary());
                AppLog.Info(_model.FormatLogLine());
            });
            return;
        }
        _ = _model.ResetAll(_asyncDriver, this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Applies a named brightness profile preset.</summary>
    public void ApplyPreset(MonitorBrightnessPreset preset)
    {
        if (_disposed)
        {
            return;
        }
        if (_model.Displays.Count == 0)
        {
            TriggerRefreshAsync(afterRefresh: () =>
            {
                _ = _model.ApplyPreset(preset, _asyncDriver, this);
                _setStatus(_model.FormatSummary());
                AppLog.Info(_model.FormatLogLine());
            });
            return;
        }
        _ = _model.ApplyPreset(preset, _asyncDriver, this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Applies a quick percent preset to the selected display, or to all when Sync All is on.</summary>
    public void ApplyPercent(int percent)
    {
        if (_disposed)
        {
            return;
        }
        if (_model.Displays.Count == 0)
        {
            TriggerRefreshAsync(afterRefresh: () => FinishPercent(percent));
            return;
        }
        FinishPercent(percent);
    }

    /// <summary>Steps the selected display (or all when Sync All is on) one step up or down.</summary>
    public void Step(int direction)
    {
        if (_disposed || _model.Displays.Count == 0)
        {
            return;
        }
        _ = _model.Step(direction, _asyncDriver, this);
        AppLog.Info(_model.FormatLogLine());
    }

    private void FinishPercent(int percent)
    {
        _ = _model.ApplyPercent(percent, _asyncDriver, this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Handles display hotplug (<c>WM_DISPLAYCHANGE</c>) by clearing stale dimmers and re-enumerating monitors.</summary>
    public void OnDisplayChanged()
    {
        if (_disposed)
        {
            return;
        }
        _driver.ClearAllDimmers();
        if (_model.IsVisible || _model.Displays.Count > 0)
        {
            TriggerRefreshAsync();
        }
    }

    /// <summary>Applies updated Flash appearance theme when the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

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
        Interlocked.Increment(ref _refreshGeneration);
        _model.Shutdown(_driver);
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
        TriggerRefreshAsync();
    }

    private void HideHud()
    {
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void TriggerRefreshAsync(Action? afterRefresh = null)
    {
        var gen = Interlocked.Increment(ref _refreshGeneration);
        _ = RunRefreshAsync(gen, afterRefresh);
    }

    private async Task RunRefreshAsync(long generation, Action? afterRefresh)
    {
        IReadOnlyList<MonitorDisplayInfo> displays;
        try
        {
            displays = await Task.Run(_driver.EnumerateDisplays).ConfigureAwait(false);
        }
        catch
        {
            displays = [];
        }

        if (_disposed || Volatile.Read(ref _refreshGeneration) != generation)
        {
            return;
        }

        void ApplyOnUi()
        {
            if (_disposed || Volatile.Read(ref _refreshGeneration) != generation)
            {
                return;
            }
            _model.ApplyEnumeratedDisplays(displays, _asyncDriver, this);
            afterRefresh?.Invoke();
            _setStatus(_model.FormatSummary());
            AppLog.Info(_model.FormatLogLine());
        }

        if (_queue is not null && !_queue.HasThreadAccess)
        {
            _ = _queue.TryEnqueue(ApplyOnUi);
        }
        else
        {
            ApplyOnUi();
        }
    }

    private MonitorBrightnessHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new MonitorBrightnessHudWindow(
            onToggleSync: () =>
            {
                _model.ToggleSyncAll(this);
                AppLog.Info(_model.FormatLogLine());
            },
            onResetAll: ResetAll,
            onApplyPercent: ApplyPercent,
            onStep: Step,
            onMoveSelection: delta => _model.MoveSelection(delta, this),
            onAdjustSelected: delta =>
            {
                _ = _model.AdjustSelected(delta, _asyncDriver, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onSetDisplayBrightness: (key, pct) => _ = _model.SetDisplayBrightness(key, pct, _asyncDriver, this),
            onRefresh: () => TriggerRefreshAsync(),
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    /// <summary>
    /// Offloads blocking hardware DDC/CI brightness writes to the thread pool while keeping
    /// Win32 dimmer window operations on the UI thread.
    /// </summary>
    private sealed class AsyncDdcDriverAdapter(Win32MonitorBrightnessDriver inner) : IMonitorBrightnessDriver
    {
        public IReadOnlyList<MonitorDisplayInfo> EnumerateDisplays() => inner.EnumerateDisplays();

        public bool ApplyBrightness(MonitorDisplayInfo display, int brightnessPercent)
        {
            if (display.Backend == MonitorBrightnessBackend.HardwareDdc)
            {
                _ = Task.Run(() =>
                {
                    try
                    {
                        _ = inner.ApplyBrightness(display, brightnessPercent);
                    }
                    catch
                    {
                        // Ignore transient DDC/CI I2C errors.
                    }
                });
                return true;
            }
            return inner.ApplyBrightness(display, brightnessPercent);
        }

        public void ClearAllDimmers() => inner.ClearAllDimmers();
    }
}
