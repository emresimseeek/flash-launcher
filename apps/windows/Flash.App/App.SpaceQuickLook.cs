using Flash.App.FilePeek;
using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.QuickLook;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Space Quick Look: Space in File Explorer's file list previews the selected item in the Quick Peek window, which
/// opens without taking the focus, so File Explorer's arrow keys move the selection and the preview follows; Space
/// or Esc closes it and Enter lets File Explorer open the item. The hook runs only while the feature is on, and
/// takes nothing while a fullscreen game is in front.
/// </summary>
public partial class App
{
    private const string SpaceQuickLookFile = "space-quick-look.json";

    private SpaceQuickLookSession? _spaceQuickLook;
    private ExplorerSpaceHook? _spaceHook;
    private FilePeekController? _quickLookPeek;
    private nint _quickLookView;

    private void StartSpaceQuickLook()
    {
        ISpaceQuickLookStore store = Program.Switches.MemoryStores
            ? new InMemorySpaceQuickLookStore()
            : new FileSpaceQuickLookStore(Path.Combine(_paths.Data, SpaceQuickLookFile));
        _spaceQuickLook = new SpaceQuickLookSession(new PeekPresenter(this), store);
        _spaceQuickLook.Changed += SyncSpaceQuickLook;
        if (_gameMode is { } guard)
        {
            guard.ActiveChanged += OnSpaceQuickLookGameMode;
        }
        ExplorerSpaceHook.GameMode = IsGameModeActive;
        SyncSpaceQuickLook();
        AppLog.Info(_spaceQuickLook.LogLine());
    }

    private void ToggleSpaceQuickLook()
    {
        if (_spaceQuickLook is not { } session)
        {
            ((IActionHost)this).SetActionStatus("Space Quick Look is not available");
            return;
        }
        var line = session.Toggle();
        AppLog.Info(session.LogLine());
        ((IActionHost)this).SetActionStatus(line);
    }

    // The hook follows the switch: installed only while the feature is on.
    private void SyncSpaceQuickLook()
    {
        if (_spaceQuickLook is not { } session || _quitting)
        {
            return;
        }
        ExplorerSpaceHook.PreviewOpen = session.IsOpen;
        if (session.IsEnabled)
        {
            var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            _spaceHook ??= new ExplorerSpaceHook();
            _spaceHook.Start((decision, view) => queue.TryEnqueue(() => OnQuickLookKey(decision, view)));
        }
        else
        {
            _spaceHook?.Stop();
        }
    }

    private void OnSpaceQuickLookGameMode(bool active)
    {
        ExplorerSpaceHook.GameMode = active;
        _spaceQuickLook?.GameModeChanged(active);
    }

    private void OnQuickLookKey(QuickLookDecision decision, nint view)
    {
        if (_spaceQuickLook is not { } session || _quitting)
        {
            return;
        }
        switch (decision)
        {
            case QuickLookDecision.Open:
                _quickLookView = view;
                ReadSelection(view, 0, path =>
                {
                    // Game Mode may have begun while File Explorer answered.
                    if (!IsGameModeActive)
                    {
                        _ = session.Open(path);
                    }
                });
                break;
            case QuickLookDecision.Follow:
                _quickLookView = view;
                ReadSelection(view, 0, path => session.Follow(path));
                break;
            case QuickLookDecision.Close or QuickLookDecision.CloseAndPass:
                session.Close();
                break;
        }
    }

    // File Explorer answers from its own process, so the question never runs on the UI thread.
    private void ReadSelection(nint view, int move, Action<string?> done)
    {
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _ = Task.Run(() =>
        {
            var path = move == 0 ? Win32ExplorerSelection.Read(view) : Win32ExplorerSelection.Move(view, move);
            _ = queue.TryEnqueue(() =>
            {
                if (!_quitting)
                {
                    done(path);
                }
            });
        });
    }

    private FilePeekController QuickLookPeek()
    {
        if (_quickLookPeek is not null)
        {
            return _quickLookPeek;
        }
        _quickLookPeek = new FilePeekController(
            Appearance,
            path => _ = ShellVerb("open", path),
            path => _ = ((IActionPerformers)this).RevealFile(path),
            text => ((IActionPerformers)this).CopyText(text, _ => { }));
        _quickLookPeek.WindowGone += () => _spaceQuickLook?.PresenterClosed();
        // Arrow keys while the preview itself has the focus move File Explorer's selection from here.
        _quickLookPeek.Navigate += delta => ReadSelection(_quickLookView, delta, path => _spaceQuickLook?.Follow(path));
        return _quickLookPeek;
    }

    private void DisposeSpaceQuickLook()
    {
        if (_gameMode is { } guard)
        {
            guard.ActiveChanged -= OnSpaceQuickLookGameMode;
        }
        _spaceHook?.Dispose();
        _spaceHook = null;
        _quickLookPeek?.Close();
        _quickLookPeek = null;
        _spaceQuickLook = null;
    }

    private sealed class PeekPresenter(App app) : IQuickLookPresenter
    {
        public void Show(string path) => app.QuickLookPeek().PeekQuietly(path);

        public void Close() => app._quickLookPeek?.Dismiss();
    }
}
