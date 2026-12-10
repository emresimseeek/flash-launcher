using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="ScreenRecorderModel"/>, <see cref="Win32ScreenRecorderDriver"/>, the lazy HUD window,
/// and the recording timer (0 timers, 0 GDI handles, 0 windows, and 0 CPU when idle or hidden).
/// </summary>
internal sealed partial class ScreenRecorderController : IScreenRecorderHost, IDisposable
{
    private readonly ScreenRecorderModel _model = new();
    private readonly Win32ScreenRecorderDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private readonly DispatcherQueueTimer? _captureTimer;
    private ScreenRecorderHudWindow? _window;
    private CancellationTokenSource? _encodeCts;
    private int _captureInFlight;
    private bool _disposed;

    public ScreenRecorderController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();

        if (_queue is not null)
        {
            _captureTimer = _queue.CreateTimer();
            _captureTimer.IsRepeating = true;
            _captureTimer.Tick += OnCaptureTick;
        }
    }

    /// <summary>Toggles GIF Screen Recorder HUD visibility.</summary>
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

    /// <summary>Starts recording (or stops and saves if currently recording).</summary>
    public void ToggleRecording()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        if (_model.State == ScreenRecorderState.Countdown)
        {
            _model.CancelRecording(this);
            DispatchStatusAndLog();
            return;
        }
        if (_model.State == ScreenRecorderState.Recording)
        {
            TriggerStopAndSave();
            return;
        }
        if (_model.State == ScreenRecorderState.Encoding)
        {
            return;
        }
        _model.StartRecording(this);
        DispatchStatusAndLog();
    }

    /// <summary>Applies updated Flash appearance theme when the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Stops any active countdown or recording cleanly when the session locks or suspends.</summary>
    public void OnSessionLocked()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.State == ScreenRecorderState.Countdown)
        {
            _model.CancelRecording(this);
            DispatchStatusAndLog();
        }
        else if (_model.State == ScreenRecorderState.Recording)
        {
            if (_model.CapturedFrameCount > 0)
            {
                TriggerStopAndSave();
            }
            else
            {
                _model.CancelRecording(this);
                DispatchStatusAndLog();
            }
        }
    }

    /// <inheritdoc />
    public void SetCaptureTimer(int? intervalMs)
    {
        if (_captureTimer is null || _disposed)
        {
            return;
        }
        _captureTimer.Stop();
        if (intervalMs is > 0)
        {
            _captureTimer.Interval = TimeSpan.FromMilliseconds(intervalMs.Value);
            _captureTimer.Start();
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
        _captureTimer?.Stop();
        CancelEncodeCts();
        _model.Shutdown(host: null);
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void ShowHud()
    {
        var target = _driver.CaptureForegroundTargetHwnd();
        if (target != nint.Zero)
        {
            _driver.PreferredTargetHwnd = target;
        }
        var window = EnsureWindow();
        _model.Show(this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        DispatchStatusAndLog();
    }

    private void HideHud()
    {
        if (_model.State != ScreenRecorderState.Encoding)
        {
            CancelEncodeCts();
        }
        _model.Hide(this);
        _window?.AppWindow.Hide();
        DispatchStatusAndLog();
    }

    private ScreenRecorderHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new ScreenRecorderHudWindow(
            onSetRegion: region => _model.SetRegion(region, this),
            onSetFps: fps => _model.SetFps(fps, this),
            onSetDuration: dur => _model.SetMaxDuration(dur, this),
            onToggleCountdown: () => _model.ToggleCountdown(this),
            onToggleRecording: ToggleRecording,
            onRevealGif: () =>
            {
                if (!string.IsNullOrWhiteSpace(_model.LastSavedPath))
                {
                    _ = _driver.RevealFile(_model.LastSavedPath);
                }
            },
            onCopyPath: () =>
            {
                if (!string.IsNullOrWhiteSpace(_model.LastSavedPath))
                {
                    _ = _driver.CopyPathToClipboard(_model.LastSavedPath);
                }
            },
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnCaptureTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed)
        {
            _captureTimer?.Stop();
            return;
        }
        if (!_model.AdvanceCountdownOrReadyToCapture(this))
        {
            return;
        }
        if (Interlocked.CompareExchange(ref _captureInFlight, 1, 0) != 0)
        {
            return;
        }

        var region = _model.Region;
        var exclude = _window?.Hwnd ?? nint.Zero;
        var delayCs = Math.Max(2, 100 / _model.Fps);
        _ = CaptureFrameOffUiAsync(region, exclude, delayCs);
    }

    private async Task CaptureFrameOffUiAsync(ScreenRecorderRegion region, nint exclude, int delayCs)
    {
        GifFrame? frame = null;
        try
        {
            frame = await Task.Run(
                () => _driver.CaptureFrame(region, exclude, ScreenRecorderMetrics.MaxOutputWidth, delayCs))
                .ConfigureAwait(false);
        }
        catch
        {
            frame = null;
        }
        finally
        {
            Volatile.Write(ref _captureInFlight, 0);
        }

        if (_disposed)
        {
            return;
        }

        void ApplyOnUi()
        {
            if (_disposed)
            {
                return;
            }
            var hitCap = _model.AddCapturedFrame(frame, this);
            if (hitCap)
            {
                TriggerStopAndSave();
            }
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

    private void TriggerStopAndSave()
    {
        if (_disposed)
        {
            return;
        }
        var dir = Environment.GetFolderPath(Environment.SpecialFolder.MyVideos);
        if (string.IsNullOrWhiteSpace(dir))
        {
            dir = Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
        }
        if (string.IsNullOrWhiteSpace(dir))
        {
            dir = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        }

        CancelEncodeCts();
        var cts = new CancellationTokenSource();
        _encodeCts = cts;
        _ = RunStopAndSaveAsync(dir, cts.Token);
    }

    private async Task RunStopAndSaveAsync(string dir, CancellationToken ct)
    {
        _ = await _model.StopAndSaveAsync(dir, _driver, DateTimeOffset.Now, this, ct: ct).ConfigureAwait(false);
        if (!_disposed && !ct.IsCancellationRequested)
        {
            DispatchStatusAndLog();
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

    private void CancelEncodeCts()
    {
        var prev = Interlocked.Exchange(ref _encodeCts, null);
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
