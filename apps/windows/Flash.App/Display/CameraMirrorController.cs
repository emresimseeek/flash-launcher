using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.Graphics.Imaging;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="CameraMirrorModel"/>, <see cref="WinRtCameraMirrorDriver"/>, and the lazy HUD window.
/// Guarantees zero windows, zero camera sessions, zero timers, and zero CPU while hidden, and immediate
/// camera teardown on hide, Escape, or disposal so the hardware LED turns off right away.
/// </summary>
internal sealed partial class CameraMirrorController : ICameraMirrorHost, IDisposable
{
    private readonly CameraMirrorModel _model = new();
    private readonly WinRtCameraMirrorDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private CameraMirrorHudWindow? _window;
    private CancellationTokenSource? _sessionCts;
    private bool _disposed;

    public CameraMirrorController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
        _driver.FrameReady += OnFrameReady;
    }

    /// <summary>Toggles Camera Mirror HUD visibility and live camera session.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsVisible)
        {
            CloseHud();
        }
        else
        {
            OpenHud();
        }
    }

    /// <summary>Flips horizontal mirroring.</summary>
    public void ToggleMirror()
    {
        if (_disposed)
        {
            return;
        }
        _model.ToggleMirror(this);
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Cycles between RoundedRect and Circle preview shapes.</summary>
    public void CycleShape()
    {
        if (_disposed)
        {
            return;
        }
        _model.CycleShape(this);
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Toggles the soft ring-light illumination frame.</summary>
    public void ToggleRingLight()
    {
        if (_disposed)
        {
            return;
        }
        _model.ToggleRingLight(this);
        AppLog.Info(_model.FormatLogLine());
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
        _driver.FrameReady -= OnFrameReady;
        CancelSessionCts();
        _driver.Dispose();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void OpenHud()
    {
        var window = EnsureWindow();
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);

        CancelSessionCts();
        var cts = new CancellationTokenSource();
        _sessionCts = cts;
        _ = RunOpenAsync(cts.Token);
    }

    private void CloseHud()
    {
        CancelSessionCts();
        _window?.AppWindow.Hide();
        _ = RunCloseAsync();
    }

    private async Task RunOpenAsync(CancellationToken ct)
    {
        await _model.OpenAsync(_driver, this, ct).ConfigureAwait(false);
        if (_disposed)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private async Task RunCloseAsync()
    {
        await _model.CloseAsync(_driver, this).ConfigureAwait(false);
        if (_disposed)
        {
            return;
        }
        DispatchStatusAndLog();
    }

    private CameraMirrorHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new CameraMirrorHudWindow(
            onToggleMirror: ToggleMirror,
            onCycleShape: CycleShape,
            onCycleSize: () =>
            {
                if (!_disposed)
                {
                    _model.CycleSize(this);
                    AppLog.Info(_model.FormatLogLine());
                }
            },
            onToggleRingLight: ToggleRingLight,
            onOpenPrivacy: () => _ = _driver.OpenPrivacySettings(),
            onClose: CloseHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnFrameReady(SoftwareBitmap bitmap)
    {
        if (_disposed || !_model.IsVisible || _window is null || _queue is null)
        {
            bitmap.Dispose();
            return;
        }

        if (!_queue.TryEnqueue(() =>
            {
                if (_disposed || !_model.IsVisible || _window is null)
                {
                    bitmap.Dispose();
                    return;
                }
                _ = _window.PresentFrameAsync(bitmap);
            }))
        {
            bitmap.Dispose();
        }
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

    private void CancelSessionCts()
    {
        var prev = Interlocked.Exchange(ref _sessionCts, null);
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
