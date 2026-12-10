using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="ScrollStitcherModel"/>, <see cref="WinRtScrollStitcherDriver"/>, and the lazy HUD window.
/// Zero windows, zero timers, and zero background work while hidden; frees all pixel buffers on disposal.
/// </summary>
internal sealed partial class ScrollStitcherController : IScrollStitcherHost, IDisposable
{
    private readonly ScrollStitcherModel _model = new();
    private readonly WinRtScrollStitcherDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private ScrollStitcherHudWindow? _window;
    private CancellationTokenSource? _opCts;
    private bool _disposed;

    public ScrollStitcherController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>Toggles Scrolling Capture Stitcher HUD visibility.</summary>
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

    /// <summary>Opens the HUD (if hidden) and pastes an image frame from the clipboard.</summary>
    public void PasteFromClipboard()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        TriggerPasteClipboard();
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
        CancelActiveOp();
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
        CancelActiveOp();
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private ScrollStitcherHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new ScrollStitcherHudWindow(
            onPasteClipboard: TriggerPasteClipboard,
            onAddFiles: TriggerAddFiles,
            onMoveFrame: (idx, delta) =>
            {
                _ = _model.MoveFrame(idx, delta, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onRemoveFrame: idx =>
            {
                _ = _model.RemoveFrame(idx, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onNudgeOverlap: (idx, deltaPx) =>
            {
                _ = _model.NudgeOverlap(idx, deltaPx, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onAdjustSticky: (dh, df) =>
            {
                _model.SetStickyMargins(_model.StickyHeaderPx + dh, _model.StickyFooterPx + df, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onCopyPng: TriggerCopyPng,
            onSavePng: TriggerSavePng,
            onClear: () =>
            {
                _model.Clear(this);
                _setStatus(_model.FormatSummary());
                AppLog.Info(_model.FormatLogLine());
            },
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void TriggerPasteClipboard()
    {
        if (_disposed)
        {
            return;
        }
        var cts = ResetActiveOp();
        _ = RunPasteAsync(cts.Token);
    }

    private async Task RunPasteAsync(CancellationToken ct)
    {
        try
        {
            var buffer = await _driver.ReadClipboardImageAsync(ct).ConfigureAwait(false);
            if (_disposed || ct.IsCancellationRequested)
            {
                return;
            }
            await RunOnUiAsync(() =>
            {
                if (_disposed || ct.IsCancellationRequested)
                {
                    return;
                }
                if (buffer is null)
                {
                    _ = _model.AddFrame(null, this);
                }
                else
                {
                    _ = _model.AddFrame(buffer, this);
                }
                DispatchStatusAndLog();
            }).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            // Ignore cancellation on hide/dispose.
        }
    }

    private void TriggerAddFiles(IReadOnlyList<string> paths)
    {
        if (_disposed || paths.Count == 0)
        {
            return;
        }
        var cts = ResetActiveOp();
        _ = RunAddFilesAsync(paths, cts.Token);
    }

    private async Task RunAddFilesAsync(IReadOnlyList<string> paths, CancellationToken ct)
    {
        try
        {
            for (var i = 0; i < paths.Count; i++)
            {
                ct.ThrowIfCancellationRequested();
                var path = paths[i];
                if (!ScrollStitcherModel.ValidateImagePath(path))
                {
                    continue;
                }
                var buffer = await _driver.LoadImageFileAsync(path.Trim().Trim('"'), ct).ConfigureAwait(false);
                if (_disposed || ct.IsCancellationRequested)
                {
                    return;
                }
                await RunOnUiAsync(() =>
                {
                    if (!_disposed && !ct.IsCancellationRequested)
                    {
                        _ = _model.AddFrame(buffer, this);
                    }
                }).ConfigureAwait(false);
            }
            if (!_disposed && !ct.IsCancellationRequested)
            {
                DispatchStatusAndLog();
            }
        }
        catch (OperationCanceledException)
        {
            // Ignore cancellation on hide/dispose.
        }
    }

    private void TriggerCopyPng()
    {
        if (_disposed)
        {
            return;
        }
        var output = _model.BuildStitchedOutput();
        if (output is null)
        {
            _ = _model.CopyStitchedAsync(_driver, this);
            DispatchStatusAndLog();
            return;
        }
        var cts = ResetActiveOp();
        _ = RunCopyPngAsync(output.Buffer, cts.Token);
    }

    private async Task RunCopyPngAsync(ScrollFrameBuffer buffer, CancellationToken ct)
    {
        try
        {
            _ = await _driver.CopyPngToClipboardAsync(buffer, ct).ConfigureAwait(false);
            if (!_disposed && !ct.IsCancellationRequested)
            {
                DispatchStatusAndLog();
            }
        }
        catch (OperationCanceledException)
        {
            // Ignore cancellation.
        }
    }

    private void TriggerSavePng()
    {
        if (_disposed)
        {
            return;
        }
        var dir = Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
        if (string.IsNullOrWhiteSpace(dir))
        {
            dir = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        }
        var output = _model.BuildStitchedOutput();
        if (output is null || string.IsNullOrWhiteSpace(dir))
        {
            return;
        }
        var outPath = ScrollStitcherEngine.BuildNonOverwritingPngPath(dir, DateTimeOffset.Now);
        var cts = ResetActiveOp();
        _ = RunSavePngAsync(output.Buffer, outPath, cts.Token);
    }

    private async Task RunSavePngAsync(ScrollFrameBuffer buffer, string outPath, CancellationToken ct)
    {
        try
        {
            _ = await _driver.SavePngFileAsync(buffer, outPath, ct).ConfigureAwait(false);
            if (!_disposed && !ct.IsCancellationRequested)
            {
                DispatchStatusAndLog();
            }
        }
        catch (OperationCanceledException)
        {
            // Ignore cancellation.
        }
    }

    private Task RunOnUiAsync(Action action)
    {
        if (_queue is null || _queue.HasThreadAccess)
        {
            action();
            return Task.CompletedTask;
        }
        var tcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!_queue.TryEnqueue(() =>
        {
            try
            {
                action();
                tcs.TrySetResult();
            }
            catch (Exception ex)
            {
                tcs.TrySetException(ex);
            }
        }))
        {
            tcs.TrySetResult();
        }
        return tcs.Task;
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

    private CancellationTokenSource ResetActiveOp()
    {
        CancelActiveOp();
        var cts = new CancellationTokenSource();
        _opCts = cts;
        return cts;
    }

    private void CancelActiveOp()
    {
        var prev = Interlocked.Exchange(ref _opCts, null);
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
