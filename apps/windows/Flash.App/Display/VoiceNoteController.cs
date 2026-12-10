using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="VoiceNoteModel"/>, <see cref="WinRtVoiceNoteDriver"/>, and the lazy HUD window.
/// Guarantees zero active microphone sessions, zero timers, zero windows, and zero CPU while idle or hidden,
/// and immediate recognizer teardown on stop, hide, Escape, or disposal.
/// </summary>
internal sealed partial class VoiceNoteController : IVoiceNoteHost, IDisposable
{
    private readonly VoiceNoteModel _model;
    private readonly WinRtVoiceNoteDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _queue;
    private VoiceNoteHudWindow? _window;
    private CancellationTokenSource? _opCts;
    private bool _disposed;

    public VoiceNoteController(
        IVoiceNoteStore store,
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _model = new VoiceNoteModel(store);
        _appearance = appearance;
        _setStatus = setStatus;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>Toggles Local Voice Note HUD visibility.</summary>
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

    /// <summary>Opens the HUD (if hidden) and toggles on-device dictation.</summary>
    public void ToggleDictation()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        if (_model.State == VoiceNoteState.Listening)
        {
            CancelOpCts();
            _ = RunStopAsync();
        }
        else
        {
            var cts = ResetOpCts();
            _ = RunStartAsync(cts.Token);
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
        CancelOpCts();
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
        DispatchStatusAndLog();
    }

    private void HideHud()
    {
        CancelOpCts();
        _window?.AppWindow.Hide();
        _ = RunHideAsync();
    }

    private VoiceNoteHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new VoiceNoteHudWindow(
            onToggleDictation: ToggleDictation,
            onCopyDraft: () =>
            {
                _ = _model.CopyDraft(_driver, this);
                DispatchStatusAndLog();
            },
            onSaveNote: () =>
            {
                _ = _model.SaveCurrentNote(DateTimeOffset.UtcNow, this);
                DispatchStatusAndLog();
            },
            onExportMd: TriggerExportMd,
            onClearAll: () =>
            {
                _model.ClearNotes(this);
                DispatchStatusAndLog();
            },
            onCopyNote: id =>
            {
                _ = _model.CopyNote(id, _driver, this);
                DispatchStatusAndLog();
            },
            onDeleteNote: id =>
            {
                _ = _model.DeleteNote(id, this);
                DispatchStatusAndLog();
            },
            onOpenPrivacy: () => _ = _driver.OpenPrivacySettings(),
            onHide: HideHud);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private async Task RunStartAsync(CancellationToken ct)
    {
        _ = await _model.StartListeningAsync(_driver, this, ct).ConfigureAwait(false);
        if (!_disposed && !ct.IsCancellationRequested)
        {
            DispatchStatusAndLog();
        }
    }

    private async Task RunStopAsync()
    {
        await _model.StopListeningAsync(_driver, this).ConfigureAwait(false);
        if (!_disposed)
        {
            DispatchStatusAndLog();
        }
    }

    private async Task RunHideAsync()
    {
        await _model.HideAsync(_driver, this).ConfigureAwait(false);
        if (!_disposed)
        {
            DispatchStatusAndLog();
        }
    }

    private void TriggerExportMd()
    {
        if (_disposed)
        {
            return;
        }
        var dir = Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
        if (string.IsNullOrWhiteSpace(dir))
        {
            dir = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        }
        var cts = ResetOpCts();
        _ = RunExportMdAsync(dir, cts.Token);
    }

    private async Task RunExportMdAsync(string dir, CancellationToken ct)
    {
        _ = await _model.ExportMarkdownAsync(dir, _driver, DateTimeOffset.Now, this, ct: ct).ConfigureAwait(false);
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

    private CancellationTokenSource ResetOpCts()
    {
        CancelOpCts();
        var cts = new CancellationTokenSource();
        _opCts = cts;
        return cts;
    }

    private void CancelOpCts()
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
