using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="VisualSwitcherModel"/>, <see cref="Win32VisualSwitcherDriver"/>, and the lazy overlay window.
/// Zero windows, zero timers, zero DWM thumbnail handles, and zero CPU while hidden.
/// </summary>
internal sealed partial class VisualSwitcherController : IVisualSwitcherHost, IDisposable
{
    private readonly VisualSwitcherModel _model = new();
    private readonly Win32VisualSwitcherDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private VisualSwitcherOverlayWindow? _window;
    private bool _disposed;

    public VisualSwitcherController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
    }

    /// <summary>Toggles Visual Window Switcher overlay visibility.</summary>
    public void ToggleOverlay()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsVisible)
        {
            CloseOverlay();
        }
        else
        {
            OpenOverlay();
        }
    }

    /// <summary>Opens the overlay pre-selected on the previous window (Alt-Tab behavior).</summary>
    public void OpenNextWindow()
    {
        if (_disposed)
        {
            return;
        }
        if (!_model.IsVisible)
        {
            OpenOverlay();
        }
        else
        {
            _model.MoveSelection(VisualSwitcherDirection.Next, host: this);
        }
    }

    /// <summary>Applies updated Flash appearance theme when the overlay window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void RenderOverlay()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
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
        _model.Shutdown(_driver);
        _driver.Dispose();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void OpenOverlay()
    {
        var window = EnsureWindow();
        _model.Open(_driver, window.Hwnd, this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        window.FocusSearch();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void CloseOverlay()
    {
        _model.Close(_driver, this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private VisualSwitcherOverlayWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new VisualSwitcherOverlayWindow(
            onQueryChanged: q => _model.SetQuery(q, this),
            onMove: dir => _model.MoveSelection(dir, host: this),
            onQuickDigit: OnQuickDigit,
            onActivateAt: OnActivateAt,
            onActivateSelected: OnActivateSelected,
            onClose: CloseOverlay,
            onSyncThumbnails: OnSyncThumbnails);
        _window.ApplyAppearance(_appearance());
        return _window;
    }

    private void OnQuickDigit(int digit)
    {
        if (_disposed)
        {
            return;
        }
        if (_model.SelectQuickDigit(digit, this))
        {
            OnActivateSelected();
        }
    }

    private void OnActivateSelected()
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.ActivateSelected(_driver, this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void OnActivateAt(int index)
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.ActivateAt(index, _driver, this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void OnSyncThumbnails(nint hostHwnd, IReadOnlyList<ThumbnailPlacement> placements)
    {
        if (_disposed || !_model.IsVisible)
        {
            _driver.ClearThumbnails();
            return;
        }
        _driver.SyncThumbnails(hostHwnd, placements);
    }
}
