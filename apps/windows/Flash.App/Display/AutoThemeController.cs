using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="AutoThemeModel"/>, the Win32 registry/wallpaper applier, the lazy HUD window,
/// and the schedule timer (active strictly when <c>Config.Enabled == true</c>; 0 timers when off).
/// </summary>
internal sealed partial class AutoThemeController : IAutoThemeDriver, IDisposable
{
    private readonly AutoThemeModel _model;
    private readonly Win32AutoThemeApplier _applier = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueueTimer? _timer;
    private AutoThemeHudWindow? _window;
    private bool _isVisible;
    private bool _disposed;

    public AutoThemeController(
        IAutoThemeStore store,
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _model = new AutoThemeModel(store);
        _appearance = appearance;
        _setStatus = setStatus;

        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _timer = queue.CreateTimer();
            _timer.Interval = TimeSpan.FromMilliseconds(AutoThemeMetrics.ScheduleTickIntervalMs);
            _timer.IsRepeating = true;
            _timer.Tick += OnScheduleTick;
        }

        if (_model.Config.Enabled && _model.Config.Mode != AutoThemeScheduleMode.Manual)
        {
            SetScheduleTicking(true);
            _ = _model.EvaluateAndApply(DateTimeOffset.UtcNow, this);
        }
    }

    /// <summary>Toggles Auto Theme HUD visibility.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_isVisible)
        {
            HideHud();
        }
        else
        {
            ShowHud();
        }
        var now = DateTimeOffset.UtcNow;
        _setStatus(_model.FormatSummary(now));
        AppLog.Info(_model.FormatLogLine(now));
    }

    /// <summary>Toggles automatic scheduled switching on or off.</summary>
    public void ToggleSchedule()
    {
        if (_disposed)
        {
            return;
        }
        var next = !_model.Config.Enabled;
        if (next && _model.Config.Mode == AutoThemeScheduleMode.Manual)
        {
            _model.SetMode(AutoThemeScheduleMode.Solar, this);
        }
        _model.SetEnabled(next, this);
        var now = DateTimeOffset.UtcNow;
        if (next)
        {
            _ = _model.EvaluateAndApply(now, this);
        }
        _setStatus(_model.FormatSummary(now));
        AppLog.Info(_model.FormatLogLine(now));
    }

    /// <summary>Applies Light or Dark appearance immediately.</summary>
    public void ApplyNow(AutoThemeAppearance target)
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.ApplyNow(target, this);
        var now = DateTimeOffset.UtcNow;
        _setStatus(_model.FormatSummary(now));
        AppLog.Info(_model.FormatLogLine(now));
    }

    /// <summary>Applies updated appearance theme if the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public bool ApplyAppearance(AutoThemeAppearance target, string? wallpaperPath) =>
        !_disposed && _applier.Apply(target, wallpaperPath);

    /// <inheritdoc />
    public void SetScheduleTicking(bool active)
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
    public void UpdateHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model, DateTimeOffset.UtcNow);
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

    private void ShowHud()
    {
        var window = EnsureWindow();
        window.Render(_model, DateTimeOffset.UtcNow);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _isVisible = true;
    }

    private void HideHud()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
    }

    private AutoThemeHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new AutoThemeHudWindow(_appearance());
        created.ModeSelected += mode =>
        {
            _model.SetMode(mode, this);
            var now = DateTimeOffset.UtcNow;
            if (_model.Config.Enabled)
            {
                _ = _model.EvaluateAndApply(now, this);
            }
            AppLog.Info(_model.FormatLogLine(now));
        };
        created.CitySelected += cityId =>
        {
            _model.SetCity(cityId, this);
            AppLog.Info(_model.FormatLogLine(DateTimeOffset.UtcNow));
        };
        created.WallpaperSelected += (target, path) =>
        {
            _ = _model.SetWallpaper(target, path, this);
            AppLog.Info(_model.FormatLogLine(DateTimeOffset.UtcNow));
        };
        created.ApplyNowRequested += ApplyNow;
        created.HideRequested += HideHud;
        _window = created;
        return created;
    }

    private void OnScheduleTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed || !_model.Config.Enabled)
        {
            sender.Stop();
            return;
        }
        var now = DateTimeOffset.UtcNow;
        if (_model.EvaluateAndApply(now, this))
        {
            _setStatus(_model.FormatSummary(now));
            AppLog.Info(_model.FormatLogLine(now));
        }
        else if (_isVisible)
        {
            UpdateHud();
        }
    }
}
