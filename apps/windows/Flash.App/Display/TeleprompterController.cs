using System.Diagnostics;
using Flash.App.Settings;
using Flash.Kit.Display;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>Owns <see cref="TeleprompterModel"/>, the lazy HUD window, and the zero-when-idle scroll timer.</summary>
internal sealed partial class TeleprompterController : ITeleprompterDriver, IDisposable
{
    private readonly TeleprompterModel _model = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly Action<Action<ScriptRead, string?>> _readClipboard;
    private readonly DispatcherQueueTimer? _timer;
    private TeleprompterHudWindow? _window;
    private bool _isVisible;
    private bool _disposed;

    /// <param name="appearance">The current theme.</param>
    /// <param name="setStatus">Shows a status line.</param>
    /// <param name="readClipboard">Reads the script on the clipboard thread and answers on the UI thread.</param>
    public TeleprompterController(Func<string?> appearance, Action<string?> setStatus, Action<Action<ScriptRead, string?>> readClipboard)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _readClipboard = readClipboard;
        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _timer = queue.CreateTimer();
            _timer.Interval = TimeSpan.FromMilliseconds(TeleprompterMetrics.TickIntervalMs);
            _timer.IsRepeating = true;
            _timer.Tick += OnTick;
        }
    }

    /// <summary>Current privacy-safe status line.</summary>
    public string Summary => _model.FormatStatus();

    /// <summary>Toggles HUD visibility, pausing and stopping the timer whenever hidden.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_isVisible)
        {
            _model.Pause(this);
            HideHud();
        }
        else
        {
            ShowHud();
        }
        _setStatus(_model.FormatStatus());
    }

    /// <summary>Loads the clipboard's plain text into the teleprompter and shows the HUD; a marked, ignored,
    /// empty or busy clipboard loads nothing and only says why.</summary>
    public void PasteScriptFromClipboard()
    {
        if (_disposed)
        {
            return;
        }
        _readClipboard((read, text) =>
        {
            if (_disposed)
            {
                return;
            }
            if (read != ScriptRead.Loaded || text is null)
            {
                _setStatus(TeleprompterClipboard.Line(read));
                return;
            }
            _model.LoadScript(text, this);
            ShowHud();
            _setStatus(_model.FormatStatus());
        });
    }

    /// <summary>Applies updated appearance theme if the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void ShowHud()
    {
        if (_disposed)
        {
            return;
        }
        var window = EnsureWindow();
        window.Render(_model);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _isVisible = true;
    }

    /// <inheritdoc />
    public void UpdateHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
        }
    }

    /// <inheritdoc />
    public void HideHud()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
    }

    /// <inheritdoc />
    public void SetTicking(bool active)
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
        _isVisible = false;
        window?.ForceClose();
    }

    private TeleprompterHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new TeleprompterHudWindow(_appearance());
        created.PlayPauseRequested += () =>
        {
            _ = _model.TogglePlayPause(NowMs(), this);
            _setStatus(_model.FormatStatus());
        };
        created.SpeedDeltaRequested += delta => _ = _model.AdjustSpeed(delta, this);
        created.FontSizeDeltaRequested += delta => _ = _model.AdjustFontSize(delta, this);
        created.ResetRequested += () =>
        {
            _model.ResetToTop(this);
            _setStatus(_model.FormatStatus());
        };
        created.PasteScriptRequested += PasteScriptFromClipboard;
        created.HideRequested += () =>
        {
            _model.Pause(this);
            HideHud();
            _setStatus(_model.FormatStatus());
        };
        created.LayoutMeasured += (contentHeight, viewportHeight) =>
            _model.UpdateLayout(contentHeight, viewportHeight);
        _window = created;
        return created;
    }

    private void OnTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed)
        {
            sender.Stop();
            return;
        }
        _ = _model.Tick(NowMs(), this);
        if (_model.JustFinished)
        {
            _setStatus(_model.FormatStatus());
        }
    }

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;
}
