using Flash.App.Actions;
using Flash.App.FileShelf;
using Flash.App.PinOverlay;
using Flash.App.Platform;
using Flash.App.Settings;
using Flash.App.Settings.Pages;
using Flash.App.Welcome;
using Flash.App.WhatsNew;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Files;
using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;
using Flash.Kit.Welcome;
using Windows.Win32;

namespace Flash.App;

/// <summary>The settings, What's New and welcome windows, the command hotkeys, the login item and the
/// actions panel. Each window is created when first opened; What's New and welcome are released when
/// closed, the settings window is hidden and shown again until Flash quits.</summary>
public partial class App : IAnnouncerHost, IRowActionHost
{
    private IKeyValueStore? _appState;
    private bool _appStateWritable;
    private ILoginItem? _loginItem;
    private LoginToggle? _login;
    private CommandHotKeys? _commandHotkeys;
    private RowActionRunner? _rowActions;
    private readonly SheetGate _sheets = new();
    private SettingsWindow? _settings;
    private ShortcutRecorder? _recorder;
    private WhatsNewWindow? _whatsNewWindow;
    private WelcomeWindow? _welcomeWindow;
    private Kit.Settings.WhatsNew? _whatsNew;
    private ActionsPanel? _actionsPanel;
    private ActionPanelModel? _actions;
    private PinOverlayController? _pinOverlay;
    private FileShelfController? _fileShelf;
    private readonly ComboCharacters _characters = new();
    private string? _hotkeysLine;

    // The app-local state that must outlive a cleared cache lives beside config.toml.
    private void StartAppState()
    {
        if (Program.Switches.MemoryStores)
        {
            // Read but never written: a test run can start with a flag a normal run would have stored,
            // and nothing it does lands in the file.
            _appState = new JsonFileStore(Path.Combine(_paths.Data, "app-state.json"), writes: false);
            _appStateWritable = true;
        }
        else
        {
            var store = new JsonFileStore(Path.Combine(_paths.Data, "app-state.json"));
            _appState = store;
            _appStateWritable = !store.MemoryOnly;
        }
        var fake = Program.Switches.FakeLoginItem;
        // Counts only: the real-app run checks that the switch reached the fake and nothing else.
        _loginItem = fake ? new FakeLoginItem { Changed = f => _timing.Line($"login calls enable={f.Enables} disable={f.Disables} state={(int)f.State}") } : new StartupTaskLoginItem();
        _login = new LoginToggle(_loginItem);
        _timing.Line($"login fake={(fake ? 1 : 0)}");
    }

    private string? ComboRefusal(Combo combo) => ComboRules.Refusal(combo, LauncherKeys.Reserved, _characters, HyperMask);

    // Each registration gets its own id on the owner window, the thread that owns it.
    private void StartCommandHotkeys()
    {
        var owner = (nint)_owner!.Handle;
        _commandHotkeys = new CommandHotKeys(id => new Win32HotkeyRegistrar(owner, id), new ThreadKeyboardLayout(), ComboRefusal);
        ApplyCommandHotkeys();
    }

    private void ApplyCommandHotkeys()
    {
        if (_core is null || _commandHotkeys is null)
        {
            return;
        }
        try
        {
            _commandHotkeys.Apply(_core.Hotkeys());
        }
        catch (FlashException e)
        {
            AppLog.Warn($"command hotkeys not read kind={e.Kind}");
        }
        var errors = _commandHotkeys.States.Where(s => s.Outcome is HotKeyOutcome.Taken or HotKeyOutcome.Failed).Select(s => s.Error);
        if (errors.Any())
        {
            AppLog.Warn($"command hotkeys not registered errors={string.Join(",", errors)}");
        }
        // The line clears once every command combo registers again; a core background error is never replaced.
        var line = _commandHotkeys.TakenCount > 0 ? $"{_commandHotkeys.TakenCount} shortcuts could not be registered" : null;
        if (line is not null && _model.BackgroundError is null)
        {
            _model.BackgroundError = line;
            _hotkeysLine = line;
        }
        else if (line is null && _model.BackgroundError == _hotkeysLine && _hotkeysLine is not null)
        {
            _model.BackgroundError = null;
            _hotkeysLine = null;
        }
        _timing.Line($"command hotkeys registered={_commandHotkeys.Ids.Count} taken={_commandHotkeys.TakenCount}");
    }

    // A fired command hotkey records a use and runs like Enter on its row, the panel hidden first.
    private void OnCommandHotkey(string combo)
    {
        if (_core is null || _executor is null)
        {
            return;
        }
        _commandHotkeyAt = System.Diagnostics.Stopwatch.GetTimestamp();
        FlashAction action;
        try
        {
            action = _core.HotkeyFired(combo);
        }
        catch (FlashException e) when (e.Kind == FlashErrorKind.NotFound)
        {
            _executor.ReportGone("That shortcut's item is gone");
            return;
        }
        HideActionsPanel();
        _executor.Perform(action, ActionOrigin.CommandHotkey);
    }

    private void PauseAllHotkeys()
    {
        _hotkey?.Pause();
        _commandHotkeys?.Pause();
    }

    private void ResumeAllHotkeys()
    {
        _hotkey?.Resume();
        _commandHotkeys?.Resume();
    }

    private uint? _shellAccent;

    private string? Appearance() => ReadSetting("ui.appearance") is { } a ? Toml.String(a) : null;

    // Also run right after the core starts, before any window or code-painted surface reads a token colour.
    private void ApplyThemePalette()
    {
        var theme = ReadSetting(Flash.Kit.Look.ThemeCatalog.ThemeKey) is { } t ? Toml.String(t) : null;
        var accent = ReadSetting(Flash.Kit.Look.ThemeCatalog.AccentKey) is { } a ? Toml.String(a) : null;
        var resolution = _studio is not null
            ? _studio.ResolveTheme(theme, accent)
            : Flash.Kit.Look.ThemeResolution.FromSettings(theme, accent);
        _ = Look.ThemeApplier.Apply(Resources, resolution);
        // The shell's dock, island and top bar take the resolved polarity and accent, so a System theme or the
        // Windows accent reaches them too. An unchanged config is not sent to the helper again.
        _shellAccent = resolution.Rgb(Flash.Kit.Look.ColorRole.AccentFill);
        SyncDesktopShell();
    }

    private void ApplyAppearance()
    {
        var appearance = Appearance();
        // The palette goes first, so every root below takes the polarity of the theme just chosen.
        ApplyThemePalette();
        var windowSize = LauncherWindowSizeParser.Parse(
            ReadSetting("ui.window_size") is { } ws ? Toml.String(ws) : null);
        if (_window is not null)
        {
            WindowGlue.ApplyAppearance(_window.PanelElement, appearance);
            _window.ThemeChanged();
            _window.SetWindowSize(windowSize);
        }
        if (_actionsPanel is not null)
        {
            WindowGlue.ApplyAppearance(_actionsPanel.RootElement, appearance);
        }
        if (_settings is not null)
        {
            WindowGlue.ApplyAppearance(_settings.RootElement, appearance);
            _settings.ApplyGlass();
            WindowGlue.ApplyCaption(_settings);
        }
        if (_whatsNewWindow is not null)
        {
            WindowGlue.ApplyAppearance(_whatsNewWindow.RootElement, appearance);
            WindowGlue.ApplyCaption(_whatsNewWindow);
        }
        if (_welcomeWindow is not null)
        {
            WindowGlue.ApplyAppearance(_welcomeWindow.RootElement, appearance);
            WindowGlue.ApplyCaption(_welcomeWindow);
        }
        _fileShelf?.ApplyAppearance(appearance);
        ApplyOverlayAppearances(appearance);
    }

    void IAnnouncerHost.Announce(string text)
    {
        if (_settings?.AnnouncerElement is { } element && Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer.FromElement(element) is { } peer)
        {
            peer.RaiseNotificationEvent(Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationKind.ActionCompleted,
                Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationProcessing.MostRecent, text, "flash.status");
        }
    }

    private SettingsServices SettingsServicesNow() => new()
    {
        TitleOf = TitleOf,
        Login = _login,
        LauncherStatus = () => _hotkey?.StatusText,
        CommandHotkeys = () => _commandHotkeys,
        GameMode = _gameMode,
        QuickLook = _spaceQuickLook,
        DesktopShell = _desktopShell,
        Prefetch = () => _prefetch?.Request(),
        Shell = new ShellOpener(),
        Paths = _paths,
        RecorderRefusal = combo => ComboRules.RecorderRefusal(combo, LauncherKeys.Reserved, _characters, HyperMask),
        HyperKeyStatus = HyperKeyStatus,
        RestartHyperKey = RestartHyperKey,
        TrialRegister = TrialRegister,
        ClipboardState = ClipboardStateLine,
        SnippetsState = SnippetsStateLine,
        SnippetsWritten = EvaluateSnippets,
        Files = _filesStatus,
        RebuildIndex = _files is { } files ? files.Rebuild : null,
        Home = FilesHome,
        HomeName = Path.GetFileName(FilesHome()?.TrimEnd('\\')) is { Length: > 0 } name ? name : "Home folder",
        PluginSecrets = _core is not null ? _secrets.Plugins : null,
        Media = MediaSettings,
        ClearWebsiteData = ClearWebsiteData,
        WhisperModels = WhisperModels(),
        LocalWhisperBinary = LocalWhisperBinaryPath,
        CopyText = text => ((IActionPerformers)this).CopyText(text, line => ((IActionHost)this).SetActionStatus(line)),
        CopyConcealed = text => ((IActionPerformers)this).CopyConcealed(text, line => ((IActionHost)this).SetActionStatus(line)),
        PasteText = text => ((IActionPerformers)this).PasteText(text, line => ((IActionHost)this).SetActionStatus(line)),
        Mcp = _mcp,
        OpenMcpHub = () => OpenMcpHub(Flash.Kit.Mcp.McpHubTab.Servers),
        OpenCalendarWindow = () => OpenCalendarWindow(""),
        OpenPluginStore = () =>
        {
            _settings?.HideWindow();
            ((IActionHost)this).ShowScope(SearchScope.Store, openPanel: true);
        },
        InstalledApps = () => _catalog?.Entries.OrderBy(e => e.Name, StringComparer.CurrentCultureIgnoreCase).ToList() ?? new List<Flash.Kit.Apps.AppEntry>(),
        AppIconFile = id => _iconFiles.GetValueOrDefault(id),
        Studio = _studio,
        WidgetLive = _widgetLive,
        SetWidgetPreviewLive = SetSettingsWidgetsLive,
        Updates = _updater,
        IsCoreUnavailable = _core is null,
        CoreStartError = _startError,
        IsDatabaseTooNew = _startErrorKind == Flash.Core.FlashErrorKind.DatabaseTooNew,
        SwitchToNightlyToRecover = SwitchToNightlyToRecover,
        OpenLogs = () => OpenFolder(_paths.Logs),
    };

    // The folder picker of the Files page, owned by the settings window.
    private async Task<string?> PickFolder()
    {
        if (_settings is null)
        {
            return null;
        }
        var picker = new Microsoft.Windows.Storage.Pickers.FolderPicker(_settings.AppWindow.Id);
        var result = await picker.PickSingleFolderAsync();
        return result?.Path;
    }

    // The archive file picker for the 30-Second Full Migrator, owned by the settings window.
    private async Task<string?> PickMigrationFile()
    {
        if (_settings is null)
        {
            return null;
        }
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileOpenPicker(_settings.AppWindow.Id);
            picker.FileTypeFilter.Add(".json");
            picker.FileTypeFilter.Add(".zip");
            picker.FileTypeFilter.Add(".gz");
            picker.FileTypeFilter.Add(".csv");
            picker.FileTypeFilter.Add(".config");
            picker.FileTypeFilter.Add(".alfredsnippets");
            picker.FileTypeFilter.Add("*");
            var result = await picker.PickSingleFileAsync();
            return result?.Path;
        }
        catch
        {
            // Picker cancelled or unavailable; never log file paths.
            return null;
        }
    }

    // The home folder the core resolves "~" to: USERPROFILE first, as the core reads it.
    private static string? FilesHome() =>
        EffectiveRoots.Home(Environment.GetEnvironmentVariable, () => Environment.GetFolderPath(Environment.SpecialFolder.UserProfile));

    // The recorder's own check before a write: a trial registration on the top id of the range, released at once.
    private int TrialRegister(Combo combo)
    {
        if (_owner is null || KeyCodes.Resolve(combo.Code, new ThreadKeyboardLayout()) is not { } vk)
        {
            return 0;
        }
        var trial = new Win32HotkeyRegistrar((nint)_owner.Handle, 0xBFFF);
        var error = trial.Register(combo.RegisterFlags, vk);
        if (error == 0)
        {
            trial.Unregister();
        }
        return error;
    }

    // An item key's title: an app from the catalog, a command from the core's list, a quicklink by its id,
    // else a row of the home block.
    private string? TitleOf(string itemKey)
    {
        if (itemKey.StartsWith("apps:", StringComparison.Ordinal) && _catalog?.Find(itemKey["apps:".Length..]) is { } app)
        {
            return app.Name;
        }
        if (_core is null)
        {
            return null;
        }
        try
        {
            if (_core.CommandList().FirstOrDefault(c => c.ItemKey == itemKey) is { ItemKey: not null } command)
            {
                return command.Title;
            }
            if (new SettingsTarget(SettingsTarget.QuicklinksPage, itemKey, SettingsFocus.Quicklink).QuicklinkId is { } id
                && _core.Quicklinks().FirstOrDefault(q => q.Id == id) is { } link)
            {
                return link.Name;
            }
        }
        catch (FlashException)
        {
            return null;
        }
        if (_session is { IsHome: true, Block: { } block })
        {
            for (var row = 0; row < block.Count; row++)
            {
                try
                {
                    if (_core.RowItemKey(block.QueryNo, block.BlockNo, (uint)row) == itemKey)
                    {
                        return block.Record(row).Title;
                    }
                }
                catch (FlashException)
                {
                    // A row with no item key (the cold-start row) names nothing.
                }
            }
        }
        return null;
    }

    private void OpenSettingsWindow(SettingsTarget? target = null)
    {
        var started = TimingProbe.Now();
        if (_settings is { IsShown: true })
        {
            if (target is not null)
            {
                _ = _settings.OpenAt(target);
            }
            _ = WindowGlue.Activate(_settings);
            return;
        }
        if (_settings is not null)
        {
            _settings.ShowAgain(target);
        }
        else if (!BuildSettingsWindow(target))
        {
            return;
        }
        BringSettingsForward(started);
    }

    // Built once; its handlers live as long as the window, through every hide and show.
    private bool BuildSettingsWindow(SettingsTarget? target)
    {
        _recorder = new ShortcutRecorder(() => HotkeyGate.Hold(HotkeyPauseGate.Recorder), () => HotkeyGate.Release(HotkeyPauseGate.Recorder), new WindowAnnouncer(this));
        try
        {
            var services = SettingsServicesNow();
            var registry = SettingsPages.Create(
                services,
                () => _recorder!,
                AppName,
                PickFolder,
                u => _ = ShellOpen(u.AbsoluteUri),
                t => ((IActionPerformers)this).CopyText(t, _ => { }),
                PickMigrationFile);
            ICoreClient client = (ICoreClient?)_coreClient ?? new NoCoreClient();
            var model = new SettingsModel(registry, client, _uiState!);
            _settings = new SettingsWindow(model, _sheets, _core is null, SettingsPages.SymbolOf, this);
        }
        catch (Exception e)
        {
            // Kind and number only; the launcher keeps working without the window.
            AppLog.Error($"settings window not built type={e.GetType().Name} hr=0x{e.HResult:X8}");
            _timing.Line($"settings error type={e.GetType().Name} hr=0x{e.HResult:X8}");
            _recorder = null;
            _settings = null;
            return false;
        }
        WindowGlue.ApplyAppearance(_settings.RootElement, Appearance());
        TrackActivation(_settings);
        _settings.CancelRecording += () => _recorder?.Cancel();
        _settings.Reactivated += () => _ = RefreshLogin();
        var settings = _settings;
        var recorder = _recorder;
        settings.Gone += () =>
        {
            recorder?.Cancel();
            if (ReferenceEquals(_recorder, recorder))
            {
                _recorder = null;
            }
            if (ReferenceEquals(_settings, settings))
            {
                _settings = null;
            }
        };
        if (target is not null)
        {
            _ = _settings.OpenAt(target);
        }
        return true;
    }

    // A first open and a reopen of the hidden window alike: activated, timed, and brought forward by the
    // fallback when Windows did not let it come to the front by itself.
    private void BringSettingsForward(long started)
    {
        var window = _settings!;
        var hwnd = new Windows.Win32.Foundation.HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        window.Activate();
        var ms = (TimingProbe.Now() - started) * 1000.0 / TimingProbe.Frequency;
        // Activation is asynchronous: the fallback runs only for a window still not in front after the limit,
        // and never for one closed (hidden) meanwhile.
        _ = _timers!.Once(WindowGlue.ForegroundLimit, () =>
        {
            if (_settings != window || !window.IsShown)
            {
                return;
            }
            var direct = PInvoke.GetForegroundWindow() == hwnd;
            if (!direct)
            {
                _ = new Flash.App.Launcher.DirectForeground().BringToFront(hwnd);
            }
            _timing.Line($"settings key ms={ms:F1} via={(direct ? "direct" : "fallback")}");
        });
    }

    // The front app as the catalog names it: by its app id, or for an app without package identity by its
    // exe. Read only when an entry of the action list may name it.
    private string? FrontAppNameOf(uint process)
    {
        var lookup = new Flash.App.Platform.SourceAppResolver();
        return (lookup.Aumid(process) ?? lookup.ExeName(process)) is { } identity ? AppName(identity) : null;
    }

    private string? AppName(string identity) =>
        _catalog?.Entries.FirstOrDefault(e => string.Equals(e.Id, identity, StringComparison.OrdinalIgnoreCase)
            || (e.TargetPath is { } target && string.Equals(Path.GetFileName(target), identity, StringComparison.OrdinalIgnoreCase)))?.Name;

    private async Task RefreshLogin()
    {
        if (_login is not null)
        {
            await _login.RefreshAsync();
            if (_settings is not null)
            {
                _settings.OnSettingsChanged("ui");
            }
        }
    }

    private void StartWhatsNew()
    {
        if (_appState is null || _session is null)
        {
            return;
        }
        if (_timing.IsOn && Program.Switches.LastSeenVersion is { } seeded)
        {
            _appState.Set(Kit.Settings.WhatsNew.LastSeenKey, seeded);
        }
        var notesPath = _timing.IsOn && Program.Switches.ReleaseNotes is { } given ? given : Path.Combine(AppContext.BaseDirectory, "WhatsNew.md");
        string? notes = null;
        try
        {
            notes = File.Exists(notesPath) ? File.ReadAllText(notesPath) : null;
        }
        catch (IOException)
        {
            AppLog.Warn("release notes not read");
        }
        _whatsNew = new Kit.Settings.WhatsNew(_appState, PackageVersion(), notes);
        _whatsNew.Start();
        _session.WhatsNew = _whatsNew.RowWanted;
    }

    private static string PackageVersion()
    {
        try
        {
            var v = Windows.ApplicationModel.Package.Current.Id.Version;
            return $"{v.Major}.{v.Minor}.{v.Build}";
        }
        catch (InvalidOperationException)
        {
            return "0.0.0";
        }
    }

    private void ShowWhatsNewWindow()
    {
        if (_whatsNew is null)
        {
            return;
        }
        _whatsNew.MarkSeen();
        if (_session is not null)
        {
            _session.WhatsNew = false;
        }
        _prefetch?.Request();
        if (_whatsNewWindow is not null)
        {
            _ = WindowGlue.Activate(_whatsNewWindow);
            return;
        }
        _whatsNewWindow = new WhatsNewWindow(_whatsNew.Notes);
        WindowGlue.ApplyAppearance(_whatsNewWindow.RootElement, Appearance());
        TrackActivation(_whatsNewWindow);
        _whatsNewWindow.Gone += () => _whatsNewWindow = null;
        _ = WindowGlue.Activate(_whatsNewWindow);
    }

    // After the first scan settled: the welcome window, when this start may show it.
    private void MaybeShowWelcome()
    {
        if (_appState is null || !WelcomeModel.ShouldShow(_appState, _appStateWritable, _timing.IsOn, Program.Switches.WelcomeShow, Program.StartedAtLogin))
        {
            return;
        }
        ShowWelcome();
    }

    private void ShowWelcome()
    {
        if (_appState is null)
        {
            return;
        }
        if (_welcomeWindow is not null)
        {
            _ = WindowGlue.Activate(_welcomeWindow);
            return;
        }
        var registered = _hotkey?.Registered;
        // The hotkey cards write through the General page's model, so the welcome window applies the same
        // refusals, trial registration and overlap warning the Settings recorder does.
        var general = _coreClient is not null ? new GeneralPageModel(_coreClient, SettingsServicesNow()) : null;
        general?.Reload();
        var services = new WelcomeServices
        {
            Model = new WelcomeModel(_appState),
            Registered = registered,
            ShortcutLine = WelcomeModel.ShortcutLine(registered, _hotkey?.StatusText),
            Login = _login,
            Recorder = general is not null ? new ShortcutRecorder(() => HotkeyGate.Hold(HotkeyPauseGate.Recorder), () => HotkeyGate.Release(HotkeyPauseGate.Recorder), new WindowAnnouncer(this)) : null,
            SetHotkey = general is not null ? combo => (general.SetLauncherCombo(combo), general.WarningOf(GeneralPageModel.ShortcutControl)) : null,
            QuickLook = _spaceQuickLook,
            GameMode = _gameMode,
            Shell = _desktopShell,
            OpenLauncher = () => _controller?.Show(ShowSource.Tray),
        };
        _welcomeWindow = new WelcomeWindow(services);
        WindowGlue.ApplyAppearance(_welcomeWindow.RootElement, Appearance());
        TrackActivation(_welcomeWindow);
        _welcomeWindow.Gone += () =>
        {
            _welcomeWindow = null;
            general?.Dispose();
        };
        _ = WindowGlue.Activate(_welcomeWindow);
        _timing.Line("welcome shown=1");
    }

    // The notes draft is saved first, so a window that fails to close later cannot cost the typing.
    private void CloseSecondaryWindows()
    {
        try
        {
            DisposeNotes();
        }
        finally
        {
            _recorder?.CancelForQuit();
            _settings?.CloseForQuit();
            _settings = null;
            _whatsNewWindow?.Close();
            _welcomeWindow?.Close();
            CloseCalendarWindow();
            _pinOverlay?.UnpinAll();
            _fileShelf?.CloseAll();
            DisposeAllOverlays();
        }
    }

    // The actions panel is built at start inside the launcher's popup, so Ctrl+K creates nothing.
    private void StartActionsPanel()
    {
        _actions = new ActionPanelModel();
        ICoreClient client = (ICoreClient?)_coreClient ?? new NoCoreClient();
        _rowActions = new RowActionRunner(client, _session!, this);
        _actionsPanel = new ActionsPanel(_actions, _window!.ActionsHost)
        {
            Clicked = RunPanelItem,
        };
        _window!.RowShortcut = shortcut =>
        {
            if (shortcut == Flash.Kit.FileShelf.FileShelfAction.CreateRowAction().Shortcut && AddSelectedRowToFileShelf())
            {
                return true;
            }
            if (TryRunOverlayShortcut(shortcut))
            {
                return true;
            }
            return _rowActions.RunShortcut(shortcut);
        };
        _window.NameOfProcess = FrontAppNameOf;
        // Every symbol a row may draw must map to a Symbol member, or that row would draw no icon.
        var unmapped = Flash.Kit.Icons.RowGlyphs.AllNames.Count(n => SymbolNames.Of(n) is null);
        if (unmapped > 0)
        {
            AppLog.Warn($"row symbols not mapped count={unmapped}");
        }
        WindowGlue.ApplyAppearance(_actionsPanel.RootElement, Appearance());
        _window!.ActionsOpen = () => _actions.IsOpen;
        _window.QuickAiTab = QuickAiTabEnabled;
        _window.OpenQuickAi = OpenQuickAiFromLauncher;
        _window.InlineAiSource = () => _ai;
        _window.ShowingPanel = CaptureFrontForAi;
        _window.PasteInlineAnswer = PasteInlineAnswer;
        _window.OpenAiChat = chatId => ShowAiChat(chatId);
        _window.ToggleActions = ToggleActionsPanel;
        _window.ActionsKey = PanelKeyPressed;
        _window.ActionsText = text =>
        {
            _actions.Type(text);
            _actionsPanel.Render();
        };
        _window.OpenSettings = () =>
        {
            ((IActionHost)this).HideForAction();
            OpenSettingsWindow();
        };
        _window.BeforeHide = HideActionsPanel;
    }

    private void ToggleActionsPanel()
    {
        if (_actions is null || _actionsPanel is null || _session is null || _window is null)
        {
            return;
        }
        if (_actions.IsOpen)
        {
            HideActionsPanel();
            return;
        }
        var row = _session.Block is { Count: > 0 } block && _session.Selection < block.Count ? block.Record(_session.Selection) : null;
        if (row is null)
        {
            return;
        }
        IReadOnlyList<RowAction> actions = _session.SelectedActions(fresh: true);
        List<RowAction>? extended = null;
        if (Flash.Kit.PinOverlay.PinOverlayAction.IsEligibleImageRow(row.Kind, row.IconKey, row.IconKey))
        {
            extended ??= new List<RowAction>(actions);
            extended.Add(Flash.Kit.PinOverlay.PinOverlayAction.CreateRowAction());
        }
        if (Flash.Kit.FileShelf.FileShelfAction.IsEligibleFileRow(row.Kind, _session.Scope, row.IconKey))
        {
            extended ??= new List<RowAction>(actions);
            extended.Add(Flash.Kit.FileShelf.FileShelfAction.CreateRowAction());
        }
        AppendOverlayActions(row, ref extended, actions);
        if (extended is not null)
        {
            actions = extended;
        }
        // Read again on every open: a pin since the footer last read the list turns Pin into Unpin.
        if (!_actions.Open(row.Title, actions, _window.FrontAppName()))
        {
            return;
        }
        _actionsPanel.ShowFor(_window.PanelElement.ActualWidth, _window.PanelElement.ActualHeight);
        if (_timing.IsOn)
        {
            var items = _actions.Items.Count;
            _actionsPanel.StampFirstFrame(frame => _timing.Line($"actions shown items={items} t_frame={frame}"));
        }
    }

    private bool PanelKeyPressed(PanelKeyName key)
    {
        if (_actions is null || _actionsPanel is null)
        {
            return false;
        }
        switch (_actions.Key(key))
        {
            case PanelKey.Close:
                HideActionsPanel();
                return true;
            case PanelKey.Run when _actions.SelectedItem is { } item:
                RunPanelItem(item);
                return true;
            case PanelKey.Handled:
                _actionsPanel.Render();
                return true;
            default:
                return false;
        }
    }

    // The panel hides first, then the entry runs exactly as its shortcut on the row would.
    private void RunPanelItem(PanelAction item)
    {
        if (Flash.Kit.PinOverlay.PinOverlayAction.IsMatch(item.Action))
        {
            HideActionsPanel();
            PinSelectedImageRow();
            return;
        }
        if (Flash.Kit.FileShelf.FileShelfAction.IsMatch(item.Action))
        {
            HideActionsPanel();
            _ = AddSelectedRowToFileShelf();
            return;
        }
        if (TryRunOverlayAction(item.Action))
        {
            return;
        }
        _rowActions?.Run(item.Action);
    }

    private void PinSelectedImageRow()
    {
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return;
        }
        var row = block.Record(_session.Selection);
        var path = ResolvePinnableImagePath(row);
        if (path is null)
        {
            return;
        }
        PinImageFile(path);
    }

    private string? ResolvePinnableImagePath(ResultRecord row)
    {
        if (row.Kind == RecordKinds.Screenshot && File.Exists(row.IconKey))
        {
            return row.IconKey;
        }
        return RowIconFile(row.IconKey);
    }

    private bool AddSelectedRowToFileShelf()
    {
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return false;
        }
        var row = block.Record(_session.Selection);
        if (!Flash.Kit.FileShelf.FileShelfAction.IsEligibleFileRow(row.Kind, _session.Scope, row.IconKey))
        {
            return false;
        }
        ((IActionHost)this).HideForAction();
        _fileShelf ??= new FileShelfController(
            Appearance,
            text => ((IActionPerformers)this).CopyText(text, _ => { }),
            path => ((IActionPerformers)this).RevealFile(path));
        _ = _fileShelf.AddPaths(new[] { row.IconKey }, openShelf: true);
        return true;
    }

    void IRowActionHost.ClosePanel() => HideActionsPanel();

    void IRowActionHost.CopyName(string title) => _executor?.CopyName(title);

    void IRowActionHost.ShowScope(SearchScope scope) => ((IActionHost)this).ShowScope(scope, openPanel: false);

    void IRowActionHost.OpenSettingsAt(SettingsTarget target)
    {
        ((IActionHost)this).HideForAction();
        OpenSettingsWindow(target);
    }

    void IRowActionHost.DismissWhatsNew()
    {
        _whatsNew?.MarkSeen();
        if (_session is not null)
        {
            _session.WhatsNew = false;
        }
        _prefetch?.Request();
    }

    void IRowActionHost.SetActionStatus(string? line) => ((IActionHost)this).SetActionStatus(line);

    bool IRowActionHost.ConfirmActionAsync(RowAction action, Action onConfirmed)
    {
        if (_window?.Content?.XamlRoot is not { } xamlRoot)
        {
            return false;
        }
        _ = ShowConfirmDialogAsync(xamlRoot, action, onConfirmed);
        return true;
    }

    private static async Task ShowConfirmDialogAsync(
        Microsoft.UI.Xaml.XamlRoot xamlRoot,
        RowAction action,
        Action onConfirmed)
    {
        var dialog = new Microsoft.UI.Xaml.Controls.ContentDialog
        {
            XamlRoot = xamlRoot,
            RequestedTheme = Look.ThemeApplier.ElementTheme,
            Title = action.ConfirmTitle,
            Content = action.ConfirmMessage.Length > 0 ? action.ConfirmMessage : action.Title,
            PrimaryButtonText = action.ConfirmPrimary.Length > 0 ? action.ConfirmPrimary : action.Title,
            CloseButtonText = "Cancel",
            DefaultButton = Microsoft.UI.Xaml.Controls.ContentDialogButton.Close,
        };
        var result = await dialog.ShowAsync();
        if (result == Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary)
        {
            onConfirmed();
        }
    }

    private void HideActionsPanel()
    {
        if (_actions?.IsOpen == true)
        {
            _actions.Close();
            _actionsPanel?.HidePanel();
        }
    }

    private sealed class WindowAnnouncer(IAnnouncerHost host) : IAnnouncer
    {
        public void Announce(string text) => host.Announce(text);
    }

    private sealed class ShellOpener : IShellOpener
    {
        public bool Open(string path) => ShellVerb("open", path);

        public bool OpenWith(string path) => ShellVerb("openas", path);
    }

    private static unsafe bool ShellVerb(string verb, string target)
    {
        fixed (char* v = verb)
        fixed (char* file = target)
        {
            var info = new Windows.Win32.UI.Shell.SHELLEXECUTEINFOW
            {
                cbSize = (uint)sizeof(Windows.Win32.UI.Shell.SHELLEXECUTEINFOW),
                fMask = PInvoke.SEE_MASK_FLAG_NO_UI,
                lpVerb = v,
                lpFile = file,
                nShow = (int)Windows.Win32.UI.WindowsAndMessaging.SHOW_WINDOW_CMD.SW_SHOWNORMAL,
            };
            if (PInvoke.ShellExecuteEx(&info))
            {
                return true;
            }
            AppLog.Warn($"shell verb failed error={System.Runtime.InteropServices.Marshal.GetLastPInvokeError()}");
            return false;
        }
    }
}
