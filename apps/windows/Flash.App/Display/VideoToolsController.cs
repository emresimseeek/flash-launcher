using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="VideoToolsModel"/>, <see cref="WinRtVideoToolsDriver"/>, and the lazy HUD window.
/// Zero windows, zero timers, zero active transcoders, and zero CPU while hidden or idle.
/// </summary>
internal sealed partial class VideoToolsController : IVideoToolsHost, IDisposable
{
    private readonly VideoToolsModel _model = new();
    private readonly WinRtVideoToolsDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private VideoToolsHudWindow? _window;
    private CancellationTokenSource? _activeCts;
    private bool _disposed;

    public VideoToolsController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>Toggles Video Tools HUD visibility.</summary>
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

    /// <summary>Opens the HUD directly in the requested <paramref name="mode"/>.</summary>
    public void OpenInMode(VideoToolMode mode)
    {
        if (_disposed)
        {
            return;
        }
        _model.SetMode(mode, this);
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
        CancelActiveOperation();
        _model.Shutdown();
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
    }

    private void HideHud()
    {
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private VideoToolsHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new VideoToolsHudWindow(
            onInputPicked: OnInputPicked,
            onModeChanged: mode => _model.SetMode(mode, this),
            onPresetChanged: preset => _model.SetPreset(preset, this),
            onExportRequested: OnExportRequested,
            onCancelRequested: OnCancelRequested,
            onRevealRequested: OnRevealRequested,
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnInputPicked(string path)
    {
        if (_disposed || !_model.SetInput(path, durationSeconds: 0, host: this))
        {
            return;
        }
        CancelActiveOperation();
        var cts = new CancellationTokenSource();
        _activeCts = cts;
        _ = ProbeDurationAsync(path, cts.Token);
    }

    private async Task ProbeDurationAsync(string path, CancellationToken ct)
    {
        try
        {
            var probe = await _driver.ProbeAsync(path, ct).ConfigureAwait(false);
            if (_disposed || ct.IsCancellationRequested || probe is null)
            {
                return;
            }
            if (string.Equals(_model.InputPath, path, StringComparison.Ordinal))
            {
                _model.SetDuration(probe.DurationSeconds, this);
            }
        }
        catch (OperationCanceledException)
        {
            // Expected on cancel or new selection.
        }
    }

    private void OnExportRequested(double trimStart, double trimEnd)
    {
        if (_disposed || _model.State == VideoExportState.Running)
        {
            return;
        }
        if (_model.Mode == VideoToolMode.Trim && !_model.SetTrimRange(trimStart, trimEnd, this))
        {
            return;
        }
        CancelActiveOperation();
        var cts = new CancellationTokenSource();
        _activeCts = cts;
        _ = RunExportAsync(cts.Token);
    }

    private async Task RunExportAsync(CancellationToken ct)
    {
        _ = await _model.ExportAsync(_driver, this, ct: ct).ConfigureAwait(false);
        if (_disposed)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private void OnCancelRequested()
    {
        if (_disposed)
        {
            return;
        }
        CancelActiveOperation();
    }

    private void OnRevealRequested()
    {
        if (_disposed || string.IsNullOrWhiteSpace(_model.LastOutputPath))
        {
            return;
        }
        _ = _driver.RevealOutput(_model.LastOutputPath);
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

    private void CancelActiveOperation()
    {
        var prev = Interlocked.Exchange(ref _activeCts, null);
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
