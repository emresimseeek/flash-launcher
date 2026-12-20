using System.Diagnostics;
using Flash.App.Launcher;
using Flash.App.Platform;
using Flash.App.Shell;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.Files;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Flash.Kit.Shell;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Windows.Win32;
using Windows.Win32.UI.Shell;

namespace Flash.App;

/// <summary>The WinUI application: resources, the start-up order and the quit order.</summary>
public partial class App : Application, IOwnerEvents, IQuitSteps, IActionHost, IActionPerformers
{
    private readonly DataPaths _paths;
    private readonly TimingProbe _timing;
    private Flash.Core.Core? _core;
    private CoreClient? _coreClient;

    // Every test launch keeps its secrets in memory, as on the Mac: a test run must neither read nor
    // change the user's Credential Manager, whichever settings store it asked for.
    private readonly Flash.Kit.Secrets.SecretVault _secrets =
        Program.Switches.IsTestLaunch ? Flash.Kit.Secrets.SecretVault.InMemory() : Flash.Kit.Secrets.SecretVault.Windows();
    private string? _startError;
    private Flash.Core.FlashErrorKind? _startErrorKind;
    private OwnerWindow? _owner;
    private TrayIcon? _trayIcon;
    private TrayController? _tray;
    private HotKeyCenter? _hotkey;
    private LauncherWindow? _window;
    private LauncherController? _controller;
    private AppCatalog? _catalog;
    private AppsFolderSource? _source;
    private AppScan.Done? _checkScan;
    private ScanWorker? _scanWorker;
    private RescanScheduler? _scheduler;
    private AppWatchers? _watchers;
    private AppOpener? _opener;
    private AppLauncher? _launcher;
    private SearchSession? _session;
    private PluginPageModel? _pluginPage;
    private PluginPageNavigator? _pageNavigator;
    private PluginToastModel? _pluginToast;
    private StoreMarketplaceModel? _store;
    private PluginMenuModel? _pluginMenus;
    private ActionExecutor? _executor;
    private SystemCommandWorker? _systemWorker;
    private HomePrefetch? _prefetch;
    private readonly AppModel _model = new();
    private readonly FilesStatus _filesStatus = new();
    private UiTimers? _timers;
    private IconPass? _icons;
    private ShellIconSource? _iconSource;
    private FileShellIconCache? _fileIcons;
    private readonly Dictionary<string, string> _iconFiles = new(StringComparer.OrdinalIgnoreCase);
    private IKeyValueStore? _uiState;
    private KnownHolderNote? _holderNote;
    private string _readyLine = "";
    private int _settleParts;
    private bool _quitting;

    // Ten times the warm enumeration this PC measured: a shell that is that slow is treated as failing.
    private const int ScanTimeBoxMs = 1944;

    /// <summary>Loads the resources; the start-up work waits for OnLaunched.</summary>
    internal App(DataPaths paths)
    {
        _paths = paths;
        _timing = OpenTiming(Program.Switches.TimingFile);
        HighContrastAdjustment = ApplicationHighContrastAdjustment.None;
        UnhandledException += (_, e) =>
        {
            // Kind and number only: a message can carry a path.
            _timing.Line($"crash type={e.Exception.GetType().Name} hr=0x{e.Exception.HResult:X8} at={Frames(e.Exception)}");
            AppLog.Error($"unhandled {e.Exception.GetType().Name} hr=0x{e.Exception.HResult:X8}");
            ReleaseShellReservations();
        };
        InitializeComponent();
    }

    /// <inheritdoc />
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        StartLog();
        StartCore();
        StartSystemTheme();
        ApplyThemePalette();
        _owner = new OwnerWindow(this);
        _trayIcon = new TrayIcon(_owner.Handle);
        _tray = new TrayController(_trayIcon);
        var trayResult = _tray.Start(TaskbarTheme.IsLight());
        _timing.Line($"tray added={trayResult} glyph_hr=0x{_trayIcon.LastLoad:X8}");
        if (trayResult != 0)
        {
            // Shell_NotifyIcon reports only success or failure, so there is no error number to log.
            AppLog.Warn("tray icon not added");
        }

        // At start there is no previous combo, so a failure there registers nothing.
        _hotkey = new HotKeyCenter(new Win32HotkeyRegistrar((nint)_owner.Handle), new ThreadKeyboardLayout(), ComboRefusal);
        var outcome = _hotkey.Apply(CoreStart.HotkeySetting(_core));
        if (outcome != HotKeyOutcome.Registered)
        {
            AppLog.Error($"hotkey error={_hotkey.Error} outcome={outcome}");
        }
        _uiState = Program.Switches.MemoryStores ? new MemoryStore() : new JsonFileStore(_paths.UiState);
        StartAppState();
        StartCommandHotkeys();

        _window = new LauncherWindow(_timing, new DirectForeground());
        TrackActivation(_window);
        _controller = new LauncherController(_window);
        _window.Attach(_controller);
        Program.Replay.Attach(_controller);
        _ = PInvoke.WTSRegisterSessionNotification(_owner.Handle, PInvoke.NOTIFY_FOR_THIS_SESSION);

        _timing.Line(_window.ShapeLine());
        StartFiles();
        var hotkeyResult = outcome == HotKeyOutcome.Registered ? 0 : Math.Max(_hotkey.Error, 1);
        _readyLine = $"ready pid={Environment.ProcessId} qpf={TimingProbe.Frequency} strategy={_window.ForegroundStrategy} hide=system hotkey={hotkeyResult} tray={trayResult} deploy=self backdrop={(_window.BackdropActive ? 1 : 0)} args={(Program.RawArguments.Length > 0 ? 1 : 0)} hz={LauncherWindow.RefreshRate():F2} gc_region={(GC.GetConfigurationVariables().TryGetValue("GCRegionSize", out var region) ? region : "unknown")} {Program.Switches.SafetyFields()} {_filesFields}";
        _timers = new UiTimers(Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread());
        _model.StartError = _startError;
        _model.HotkeyError = HotkeyStatus(outcome);
        StartClipboard();
        StartExecutor();
        StartKeys();
        StartErgonomics();
        StartGameModeGuard();
        StartSpaceQuickLook();
        StartAi();
        StartMcp();
        StartStudio();
        StartSparks();
        ICoreClient client = (ICoreClient?)_coreClient ?? new NoCoreClient();
        _session = new SearchSession(client, _timers, picked => _executor?.Perform(picked.Action, ActionOrigin.Panel, picked.Title))
        {
            Mode = WindowModes.Parse(ReadSetting("ui.window_mode")),
        };
        _session.CheckNow = CheckClipboardNow;
        _session.Changed += SyncMenuItemsScope;
        _session.RevealApp = record => _executor?.RevealApp(_catalog?.Find(record.IconKey)?.TargetPath);
        _pluginPage = new PluginPageModel(client);
        _pageNavigator = new PluginPageNavigator(_session, _pluginPage);
        _pluginToast = new PluginToastModel(_timers!);
        _store = new StoreMarketplaceModel(client, _timers!);
        _pluginMenus = new PluginMenuModel(client);
        _pluginMenus.RefreshAll();
        _window.Attach(_session, _model, RowIconFile);
        _window.AttachPluginPage(_pluginPage, _pageNavigator, action => _executor?.Perform(action, ActionOrigin.Panel));
        _window.AttachToast(_pluginToast);
        StartPdfStudio(client);
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _window.AttachGridImages(new GridImages(
            client.ImageOpen,
            work => ThreadPool.QueueUserWorkItem(_ => work()),
            work => queue.TryEnqueue(() => work())));
        _window.AttachMetricAnnouncer(new MetricAnnouncer(_timers!, () => Environment.TickCount64));
        _window.AttachStore(_store, (q, b, r) =>
        {
            try
            {
                return _core?.RowItemKey(q, b, r) ?? "";
            }
            catch (FlashException)
            {
                return "";
            }
        });
        _fileIcons = new FileShellIconCache(
            _paths.Icons,
            IconNames.RequestPixels(LauncherWindow.LargestScale()),
            queue,
            () => _window?.RefreshVisibleRowIcons());
        _window.ScopeEmptyLine = ScopeEmptyLine;
        _window.ClipboardOffLine = ClipboardOffLine;
        _window.OpenSettingsPage = pageId =>
        {
            ((IActionHost)this).HideForAction();
            OpenSettingsWindow(new SettingsTarget(pageId, "", SettingsFocus.Alias));
        };
        _window.FileIconFor = (path, isFolder) => _fileIcons?.TryGetOrQueue(path, isFolder);
        _window.ClipSource = _core is { } clipCore ? ClipInspector(clipCore) : null;
        _window.AttachWidgets(card => _studio?.RunWidgetAction(card.Id, card.ActionId, card.ActionTarget));
        if (_studio is not null)
        {
            _window.UpdateWidgets(_studio.Current.Widgets);
        }
        StartNowPlaying();
        StartWidgets();
        StartDesktopShell();
        StartPluginConnect(client);
        StartActionsPanel();
        StartWhatsNew();
        StartUpdater();
        ApplyAppearance();
        StartPrefetch();
        StartLinks();
        // Settled waits for the panel's first composed frame and, in timing mode, the first icons, the
        // timing rescan and the package check after it, so no start-up work overlaps a measurement.
        _settleParts = _timing.IsOn && _core is not null ? 4 : 1;
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendered += OnFirstFrame;
        if (Program.Switches.ProbeMediaSessions)
        {
            _ = ProbeMediaSessionsAsync();
        }
        if (Program.Switches.ProbeStartupState is { } mode)
        {
            _ = ProbeStartupStateAsync(mode == "off");
        }
        if (_core is null)
        {
            // Without a core there is no app list to read; the panel still opens with the error line.
            WriteReady();
            return;
        }
        StartCatalog(_core);
        if (Program.Switches.ProbeStartupTask)
        {
            _ = ProbeStartupTaskAsync();
        }
    }

    // The login task is the user's state and outlives the process: it is turned on only from Disabled
    // and always turned off again, so the state after the probe is the state before it.
    private async Task ProbeStartupTaskAsync()
    {
        try
        {
            var task = await Windows.ApplicationModel.StartupTask.GetAsync("FlashStartup");
            var initial = task.State;
            _timing.Line($"probe startup initial={(int)initial}");
            if (initial != Windows.ApplicationModel.StartupTaskState.Disabled)
            {
                _timing.Line($"probe startup enable=skipped final={(int)task.State}");
                return;
            }
            try
            {
                var started = TimingProbe.Now();
                var enabled = await task.RequestEnableAsync();
                _timing.Line($"probe startup enable={(int)enabled} ms={(TimingProbe.Now() - started) * 1000.0 / TimingProbe.Frequency:F1}");
            }
            finally
            {
                task.Disable();
                _timing.Line($"probe startup final={(int)task.State}");
            }
        }
        catch (Exception e)
        {
            _timing.Line($"probe startup error type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    // Reads the login task's state for the harness's before-and-after check; turns it off only when asked,
    // which the harness does only after its own enable probe was cut short.
    private async Task ProbeStartupStateAsync(bool off)
    {
        try
        {
            var task = await Windows.ApplicationModel.StartupTask.GetAsync("FlashStartup");
            var initial = task.State;
            if (off && initial == Windows.ApplicationModel.StartupTaskState.Enabled)
            {
                task.Disable();
            }
            _timing.Line($"probe startup state initial={(int)initial} final={(int)task.State}");
        }
        catch (Exception e)
        {
            _timing.Line($"probe startup state error type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    // In timing mode the recording runner is the only runner: the live one is never constructed.
    private void StartExecutor()
    {
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var runner = SystemRunners.Choose(Program.Switches, _timing.Line, () =>
        {
            _systemWorker = new SystemCommandWorker();
            var owner = _owner!.Handle;
            var api = new Win32SystemApi(owner, () => new DirectForeground().BringToFront(owner));
            return new SystemCommandRunner(api, work =>
            {
                if (_systemWorker?.Post(work) != true)
                {
                    AppLog.Warn("system command dropped: the app is quitting");
                }
            }, work =>
            {
                if (!queue.TryEnqueue(() => work()))
                {
                    AppLog.Warn("system command result dropped: the app is quitting");
                }
            });
        });
        _systemRunner = runner;
        _executor = new ActionExecutor(this, this, runner, _timers!);
    }

    // The home is built after each hide and on the events that change it, one call per UI turn, and
    // only while hidden or shown with an empty query: the show itself then makes no core call.
    private void StartPrefetch()
    {
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _prefetch = new HomePrefetch(
            work =>
            {
                if (!queue.TryEnqueue(() => work()))
                {
                    AppLog.Warn("home prefetch dropped: the app is quitting");
                }
            },
            () => !_quitting && _core is not null && _session is { Mode: WindowMode.Expanded } s && (_controller?.IsVisible != true || s.Text.Trim().Length == 0),
            () =>
            {
                var started = TimingProbe.Now();
                _session!.LoadHome(keepSelection: _controller?.IsVisible == true);
                if (_session.Sections is { } sections && _timing.IsOn)
                {
                    var ns = (TimingProbe.Now() - started) * 1_000_000_000 / TimingProbe.Frequency;
                    _timing.Line($"home t_ns={ns} rows={_session.Block?.Count ?? 0} pinned={sections.Pinned} suggested={sections.Suggested}");
                }
            });
        _window!.AfterReset = _prefetch.Request;
        if (_core is not null && _session!.PrefetchHome)
        {
            _prefetch.Request();
        }
    }

    private string? ReadSetting(string key)
    {
        if (_core is null)
        {
            return null;
        }
        try
        {
            return _core.GetSetting(key);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"setting not read kind={e.Kind}");
            return null;
        }
    }

    // A home is rebuilt when hidden, or in place while it is the one shown; a visible search re-runs.
    private void HomeMayHaveChanged()
    {
        if (_session is null || _prefetch is null || !_session.PrefetchHome)
        {
            return;
        }
        if (_controller?.IsVisible != true || _session.IsHome)
        {
            _prefetch.Request();
        }
    }

    // The launch order: let the opened app take the foreground while Flash still has it, hide, launch.
    private void OpenApp(string id)
    {
        if (_opener is null || _controller is null)
        {
            return;
        }
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        _controller.Hide(HideReason.Action);
        var outcome = _opener.Open(id);
        _model.Open = _opener.Status;
        // Written for a failed activation too: its shell retry gets its own classic line later.
        if (_opener.LastActivation is { } activation)
        {
            _timing.Line($"launch kind=packaged hr=0x{activation:X8} ms={_launcher?.LastMs:F1}");
            AppLog.Info($"launch kind=packaged ms={_launcher?.LastMs:F1} outcome={outcome}");
        }
    }

    // A shell launch finished on its own thread; its time is that thread's, not the UI thread's.
    private void OnShellLaunched(string id, int result, double ms)
    {
        _timing.Line($"launch kind=classic hr=0x{result:X8} ms={ms:F1} com=0x{_launcher?.ComInit:X8} apartment={_launcher?.Apartment}");
        AppLog.Info($"launch kind=classic ms={ms:F1} hr=0x{result:X8}");
        if (_opener is not null)
        {
            _opener.ShellDone(id, result);
            _model.Open = _opener.Status;
        }
    }

    void IActionHost.HideForAction()
    {
        // An app the action opens may take the foreground while Flash still holds it.
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        if (_controller?.IsVisible == true)
        {
            _surfaceLeftAt = System.Diagnostics.Stopwatch.GetTimestamp();
        }
        _controller?.Hide(HideReason.Action);
    }

    void IActionHost.ShowClipboardScope(bool openPanel) => ((IActionHost)this).ShowScope(SearchScope.Clipboard, openPanel, "");

    void IActionHost.ShowScope(SearchScope scope, bool openPanel) => ((IActionHost)this).ShowScope(scope, openPanel, "");

    void IActionHost.ShowScope(SearchScope scope, bool openPanel, string initialText)
    {
        if (_session is null || _controller is null)
        {
            return;
        }
        if (openPanel && !_controller.IsVisible)
        {
            _controller.Show(ShowSource.Hotkey);
        }
        _session.EnterScope(scope, initialText);
        OnScopeShown(scope);
    }

    void IActionHost.SetQuery(string query) => _session?.SetQuery(query);

    void IActionHost.ShowPluginScope(string pluginId, bool openPanel, string initialText)
    {
        if (_session is null || _controller is null)
        {
            return;
        }
        if (openPanel && !_controller.IsVisible)
        {
            _controller.Show(ShowSource.Hotkey);
        }
        _pluginPage?.CloseAll();
        _session.EnterPluginScope(pluginId, initialText);
    }

    void IActionHost.ShowPluginPage(string pluginId, uint pageNo)
    {
        if (_window?.PdfStudioTakesPage(pluginId, pageNo) == true)
        {
            return;
        }
        _pageNavigator?.Show(pluginId, pageNo);
    }

    void IActionHost.ShowInlineMessage(string line)
    {
        if (_pdfDriver?.TakeMessage(line) == true)
        {
            return;
        }
        _model.ActionError = line;
        _store?.SetStatus(line);
        _window?.StatusChanged();
    }

    void IActionHost.ShowStoreSource(string pluginId)
    {
        _pluginPage?.CloseAll();
        _session?.EnterScope(SearchScope.StoreSource, pluginId);
    }

    void IActionHost.PublishPlugin()
    {
        _ = PublishPluginFolderAsync();
    }

    private async Task PublishPluginFolderAsync()
    {
        var folder = await PickFolder();
        if (string.IsNullOrWhiteSpace(folder) || _core is null)
        {
            return;
        }
        var core = _core;
        try
        {
            await Task.Run(() => core.StorePublishPrepare(folder));
            _session?.EnterScope(SearchScope.StorePublish, "");
        }
        catch (FlashException e)
        {
            _model.ActionError = e.Message;
            _window?.StatusChanged();
        }
    }

    void IActionHost.ReShowWithMessage(string line)
    {
        _window?.StatusChanged();
        _controller?.Show(ShowSource.Tray);
    }

    bool IActionHost.PanelHasForeground => _window is not null && PInvoke.GetForegroundWindow() == _window.Handle;

    void IActionHost.HideReShown() => _controller?.Hide(HideReason.Action);

    void IActionHost.SetActionStatus(string? line)
    {
        if (!string.IsNullOrEmpty(line) && _launcher?.IsVisible != true)
        {
            return;
        }
        _model.ActionError = line;
        _window?.StatusChanged();
    }

    void IActionPerformers.OpenApp(string id) => OpenApp(id);

    string? IActionPerformers.OpenFile(string path) => ShellOpen(path) ? null : "That file could not be opened";

    // The result comes later from the shell thread; a failure is only counted, as the Mac's reveal shows
    // nothing either.
    string? IActionPerformers.RevealFile(string path)
    {
        if (_launcher is null)
        {
            return null;
        }
        _launcher.Reveal(path, hr =>
        {
            if (hr < 0)
            {
                AppLog.Info($"file not shown hr=0x{hr:X8}");
            }
        });
        return null;
    }

    bool IActionPerformers.OpenUrl(Uri url) => ShellOpen(url.AbsoluteUri);

    void IActionPerformers.OpenSettings() => OpenSettingsWindow();

    void IActionPerformers.OpenPluginSettings(string pluginId) =>
        OpenSettingsWindow(new SettingsTarget(SettingsTarget.PluginsPage, pluginId, SettingsFocus.Plugin));

    void IActionPerformers.CreatePlugin(string templateId, string name, Action<string?> done)
    {
        if (_core is null)
        {
            done("The core is not running");
            return;
        }
        var core = _core;
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _ = Task.Run(() =>
        {
            try
            {
                var followUp = core.CreatePlugin(templateId, name);
                _ = queue.TryEnqueue(() =>
                {
                    done(null);
                    if (followUp.Kind != FlashActionKind.None)
                    {
                        _executor?.Perform(followUp, ActionOrigin.Panel);
                    }
                });
            }
            catch (FlashException e)
            {
                _ = queue.TryEnqueue(() => done(e.Message));
            }
        });
    }

    string? IActionPerformers.FocusWindow(string token) => Win32WindowManager.FocusWindow(token);

    string? IActionPerformers.PlaceWindow(string command) =>
        Win32WindowManager.PlaceWindow(PInvoke.GetForegroundWindow(), command, ScreenGap);

    void IActionPerformers.PasteSnippet(string template, Action<string?> done)
    {
        var text = RenderSnippetText(template);
        ((IActionPerformers)this).PasteText(text, done);
    }

    void IActionPerformers.CopySnippet(string template, Action<string?> done)
    {
        var text = RenderSnippetText(template);
        ((IActionPerformers)this).CopyText(text, done);
    }

    string? IActionPerformers.OpenQuicklink(string id)
    {
        if (_core is null || !long.TryParse(id, System.Globalization.NumberStyles.Integer, System.Globalization.CultureInfo.InvariantCulture, out var qid))
        {
            return "That link could not be opened";
        }
        // An empty argument starts with the selected text when the prefill is on; the read is asynchronous, so a
        // failure then reaches the tray line instead of this return.
        if (_passSelectedText && _core.Quicklinks().FirstOrDefault(q => q.Id == qid) is { } link && link.UrlTemplate.Contains('{', StringComparison.Ordinal))
        {
            SelectionForQuicklink(link, selection =>
            {
                if (RenderAndOpenQuicklink(qid, selection) is { } failed)
                {
                    _executor?.ReportFinished(failed);
                }
            });
            return null;
        }
        return RenderAndOpenQuicklink(qid, null);
    }

    private string? RenderAndOpenQuicklink(long qid, string? selection)
    {
        if (_core is null)
        {
            return "That link could not be opened";
        }
        try
        {
            var request = selection is null ? LocalRenderRequest() : LocalRenderRequest() with { ArgumentValues = new[] { selection } };
            var rendered = _core.RenderQuicklink(qid, request);
            if (rendered.Kind == QuicklinkLinkKind.Path)
            {
                return ((IActionPerformers)this).OpenFile(rendered.Link);
            }
            return Uri.TryCreate(rendered.Link, UriKind.Absolute, out var url) && ((IActionPerformers)this).OpenUrl(url)
                ? null
                : "That link could not be opened";
        }
        catch (FlashException e) when (selection is not null)
        {
            // A link with more than its one {query} argument takes no single prefill; it opens as before.
            AppLog.Info($"quicklink prefill not used kind={e.Kind}");
            return RenderAndOpenQuicklink(qid, null);
        }
        catch (FlashException e)
        {
            AppLog.Info($"quicklink render failed kind={e.Kind}");
            return "That link could not be opened";
        }
    }

    private string RenderSnippetText(string template)
    {
        if (_core is null)
        {
            return template;
        }
        try
        {
            return _core.RenderSnippet(template, LocalRenderRequest()).Text;
        }
        catch (FlashException e)
        {
            AppLog.Info($"snippet render failed kind={e.Kind}");
            return template;
        }
    }

    private static SnippetRenderRequest LocalRenderRequest() =>
        new(UtcOffsetSeconds: (int)TimeZoneInfo.Local.GetUtcOffset(DateTimeOffset.Now).TotalSeconds);

    void IActionPerformers.ShowWhatsNew() => ShowWhatsNewWindow();

    void IActionPerformers.Quit() => Quit();

    void IActionPerformers.ReloadApps()
    {
        if (_scanWorker is not null && !_quitting)
        {
            _scanWorker.Request(result =>
            {
                OnRescan(result);
                if (!_quitting && _catalog is not null)
                {
                    _executor?.ReportFinished(ActionExecutor.FoundAppsText(_catalog.Entries.Count()));
                }
            });
        }
    }

    private static unsafe bool ShellOpen(string target)
    {
        fixed (char* verb = "open")
        fixed (char* file = target)
        {
            var info = new SHELLEXECUTEINFOW
            {
                cbSize = (uint)sizeof(SHELLEXECUTEINFOW),
                fMask = PInvoke.SEE_MASK_FLAG_NO_UI,
                lpVerb = verb,
                lpFile = file,
                nShow = (int)Windows.Win32.UI.WindowsAndMessaging.SHOW_WINDOW_CMD.SW_SHOWNORMAL,
            };
            if (PInvoke.ShellExecuteEx(&info))
            {
                return true;
            }
            AppLog.Warn($"shell open failed error={System.Runtime.InteropServices.Marshal.GetLastPInvokeError()}");
            return false;
        }
    }

    private void WriteReady()
    {
        var watchers = Program.Switches.WatchersOff && _timing.IsOn ? "off" : "on";
        var clip = _clipState is Flash.Kit.Clipboard.WatcherState.ListenerFailed or Flash.Kit.Clipboard.WatcherState.NoAccess ? Math.Max(_clipError, 1) : 0;
        var login = _loginItem is Flash.Kit.Settings.FakeLoginItem fake ? ((int)fake.State).ToString(System.Globalization.CultureInfo.InvariantCulture) : "-";
        _timing.Line($"{_readyLine} watchers={watchers} keys={KindWord(KeysKind)} clip={clip} login={login}");
        AppLog.Info($"started in {(DateTime.Now - Process.GetCurrentProcess().StartTime).TotalMilliseconds:F0} ms");
    }

    private void OnFirstFrame(object? sender, Microsoft.UI.Xaml.Media.RenderedEventArgs e)
    {
        // Removed at once: a subscribed handler keeps XAML rendering every frame.
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendered -= OnFirstFrame;
        SettlePart();
    }

    private void SettlePart()
    {
        if (--_settleParts == 0)
        {
            _timing.Line("settled");
            MaybeShowWelcome();
            if (Program.Switches.SettingsShow)
            {
                OpenSettingsWindow();
            }
            StartSavedOverlays();
        }
    }

    private void Run(TrayCommand command, string argument)
    {
        switch (command)
        {
            case TrayCommand.OpenCalendar or TrayCommand.JoinMeeting or TrayCommand.OpenSchedule or TrayCommand.RefreshCalendars:
                RunCalendarTrayCommand(command, argument);
                break;
            case TrayCommand.OpenMcpHub or TrayCommand.McpToggleGateway:
                RunMcpTrayCommand(command);
                break;
            case TrayCommand.OpenFlash:
                _controller?.Show(ShowSource.Tray);
                break;
            case TrayCommand.ExpandSnippets:
                SetExpand(!_expandOn);
                break;
            case TrayCommand.Settings:
                OpenSettingsWindow();
                break;
            case TrayCommand.Welcome:
                ShowWelcome();
                break;
            case TrayCommand.QuickCapture:
                // The menu that sent this may still be fading out in the next composed frame.
                _surfaceLeftAt = System.Diagnostics.Stopwatch.GetTimestamp();
                StartQuickCapture(isInstantCopy: false);
                break;
            case TrayCommand.OpenSettingsFolder:
                OpenFolder(_paths.Data);
                break;
            case TrayCommand.OpenLogFolder:
                OpenFolder(_paths.Logs);
                break;
            case TrayCommand.Quit:
                Quit();
                break;
            default:
                break;
        }
    }

    private static unsafe void OpenFolder(string path)
    {
        Directory.CreateDirectory(path);
        fixed (char* verb = "open")
        fixed (char* file = path)
        {
            var info = new SHELLEXECUTEINFOW
            {
                cbSize = (uint)sizeof(SHELLEXECUTEINFOW),
                fMask = PInvoke.SEE_MASK_FLAG_NO_UI,
                lpVerb = verb,
                lpFile = file,
                nShow = (int)Windows.Win32.UI.WindowsAndMessaging.SHOW_WINDOW_CMD.SW_SHOWNORMAL,
            };
            if (!PInvoke.ShellExecuteEx(&info))
            {
                AppLog.Warn($"folder not opened error={System.Runtime.InteropServices.Marshal.GetLastPInvokeError()}");
            }
        }
    }

    // The order is Shutdown's; each step below is one release.
    private void Quit()
    {
        if (_quitting)
        {
            return;
        }
        _quitting = true;
        StopUpdater();
        StopSystemTheme();
        _ = Shutdown.Run(this);
    }

    void IQuitSteps.StopFiles() => StopFiles();

    void IQuitSteps.CloseWindows() => CloseSecondaryWindows();

    void IQuitSteps.ReleaseCommandHotkeys() => _commandHotkeys?.ReleaseAll();

    void IQuitSteps.CloseActionsPanel() => _actionsPanel?.HidePanel();

    void IQuitSteps.ReleaseHotkey() => _hotkey?.Release();

    void IQuitSteps.RemoveTrayIcon()
    {
        StopTrayPlayer();
        _tray?.Stop();
        _trayIcon?.Dispose();
    }

    void IQuitSteps.StopWatchers()
    {
        StopErgonomics();
        StopWidgets();
        DisposeStudio();
        _watchers?.Stop();
        _scheduler?.Stop();
    }

    void IQuitSteps.StopWorkers()
    {
        _systemWorker?.Dispose();
        _scanWorker?.Dispose();
        _icons?.Dispose();
        _launcher?.Dispose();
        StopMediaController();
        _mediaSessions?.Dispose();
    }

    void IQuitSteps.DropBlock() => _session?.Clear();

    void IQuitSteps.ReleaseBackdrop() => _window?.ReleaseBackdrop();

    void IQuitSteps.CloseOwnerWindow()
    {
        if (_owner is not null)
        {
            _ = PInvoke.WTSUnRegisterSessionNotification(_owner.Handle);
            _owner.Dispose();
        }
    }

    void IQuitSteps.DisposeCore() => _core?.Dispose();

    void IQuitSteps.ShutdownLog()
    {
        _timing.Dispose();
        Log.Shutdown();
    }

    void IQuitSteps.Exit() => Exit();
}
