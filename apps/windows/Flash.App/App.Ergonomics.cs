using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Paste;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>
/// v0.1.4 ergonomics, as on the Mac: the Hyper key, Auto-Quit, Quicklink favicons and selection prefill, per-app
/// paste keys, the screen gap, Esc behaviour and the daily-note, save-layout and Auto-Quit commands. Nothing here
/// installs a hook, runs a timer or sends a request while its setting is off.
/// </summary>
public partial class App
{
    private static readonly string[] _ergonomicSections = ["hyperkey", "auto_quit", "quicklinks", "paste", "launcher", "windows", "notes"];

    private HyperKeyHook? _hyperHook;
    private Win32RunningApps? _runningApps;
    private IdleAppMonitor? _idleApps;
    private FaviconCache? _favicons;
    private HttpFaviconFetcher? _faviconFetcher;
    private bool _passSelectedText = true;

    // Swapped whole, never changed in place: the clipboard thread reads it while the UI thread writes it.
    private volatile IReadOnlyDictionary<string, string> _pasteRules = new Dictionary<string, string>();

    /// <summary><c>windows.screen_gap</c> in logical pixels.</summary>
    private int ScreenGap { get; set; }

    /// <summary>The Hyper modifier set while the Hyper key is on, for the ✦ keycaps and the recorder; None while off.</summary>
    private HotKeyModifiers HyperMask { get; set; }

    private const string AdvancedPageId = "advanced";

    private static bool IsErgonomicSection(string section) => _ergonomicSections.Contains(section);

    private void StartErgonomics()
    {
        if (_core is null || _timers is null)
        {
            return;
        }
        _runningApps = new Win32RunningApps();
        _idleApps = new IdleAppMonitor(_runningApps, _timers, ownAppId: _runningApps.AppIdOf((uint)Environment.ProcessId));
        if (_paste is { } paste)
        {
            paste.ModeResolver = ResolvePasteMode;
        }
        foreach (var section in _ergonomicSections)
        {
            OnErgonomicsSettingsChanged(section);
        }
    }

    /// <summary>A <c>settings_changed</c> event for one of the sections this file owns.</summary>
    private void OnErgonomicsSettingsChanged(string section)
    {
        if (_core is null)
        {
            return;
        }
        switch (section)
        {
            case "hyperkey":
                var hyper = new HyperKeySettings(
                    ReadBool("hyperkey.enabled", false),
                    HyperKeySettings.ParseTapAction(ReadString("hyperkey.tap_action")),
                    ReadBool("hyperkey.include_shift", true));
                var mask = hyper.IsEnabled ? HyperKeyMapper.Mask(hyper.IncludeShift) : HotKeyModifiers.None;
                var maskChanged = mask != HyperMask;
                HyperMask = mask;
                Settings.Pages.ErgonomicsSections.HyperKeycapMask = hyper.IsEnabled ? mask : null;
                if (hyper.IsEnabled || _hyperHook is not null)
                {
                    _hyperHook ??= new HyperKeyHook();
                    _hyperHook.Apply(hyper);
                }
                // The Hyper set may now be (or no longer be) a combo the registration accepts.
                if (maskChanged)
                {
                    // The launcher shortcut was applied at start before this set was known.
                    if (_hotkey is not null)
                    {
                        _model.HotkeyError = HotkeyStatus(_hotkey.Apply(CoreStart.HotkeySetting(_core)));
                        _window?.StatusChanged();
                    }
                    ApplyCommandHotkeys();
                }
                break;
            case "auto_quit":
                ApplyAutoQuit();
                break;
            case "quicklinks":
                ApplyFavicons(FaviconProviders.Parse(ReadString("quicklinks.favicon_provider")));
                _passSelectedText = ReadBool("quicklinks.pass_selected_text", true);
                break;
            case "paste":
                _pasteRules = ReadSetting("paste.app_shortcuts") is { } map && Toml.StringMap(map) is { } rules
                    ? rules
                    : new Dictionary<string, string>();
                break;
            case "launcher":
                if (_window is not null)
                {
                    _window.EscapeBehavior = EscapeRules.Parse(ReadString("launcher.escape_behavior"));
                }
                break;
            case "windows":
                ScreenGap = ReadSetting("windows.screen_gap") is { } gap && Toml.Int(gap) is { } g ? (int)Math.Clamp(g, 0, 64) : 0;
                break;
            case "notes":
                _notes?.SettingsChanged();
                break;
        }
    }

    private void ApplyAutoQuit()
    {
        if (_idleApps is null || _runningApps is null)
        {
            return;
        }
        var settings = AutoQuitSettings.FromFragments(
            ReadSetting("auto_quit.enabled"), ReadSetting("auto_quit.idle_minutes"), ReadSetting("auto_quit.excluded_apps"), ReadSetting("auto_quit.app_timeouts"));
        _idleApps.Apply(settings);
        if (settings.IsEnabled)
        {
            if (!_runningApps.WatchForeground(id => _idleApps?.Activated(id)))
            {
                AppLog.Warn("auto_quit foreground watch not started");
            }
        }
        else
        {
            _runningApps.StopWatching();
        }
    }

    private void ApplyFavicons(FaviconProvider provider)
    {
        if (provider == FaviconProvider.Off && _favicons is null)
        {
            return;
        }
        if (_favicons is null)
        {
            var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            _faviconFetcher = new HttpFaviconFetcher();
            _favicons = new FaviconCache(Path.Combine(_paths.Cache, "favicons"), _faviconFetcher, new WinRtFaviconTranscoder(),
                work => _ = queue.TryEnqueue(() => work()));
            _favicons.ImageReady += () => _window?.IconsReady();
        }
        _favicons.Provider = provider;
        _window?.StatusChanged();
    }

    // Runs on the clipboard thread right before the paste keys go. While Flash is still in front the paste is
    // headed for the app the launcher was shown over.
    private AppPasteMode ResolvePasteMode()
    {
        var rules = _pasteRules;
        if (rules.Count == 0 || _runningApps is not { } apps)
        {
            return AppPasteMode.CtrlV;
        }
        var front = apps.FrontmostAppId();
        var own = apps.AppIdOf((uint)Environment.ProcessId);
        if (front is null || string.Equals(front, own, StringComparison.OrdinalIgnoreCase))
        {
            front = _window is { ShownOverProcess: not 0 and var process } ? apps.AppIdOf(process) : null;
        }
        return AppPasteModes.Resolve(rules, front);
    }

    /// <summary>The machine woke: idle clocks restart (the tick count ran through the sleep) and the hook is reinstalled.</summary>
    private void ErgonomicsResumed()
    {
        _idleApps?.Resumed();
        if (_hyperHook is { IsRunning: true } hook)
        {
            hook.Restart();
        }
    }

    /// <summary>The session locked or the machine is suspending: a held Hyper key must not stay held.</summary>
    private void ErgonomicsSuspended() => _hyperHook?.Reset();

    private void StopErgonomics()
    {
        _hyperHook?.Dispose();
        _hyperHook = null;
        _idleApps?.Stop();
        _idleApps = null;
        _runningApps?.Dispose();
        _runningApps = null;
        _faviconFetcher?.Dispose();
        _faviconFetcher = null;
        _favicons = null;
    }

    /// <summary>The Hyper key's line for Settings' diagnostics.</summary>
    private string HyperKeyStatus() => _hyperHook?.Status ?? "Off";

    private void RestartHyperKey() => _hyperHook?.Restart();

    void IActionPerformers.OpenDailyNote()
    {
        if (_quitting || _core is null || _timers is null)
        {
            return;
        }
        _notes ??= new Notes.NotesWindowController(_core, _timers, Appearance, _uiState ?? new MemoryStore());
        _notes.ShowDailyNote();
    }

    void IActionPerformers.OpenAutoQuitSettings() => OpenSettingsWindow(new SettingsTarget(AdvancedPageId, "", SettingsFocus.Alias));

    void IActionPerformers.SaveWindowLayout()
    {
        if (_core is not { } core || _runningApps is not { } apps)
        {
            return;
        }
        var (screens, windows) = apps.CaptureLayout();
        string line;
        try
        {
            var name = WindowLayoutNaming.NextName(core.WindowLayouts().Select(l => l.Name));
            if (WindowLayoutCapture.Draft(name, screens, windows, apps.AppIdOf((uint)Environment.ProcessId)) is not { } draft)
            {
                line = WindowLayoutNaming.NothingText;
            }
            else
            {
                var saved = core.SaveWindowLayout(draft);
                line = WindowLayoutNaming.SavedMessage(draft.Windows.Count - (int)saved.Dropped);
            }
        }
        catch (FlashException e)
        {
            AppLog.Warn($"window layout not saved kind={e.Kind}");
            line = WindowLayoutNaming.FailedText;
        }
        _executor?.ReportFinished(line);
        _settings?.OnSettingsChanged("windows");
    }

    /// <summary>The Quicklink's text when Enter opened it with an empty argument and the selection prefill is on:
    /// the focused element's selection, read through UI Automation with no clipboard and no keys. Null otherwise.</summary>
    private void SelectionForQuicklink(Quicklink link, Action<string?> answer)
    {
        if (!_passSelectedText || !link.UrlTemplate.Contains('{', StringComparison.Ordinal))
        {
            answer(null);
            return;
        }
        var uia = _uia ??= new UiaThread();
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var started = Environment.TickCount64;
        // The panel has just hidden: the focused element is the target app's only once that app is in front again,
        // so the question waits for it (as a paste does) and is never put to Flash's own window.
        void Poll()
        {
            if (_runningApps?.FrontmostProcess() is { } front && front != 0 && front != (uint)Environment.ProcessId)
            {
                if (!uia.AskSelection(text => queue.TryEnqueue(() => answer(QuicklinkPrefill.Clean(text)))))
                {
                    answer(null);
                }
                return;
            }
            if (Environment.TickCount64 - started >= (long)PasteService.FrontLimit.TotalMilliseconds || _timers is null)
            {
                answer(null);
                return;
            }
            _ = _timers.Once(PasteService.FrontPoll, Poll);
        }
        Poll();
    }

    private bool ReadBool(string key, bool fallback) => ReadSetting(key) is { } f && Toml.Bool(f) is { } b ? b : fallback;

    private string? ReadString(string key) => ReadSetting(key) is { } f ? Toml.String(f) : null;
}
