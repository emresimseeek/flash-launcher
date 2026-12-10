using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="FileLocksmithModel"/>, <see cref="Win32FileLocksmithDriver"/>, and the lazy HUD window.
/// Zero windows, zero timers, zero background scans, and zero CPU while hidden.
/// </summary>
internal sealed partial class FileLocksmithController : IFileLocksmithHost, IDisposable
{
    private readonly FileLocksmithModel _model = new(forceConfirmGuardMs: 400);
    private readonly Win32FileLocksmithDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private FileLocksmithHudWindow? _window;
    private CancellationTokenSource? _scanCts;
    private bool _disposed;

    public FileLocksmithController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>Toggles File Locksmith HUD visibility.</summary>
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

    /// <summary>Re-scans the currently selected path if present, opening the HUD if hidden.</summary>
    public void RefreshScan()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        if (!string.IsNullOrWhiteSpace(_model.TargetPath))
        {
            TriggerScan(_model.TargetPath);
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
        CancelInFlightScan();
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
        CancelInFlightScan();
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private FileLocksmithHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new FileLocksmithHudWindow(
            onScanPath: TriggerScan,
            onRefresh: RefreshScan,
            onCloseApp: OnCloseApp,
            onForceEnd: OnForceEnd,
            onReveal: OnReveal,
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void TriggerScan(string path)
    {
        if (_disposed || string.IsNullOrWhiteSpace(path))
        {
            return;
        }
        CancelInFlightScan();
        var cts = new CancellationTokenSource();
        _scanCts = cts;
        _ = RunScanAsync(path, cts.Token);
    }

    private async Task RunScanAsync(string path, CancellationToken ct)
    {
        _ = await _model.ScanPathAsync(path, _driver, this, ct).ConfigureAwait(false);
        if (_disposed || ct.IsCancellationRequested)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private void OnCloseApp(int pid)
    {
        if (_disposed)
        {
            return;
        }
        var ok = _model.RequestCloseApp(pid, _driver, this);
        DispatchStatusAndLog();
        if (ok && !string.IsNullOrWhiteSpace(_model.TargetPath))
        {
            TriggerScan(_model.TargetPath);
        }
    }

    private void OnForceEnd(int pid)
    {
        if (_disposed)
        {
            return;
        }
        var ended = _model.RequestForceEnd(pid, _driver, this);
        DispatchStatusAndLog();
        if (ended && !string.IsNullOrWhiteSpace(_model.TargetPath))
        {
            TriggerScan(_model.TargetPath);
        }
    }

    private void OnReveal()
    {
        if (_disposed || string.IsNullOrWhiteSpace(_model.TargetPath))
        {
            return;
        }
        _ = _driver.RevealInExplorer(_model.TargetPath);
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
