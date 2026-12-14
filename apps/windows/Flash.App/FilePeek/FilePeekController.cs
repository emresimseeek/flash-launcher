using Flash.App.Settings;
using Flash.Kit.FilePeek;
using Microsoft.UI.Dispatching;

namespace Flash.App.FilePeek;

/// <summary>Owns the single lazy <see cref="FilePeekWindow"/> instance on Windows.</summary>
internal sealed class FilePeekController
{
    private readonly Func<string?> _appearance;
    private readonly Action<string> _openFile;
    private readonly Action<string> _revealFile;
    private readonly Action<string> _copyPath;
    private readonly DispatcherQueue? _queue;
    private readonly FilePeekLoader _loader = new();
    private FilePeekWindow? _window;
    private bool _closed;

    public FilePeekController(
        Func<string?> appearance,
        Action<string> openFile,
        Action<string> revealFile,
        Action<string> copyPath)
    {
        _appearance = appearance;
        _openFile = openFile;
        _revealFile = revealFile;
        _copyPath = copyPath;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>True while the Quick Peek window is open.</summary>
    public bool IsOpen => _window is not null;

    /// <summary>Raised when the window closes, by the user or by <see cref="Dismiss"/>.</summary>
    public event Action? WindowGone;

    /// <summary>Raised when the user presses Up or Down in the focused preview (-1 or 1).</summary>
    public event Action<int>? Navigate;

    /// <summary>
    /// Opens the Quick Peek window for <paramref name="path"/> right away, while the user's key press still
    /// allows it to take the foreground, and fills it once the inspection finishes on a pool thread.
    /// </summary>
    public void Peek(string path) => Peek(path, activate: true);

    /// <summary>
    /// Shows <paramref name="path"/> without taking the focus (Space Quick Look): File Explorer keeps the keyboard, so
    /// its arrow keys move the selection and the preview follows.
    /// </summary>
    public void PeekQuietly(string path) => Peek(path, activate: false);

    /// <summary>Closes the window if one is open; the controller stays usable.</summary>
    public void Dismiss()
    {
        var window = _window;
        _window = null;
        _loader.Cancel();
        window?.Close();
    }

    private void Peek(string path, bool activate)
    {
        if (_closed)
        {
            return;
        }
        if (_window is null)
        {
            var created = new FilePeekWindow(_appearance(), _openFile, _revealFile, _copyPath);
            created.Gone += () =>
            {
                if (ReferenceEquals(_window, created))
                {
                    _window = null;
                }
                WindowGone?.Invoke();
            };
            created.Navigate += delta => Navigate?.Invoke(delta);
            _window = created;
        }
        _window.ShowPending(FilePeekModel.PendingName(path));
        if (activate)
        {
            _ = WindowGlue.Activate(_window);
        }
        else
        {
            _window.AppWindow.Show(activateWindow: false);
        }
        _ = LoadAsync(path);
    }

    /// <summary>Applies updated appearance theme if the window is open.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Closes the Quick Peek window cleanly on app shutdown.</summary>
    public void Close()
    {
        _closed = true;
        _loader.Cancel();
        var window = _window;
        _window = null;
        window?.Close();
    }

    private async Task LoadAsync(string path)
    {
        try
        {
            if (await _loader.InspectAsync(path).ConfigureAwait(false) is not { } result)
            {
                return;
            }
            // False only once the UI queue is shutting down, when there is no window left to fill.
            _ = _queue?.TryEnqueue(() => Show(result));
        }
        catch (Exception)
        {
            // The inspection reports IO failures as an error snapshot; anything else leaves the pending view.
        }
    }

    private void Show(FilePeekResult result)
    {
        if (_closed || _window is null || !_loader.IsCurrent(result.Ticket))
        {
            return;
        }
        _window.ShowSnapshot(result.Snapshot);
    }
}
