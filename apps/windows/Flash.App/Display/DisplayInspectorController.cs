using Flash.App.Settings;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>Owns <see cref="DisplayInspectorModel"/>, <see cref="Win32DisplayInspectorDriver"/>, and the lazy HUD window.</summary>
internal sealed partial class DisplayInspectorController : IDisposable
{
    private readonly DisplayInspectorModel _model = new();
    private readonly Win32DisplayInspectorDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyText;
    private readonly Action<string?> _setStatus;
    private DisplayInspectorHudWindow? _window;
    private bool _isVisible;
    private bool _disposed;

    public DisplayInspectorController(
        Func<string?> appearance,
        Action<string> copyText,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _copyText = copyText;
        _setStatus = setStatus;
    }

    /// <summary>Toggles the Display Inspector HUD window.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_isVisible)
        {
            HideHud();
            return;
        }
        var displays = _model.Refresh(_driver);
        var window = EnsureWindow();
        window.Render(displays);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _isVisible = true;
        _setStatus($"Display Inspector ({displays.Count})");
    }

    /// <summary>Teleports the active window to the next attached display.</summary>
    public void SendActiveToNextDisplay()
    {
        if (_disposed)
        {
            return;
        }
        var message = _model.TeleportActiveToNext(_driver);
        _setStatus(message);
    }

    /// <summary>Copies the full multi-monitor technical specification report to the clipboard.</summary>
    public void CopySpecs()
    {
        if (_disposed)
        {
            return;
        }
        var displays = _model.Refresh(_driver);
        _copyText(DisplayInspectorModel.FormatTechnicalReport(displays));
        _setStatus($"Copied specs for {displays.Count} display(s)");
    }

    /// <summary>Applies updated appearance theme if the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        var window = _window;
        _window = null;
        _isVisible = false;
        window?.ForceClose();
    }

    private void HideHud()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
    }

    private DisplayInspectorHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new DisplayInspectorHudWindow(_appearance());
        created.NextDisplayRequested += SendActiveToNextDisplay;
        created.CenterOnDisplayRequested += idx => _setStatus(_model.CenterActiveOnDisplay(idx, _driver));
        created.CopySpecsRequested += CopySpecs;
        created.RefreshRequested += () =>
        {
            var refreshed = _model.Refresh(_driver);
            created.Render(refreshed);
            _setStatus($"Refreshed {refreshed.Count} display(s)");
        };
        created.HideRequested += HideHud;
        _window = created;
        return created;
    }
}
