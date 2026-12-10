using Flash.App.Settings;
using Flash.Kit.FileShelf;

namespace Flash.App.FileShelf;

/// <summary>Owns the single lazy always-on-top <see cref="FileShelfWindow"/> and its in-memory staged file list.</summary>
internal sealed class FileShelfController
{
    private readonly FileShelfModel _model = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyText;
    private readonly Func<string, string?> _revealFile;
    private FileShelfWindow? _window;
    private bool _isVisible;

    public FileShelfController(
        Func<string?> appearance,
        Action<string> copyText,
        Func<string, string?> revealFile)
    {
        _appearance = appearance;
        _copyText = copyText;
        _revealFile = revealFile;
    }

    /// <summary>Current count of staged files on the shelf.</summary>
    public int Count => _model.Count;

    /// <summary>True when the floating File Shelf window is currently visible.</summary>
    public bool IsVisible => _isVisible;

    /// <summary>Shows the floating File Shelf, pruning any files deleted on disk while hidden.</summary>
    public void Show()
    {
        _ = _model.PruneMissing();
        var window = EnsureWindow();
        window.Render(_model.Items, _model.FormatSummary());
        _isVisible = true;
        window.AppWindow.Show(activateWindow: true);
        _ = WindowGlue.Activate(window);
    }

    /// <summary>Hides the floating File Shelf while preserving all staged items in memory.</summary>
    public void Hide()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
    }

    /// <summary>Toggles visibility of the floating File Shelf.</summary>
    public void Toggle()
    {
        if (_isVisible)
        {
            Hide();
        }
        else
        {
            Show();
        }
    }

    /// <summary>Adds filesystem paths to the shelf and optionally opens the window.</summary>
    public FileShelfAddResult AddPaths(IEnumerable<string> paths, bool openShelf = true)
    {
        var result = _model.Add(paths);
        if (openShelf)
        {
            Show();
        }
        else
        {
            _window?.Render(_model.Items, _model.FormatSummary());
        }
        return result;
    }

    /// <summary>Applies an updated theme appearance if the window has been created.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Closes the floating window and releases all staged items on app shutdown.</summary>
    public void CloseAll()
    {
        _isVisible = false;
        _ = _model.Clear();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private FileShelfWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new FileShelfWindow(_appearance());
        created.HideRequested += Hide;
        created.FilesDropped += paths => _ = AddPaths(paths, openShelf: false);
        created.RemoveItemRequested += OnRemoveItem;
        created.RemoveSelectedRequested += OnRemoveSelected;
        created.CopyPathsRequested += OnCopyPaths;
        created.RevealRequested += OnReveal;
        created.ClearRequested += OnClear;
        _window = created;
        return created;
    }

    private void OnRemoveItem(Guid id)
    {
        if (_model.Remove(id))
        {
            _window?.Render(_model.Items, _model.FormatSummary());
        }
    }

    private void OnRemoveSelected(int[] indices)
    {
        if (indices.Length > 0)
        {
            _ = _model.RemoveIndices(indices);
        }
        else if (!_model.IsEmpty)
        {
            _ = _model.RemoveAt(_model.Count - 1);
        }
        _window?.Render(_model.Items, _model.FormatSummary());
    }

    private void OnCopyPaths(int[] indices)
    {
        var joined = _model.JoinedPaths(indices);
        if (!string.IsNullOrEmpty(joined))
        {
            _copyText(joined);
        }
    }

    private void OnReveal(int[] indices)
    {
        _ = _model.PruneMissing();
        var paths = _model.PathsFor(indices);
        _window?.Render(_model.Items, _model.FormatSummary());
        if (paths.Length > 0)
        {
            _ = _revealFile(paths[0]);
        }
    }

    private void OnClear()
    {
        _ = _model.Clear();
        _window?.Render(_model.Items, _model.FormatSummary());
    }
}
