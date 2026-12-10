using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Keys;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>Snippet expansion: the key thread runs only while a snippet can expand.</summary>
public partial class App : IKeyWatcherControl
{
    private readonly KeyLane _lane = new(TimingProbe.Now, TimingProbe.Frequency);

    // A Flash window taking or losing the activation ends any keyword being typed elsewhere: a keyword
    // typed half before a launcher show and half after it must not expand. Keys typed into Flash itself
    // are already told apart per key by their window's process.
    private void TrackActivation(Microsoft.UI.Xaml.Window window) => window.Activated += (_, _) => _lane.BumpGeneration();
    private WatcherGate? _gate;
    private KeyThread? _keys;
    private UiaThread? _uia;
    private ExpansionPerformer? _expander;
    private SnippetWatcher? _snippetWatcher;
    private Win32KeyContext? _keyContext;
    private bool _useHook;
    private int _snippetReads;

    /// <summary>The key source that runs now.</summary>
    private KeySourceKind KeysKind => _keys?.Kind ?? KeySourceKind.None;

    private void StartKeys()
    {
        _gate = new WatcherGate(this, Program.Switches.WatchersOff && _timing.IsOn);
        EvaluateSnippets();
    }

    private const string ExpandKey = "snippets.expand";

    // The expand setting as last read; the tray's checkable item shows it.
    private bool _expandOn = true;

    // A missing or unreadable value keeps the core's default, on.
    private static bool ExpandOn(string? value) => value is null || Toml.Bool(value) != false;

    // The tray's switch writes through the core; the core's settings event then reads it back and starts
    // or stops the watcher.
    private void SetExpand(bool on)
    {
        if (_core is not { } core)
        {
            return;
        }
        try
        {
            core.SetSetting(ExpandKey, on ? "true" : "false");
        }
        catch (FlashException e)
        {
            AppLog.Warn($"expand setting not written kind={e.Kind}");
        }
    }

    // The list is read off the UI thread; the newest read wins.
    private void EvaluateSnippets()
    {
        if (_core is not { } core || _gate is null)
        {
            return;
        }
        var read = ++_snippetReads;
        var ui = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _ = Task.Run(() =>
        {
            IReadOnlyList<Snippet> snippets;
            try
            {
                snippets = core.GetSnippets();
            }
            catch (FlashException e)
            {
                AppLog.Warn($"snippets not read kind={e.Kind}");
                return;
            }
            // A setting that cannot be read keeps the core's default, so the snippets still expand.
            bool expandOn;
            try
            {
                expandOn = ExpandOn(core.GetSetting(ExpandKey));
            }
            catch (FlashException e)
            {
                AppLog.Warn($"expand setting not read kind={e.Kind}");
                expandOn = true;
            }
            _ = ui.TryEnqueue(() =>
            {
                if (read == _snippetReads && !_quitting)
                {
                    _expandOn = expandOn;
                    _gate?.SnippetsRead(snippets, expandOn);
                }
            });
        });
    }

    void IKeyWatcherControl.Start()
    {
        if (_core is not { } core || _clipboard is not { } clipboard || _paste is not { } paste)
        {
            return;
        }
        _keyContext ??= new Win32KeyContext(new ForegroundProbe());
        var context = _keyContext;
        _uia ??= new UiaThread();
        var ui = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _expander ??= new ExpansionPerformer(paste, _lane, context, new UiaPasswordFieldProbe(_uia, clipboard), clipboard,
            line => _ = ui.TryEnqueue(() => ((Flash.Kit.Actions.IActionHost)this).SetActionStatus(line)), _timing.Line);
        var expander = _expander;
        var mapper = new KeyMapper(new Win32KeyText());
        var watcher = new SnippetWatcher(core.KeyTyped, mapper, _lane, context, request =>
        {
            if (!clipboard.Post(() => expander.Enqueue(request)))
            {
                AppLog.Info("expansion dropped: the clipboard thread stopped");
            }
        });
        if (_timing.IsOn && Program.Switches.ProbeExpectKeys is { } expected)
        {
            try
            {
                watcher.Match = new KeyMatch(File.ReadAllText(expected));
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                AppLog.Warn($"expected keys not read type={e.GetType().Name}");
            }
        }
        _snippetWatcher = watcher;
        var hook = _useHook;
        _keys = new KeyThread(thread =>
        {
            // Read on the key thread itself: the toggle state is per thread.
            mapper.CapsLock = Win32KeyContext.CapsLockOn();
            return hook ? new LowLevelHookKeySource(thread) : new RawInputKeySource(thread, mouse: true);
        }, watcher, _timing, _timing.IsOn ? Program.Switches.ProbeStallKeys : 0)
        {
            RegistrationLost = () => _ = ui.TryEnqueue(SwitchToHook),
        };
        _lane.BumpGeneration();
        _timing.Line($"keys watcher={KindWord(_keys.Kind)} thread={_keys.OsThreadId} registered_before={_keys.RegisteredBefore} stall_ms={(_timing.IsOn ? Program.Switches.ProbeStallKeys : 0)}");
        _settings?.OnSettingsChanged("snippets");
    }

    void IKeyWatcherControl.Stop()
    {
        if (_keys is not { } keys)
        {
            return;
        }
        var thread = keys.OsThreadId;
        keys.Dispose();
        _keys = null;
        if (_snippetWatcher?.Match is { } match)
        {
            var dropped = _lane.Dropped;
            _timing.Line($"keys matched={match.Matched} differed={match.Differed} sent={_snippetWatcher.Sent} expansions={_snippetWatcher.Expansions} dropped_tag={dropped.ByTag} dropped_window={dropped.ByWindow} dropped_layout={_snippetWatcher.DroppedForLayout}");
        }
        _snippetWatcher = null;
        _timing.Line($"keys watcher=none thread={thread}");
        _settings?.OnSettingsChanged("snippets");
    }

    private static string KindWord(KeySourceKind kind) => kind switch
    {
        KeySourceKind.Raw => "raw",
        KeySourceKind.Hook => "hook",
        _ => "none",
    };

    // Another part of the process took the keyboard's raw input: the backup source runs from now on.
    private void SwitchToHook()
    {
        if (_useHook || _gate is not { Running: true })
        {
            return;
        }
        AppLog.Warn("raw input registration lost: keys=hook");
        _useHook = true;
        ((IKeyWatcherControl)this).Stop();
        ((IKeyWatcherControl)this).Start();
    }

    // After a Flash window shows: one window per process gets raw input, so the registration is checked.
    private void VerifyKeys() => _keys?.Verify();

    private void LockKeys(bool locked) => _gate?.Locked(locked);

    private void SuspendKeys(bool suspended) => _gate?.Suspended(suspended);

    private string SnippetsStateLine(int count) =>
        !_expandOn ? "Snippet expansion is off"
        : count == 0 ? "No snippets yet"
        : KeysKind == KeySourceKind.Hook ? "Snippets use the backup keyboard watcher"
        : "Snippets expand as you type";

    void Flash.Kit.App.IQuitSteps.StopKeyWatcher()
    {
        _lane.Quitting = true;
        _gate?.Shutdown();
    }
}
