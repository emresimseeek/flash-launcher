using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="TrayOrganizerModel"/>, the lazy Organizer HUD window, the lazy docked strip window,
/// and the one-shot auto-rehide timer (0 windows, 0 timers, 0 CPU when disabled).
/// </summary>
internal sealed partial class TrayOrganizerController : ITrayOrganizerHost, IDisposable
{
    private readonly TrayOrganizerModel _model;
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly Action<TrayQuickToolKind> _launchTool;
    private readonly DispatcherQueueTimer? _rehideTimer;
    private TrayOrganizerHudWindow? _hudWindow;
    private TrayOrganizerStripWindow? _stripWindow;
    private bool _disposed;

    public TrayOrganizerController(
        ITrayOrganizerStore store,
        Func<string?> appearance,
        Action<string?> setStatus,
        Action<TrayQuickToolKind> launchTool)
    {
        _model = new TrayOrganizerModel(store);
        _appearance = appearance;
        _setStatus = setStatus;
        _launchTool = launchTool;

        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _rehideTimer = queue.CreateTimer();
            _rehideTimer.IsRepeating = false;
            _rehideTimer.Tick += OnAutoRehideTick;
        }

        if (_model.IsEnabled)
        {
            SetStripVisible(true);
            RenderAll();
        }
    }

    /// <summary>Toggles the Organizer configuration HUD window.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsHudVisible)
        {
            HideHud();
        }
        else
        {
            ShowHud();
        }
    }

    /// <summary>Enables or disables the docked quick-tools strip.</summary>
    public void ToggleStripEnabled()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsEnabled && _stripWindow is null)
        {
            SetStripVisible(true);
            RenderAll();
        }
        else
        {
            _model.SetEnabled(!_model.IsEnabled, this);
        }
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Expands or collapses the docked quick-tools strip.</summary>
    public void ToggleExpandCollapse()
    {
        if (_disposed)
        {
            return;
        }
        _model.ToggleExpandCollapse(this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Applies updated Flash appearance theme to any open HUD or strip window.</summary>
    public void ApplyAppearance(string? appearance)
    {
        _hudWindow?.ApplyAppearance(appearance);
        _stripWindow?.ApplyAppearance(appearance);
    }

    /// <inheritdoc />
    public void SetStripVisible(bool visible)
    {
        if (_disposed)
        {
            return;
        }
        if (visible)
        {
            var strip = EnsureStripWindow();
            strip.Render(_model);
            strip.AppWindow.Show(activateWindow: false);
        }
        else
        {
            var strip = _stripWindow;
            _stripWindow = null;
            strip?.ForceClose();
        }
    }

    /// <inheritdoc />
    public void SetAutoRehideTimer(int? seconds)
    {
        if (_rehideTimer is null || _disposed)
        {
            return;
        }
        _rehideTimer.Stop();
        if (seconds is > 0)
        {
            _rehideTimer.Interval = TimeSpan.FromSeconds(seconds.Value);
            _rehideTimer.Start();
        }
    }

    /// <inheritdoc />
    public void RenderAll()
    {
        if (_disposed)
        {
            return;
        }
        _hudWindow?.Render(_model);
        if (_model.IsEnabled)
        {
            _stripWindow?.Render(_model);
        }
    }

    /// <inheritdoc />
    public void LaunchTool(TrayQuickToolKind tool)
    {
        if (!_disposed)
        {
            _launchTool(tool);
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
        _rehideTimer?.Stop();
        _model.Shutdown(host: null);

        var strip = _stripWindow;
        _stripWindow = null;
        strip?.ForceClose();

        var hud = _hudWindow;
        _hudWindow = null;
        hud?.ForceClose();
    }

    private void ShowHud()
    {
        var window = EnsureHudWindow();
        _model.ShowHud(this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void HideHud()
    {
        _model.HideHud(this);
        _hudWindow?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private TrayOrganizerHudWindow EnsureHudWindow()
    {
        if (_hudWindow is not null)
        {
            return _hudWindow;
        }
        _hudWindow = new TrayOrganizerHudWindow(
            onToggleEnabled: ToggleStripEnabled,
            onToggleExpand: ToggleExpandCollapse,
            onSetAutoRehide: interval =>
            {
                _model.SetAutoRehide(interval, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onSetDockEdge: edge =>
            {
                _model.SetDockEdge(edge, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onTogglePinned: tool =>
            {
                _ = _model.TogglePinnedTool(tool, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onLaunchTool: tool =>
            {
                _model.InvokePinnedTool(tool, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onHide: HideHud);
        _hudWindow.ApplyAppearance(_appearance());
        return _hudWindow;
    }

    private TrayOrganizerStripWindow EnsureStripWindow()
    {
        if (_stripWindow is not null)
        {
            return _stripWindow;
        }
        _stripWindow = new TrayOrganizerStripWindow(
            onToggleExpand: ToggleExpandCollapse,
            onLaunchTool: tool =>
            {
                _model.InvokePinnedTool(tool, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onOpenOrganizer: ShowHud);
        _stripWindow.ApplyAppearance(_appearance());
        return _stripWindow;
    }

    private void OnAutoRehideTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed)
        {
            return;
        }
        _model.OnAutoRehideElapsed(this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }
}
