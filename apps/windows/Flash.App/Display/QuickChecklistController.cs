using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;

namespace Flash.App.Display;

/// <summary>Owns <see cref="QuickChecklistModel"/> and the lazy WinUI 3 floating checklist HUD (0 timers, 0 CPU when closed).</summary>
internal sealed partial class QuickChecklistController : IQuickChecklistDriver, IDisposable
{
    private readonly QuickChecklistModel _model;
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyText;
    private readonly Action<string?> _setStatus;
    private QuickChecklistHudWindow? _window;
    private bool _disposed;

    public QuickChecklistController(
        IQuickChecklistStore store,
        Func<string?> appearance,
        Action<string> copyText,
        Action<string?> setStatus)
    {
        _model = new QuickChecklistModel(store);
        _appearance = appearance;
        _copyText = copyText;
        _setStatus = setStatus;
    }

    /// <summary>Toggles Quick Checklist HUD visibility.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.ToggleHud(this);
        _setStatus(_model.FormatHeader());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Copies the checklist as GitHub Flavored Markdown checkboxes.</summary>
    public void CopyMarkdown()
    {
        if (_disposed)
        {
            return;
        }
        var md = _model.ExportMarkdown();
        if (md.Length > 0)
        {
            _copyText(md);
            _setStatus($"Checklist \u00B7 Copied {_model.TotalCount} items as Markdown");
        }
        else
        {
            _setStatus("Checklist \u00B7 Empty");
        }
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Clears completed checklist items.</summary>
    public void ClearCompleted()
    {
        if (_disposed)
        {
            return;
        }
        var removed = _model.ClearCompleted(this);
        _setStatus(removed > 0
            ? $"Checklist \u00B7 Cleared {removed} completed"
            : _model.FormatHeader());
        AppLog.Info(_model.FormatLogLine());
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
    public void HideHud() => _window?.AppWindow.Hide();

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _model.Shutdown(driver: null);
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private QuickChecklistHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new QuickChecklistHudWindow(_appearance());
        created.AddItemRequested += text =>
        {
            _ = _model.Add(text, this);
            AppLog.Info(_model.FormatLogLine());
        };
        created.ToggleItemRequested += id =>
        {
            _ = _model.Toggle(id, this);
            AppLog.Info(_model.FormatLogLine());
        };
        created.RemoveItemRequested += id =>
        {
            _ = _model.Remove(id, this);
            AppLog.Info(_model.FormatLogLine());
        };
        created.ClearCompletedRequested += ClearCompleted;
        created.CopyMarkdownRequested += CopyMarkdown;
        created.HideRequested += () =>
        {
            _model.Hide(this);
            AppLog.Info(_model.FormatLogLine());
        };
        _window = created;
        return created;
    }
}
