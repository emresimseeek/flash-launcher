using System.Diagnostics;
using Flash.App.Platform;
using Flash.App.Shell;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.Calendar;
using Flash.Kit.Files;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Shell;
using Flash.Kit.Support;
using Windows.Win32;

namespace Flash.App;

public partial class App
{
    private PluginHostCallHandler? _pluginHostCalls;

    private void StartPluginHostCalls(Flash.Core.Core core)
    {
        var recordMode = Program.Switches.IsTestLaunch && Program.Switches.RecordSystemCommands;
        var uiQueue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _pluginHostCalls = new PluginHostCallHandler(
            (reqId, status, payload) => core.ReplyPluginHostCall(reqId, status, payload),
            recordMode,
            line => _timing.Line(line),
            new PluginHostCallPlatform
            {
                ListWindows = () =>
                {
                    var own = _window?.Handle ?? Windows.Win32.Foundation.HWND.Null;
                    return Win32WindowManager.EnumerateOpenWindows(own)
                        .Select(w => new PluginWindowSnapshot(w.Token, w.Title, string.Empty, string.Empty, w.ProcessId, false, false))
                        .ToList();
                },
                PlaceWindow = (id, cmd) => Win32WindowManager.FocusWindow(id) is null
                    && Win32WindowManager.PlaceWindow(PInvoke.GetForegroundWindow(), cmd, ScreenGap) is null,
                FocusWindow = id => Win32WindowManager.FocusWindow(id) is null,
                SendMediaCommand = name => PluginMediaKey(uiQueue, name),
                GetNowPlaying = PluginNowPlaying,
                NowPlayingCommand = PluginNowPlayingCommand,
            });
        try
        {
            core.SetPluginEnv(PluginHostCallHandler.CurrentEnv(isDark: true));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"plugin env send failed kind={e.Kind}");
        }
    }

    // A diff means something only against a list the core already holds, so the watchers, whose
    // signals become diffs, start once the first full sync has gone out.
    private void StartCatalog(Flash.Core.Core core)
    {
        var family = Windows.ApplicationModel.Package.Current.Id.FamilyName;
        _coreClient ??= new CoreClient(core);
        _catalog = new AppCatalog(_coreClient, family + "!Flash");
        _source = new AppsFolderSource(PackageIndex.Read);
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _scanWorker = new ScanWorker(_source, TimeSpan.FromMilliseconds(ScanTimeBoxMs), work =>
        {
            if (!queue.TryEnqueue(() => work()))
            {
                AppLog.Warn("scan result dropped: the app is quitting");
            }
        }, ApartmentState.STA, AppWatchers.RootStamps, new ManifestPackageSource());
        _launcher = new AppLauncher(OnShellLaunched, work =>
        {
            if (!queue.TryEnqueue(() => work()))
            {
                AppLog.Warn("launch result dropped: the app is quitting");
            }
        });
        _opener = new AppOpener(_catalog, _launcher, () => _scheduler?.Now());
        // A wake check's stamps can come back after quit began, when the worker takes no more requests.
        _scheduler = new RescanScheduler(_timers!, () =>
        {
            if (!_quitting)
            {
                _scanWorker.Request(OnRescan);
            }
        }, family, done =>
            ThreadPool.QueueUserWorkItem(_ =>
            {
                var stamps = AppWatchers.RootStamps();
                _ = queue.TryEnqueue(() =>
                {
                    if (!_quitting)
                    {
                        done(stamps);
                    }
                });
            }), families =>
            {
                if (!_quitting)
                {
                    _scanWorker.RequestPackages(families, result => OnPackageUpdate(result, families.Count));
                }
            });
        _watchers = new AppWatchers();
        _watchers.Changed += signal =>
        {
            if (signal is AppSignal.Package)
            {
                _source.PackagesChanged();
            }
            _ = queue.TryEnqueue(() => _scheduler?.OnSignal(signal));
        };
        // The app-wide RequestedTheme cannot change while running; the chosen theme fixes the polarity instead.
        var dark = Flash.Kit.Look.ActiveTheme.Current.IsDark;
        var pixels = IconNames.RequestPixels(LauncherWindow.LargestScale());
        _icons = new IconPass(() =>
        {
            _iconSource = new ShellIconSource();
            return new IconCache(_paths.Icons, _iconSource, pixels, dark);
        }, work =>
        {
            if (!queue.TryEnqueue(() => work()))
            {
                AppLog.Warn("icon result dropped: the app is quitting");
            }
        });
        _scanWorker.Request(OnStartupScan);
    }

    private void DrawIcons(IReadOnlyList<AppEntry> entries, bool first, string kind = "rescan")
    {
        if (entries.Count == 0 || _icons is null)
        {
            if (first)
            {
                SettlePart();
            }
            return;
        }
        _icons.Request(entries, result =>
        {
            foreach (var (id, file) in result.Files)
            {
                _iconFiles[id] = file;
            }
            foreach (var path in result.Replaced ?? [])
            {
                _window?.ForgetIcon(path);
            }
            if (first)
            {
                var seen = _iconSource?.Seen ?? default;
                _timing.Line($"icons drawn={result.Drawn} failed={result.Failed} rechecked={result.Rechecked} files={result.Files.Count} ms={result.Ms:F0} disabled={(result.Disabled ? 1 : 0)} straight={seen.Straight} premultiplied={seen.Premultiplied}");
                AppLog.Info($"icons drawn={result.Drawn} failed={result.Failed} rechecked={result.Rechecked} ms={result.Ms:F0}");
                SettlePart();
            }
            else
            {
                _timing.Line($"icons kind={kind} drawn={result.Drawn} failed={result.Failed} rechecked={result.Rechecked} replaced={result.Replaced?.Count ?? 0} ms={result.Ms:F0}");
            }
        });
    }

    // A rescan draws what changed, and checks again every icon whose version says nothing.
    private List<AppEntry> IconsAfterRescan(CatalogChange change)
    {
        var changed = new HashSet<string>(change.AddedOrChanged.Select(e => e.Id), StringComparer.OrdinalIgnoreCase);
        return [.. change.AddedOrChanged, .. (_catalog?.Entries ?? []).Where(e => e.IconVersionUnknown && !changed.Contains(e.Id))];
    }

    private void OnStartupScan(TimedScan result)
    {
        if (_quitting || _catalog is null)
        {
            return;
        }
        var change = _catalog.Apply(result.Scan);
        _model.Catalog = _catalog.Status;
        UpdateHolderNote();
        _window?.StatusChanged();
        _timing.Line($"scan kind=startup {ScanFields(result)}");
        DrawIcons(change.AddedOrChanged, first: true);
        // The first full app list can change what the home suggests.
        HomeMayHaveChanged();
        WriteReady();
        _scheduler!.Baseline(result.Stamps);
        _watchers!.Start();
        if (_timing.IsOn)
        {
            _ = _timers!.Once(TimeSpan.FromSeconds(2), () => _scanWorker?.Request(OnTimingRescan));
        }
    }

    private void OnTimingRescan(TimedScan result)
    {
        if (_quitting || _catalog is null)
        {
            return;
        }
        DrawIcons(IconsAfterRescan(_catalog.Apply(result.Scan)), first: false);
        _model.Catalog = _catalog.Status;
        _timing.Line($"rescan cpu_ns={result.CpuNs} wall_ns={result.WallNs} apps={_catalog.Entries.Count()}");
        _timing.Line($"scan kind=timing {ScanFields(result)}");
        SettlePart();
        // The per-family reader against the full scan just applied, on every timing start: a rule the
        // two disagree on shows up here before a package event ever relies on it.
        _checkScan = result.Scan as AppScan.Done;
        if (_checkScan is null)
        {
            // With no list to compare against, every packaged id would count as the reader's alone and
            // the step would blame the reader; the line names the scan instead.
            _timing.Line($"package-check families=0 apps=0 unreadable=0 differing=0 only_shell=0 only_manifest=0 problem=none result=no-scan scan={Outcome(result.Scan)} ms=0.0");
            SettlePart();
            return;
        }
        _scanWorker?.RequestPackages(null, OnPackageCheck);
    }

    // Count-only: which packaged ids and fields the reader and the AppsFolder scan disagree on. A family
    // the reader cannot place is counted and left out, so one odd package hides no other difference.
    private void OnPackageCheck(TimedScan result)
    {
        if (_quitting)
        {
            return;
        }
        int families = 0, apps = 0, unreadable = 0, differing = 0, onlyShell = 0, onlyManifest = 0;
        var problem = ProblemName(FamilyProblem.None);
        if (result.Scan is AppScan.Packages read)
        {
            var skipped = new HashSet<string>(read.Families.Where(f => f.Problem != FamilyProblem.None).Select(f => f.FamilyName), StringComparer.OrdinalIgnoreCase);
            // Ordinal: the core compares ids byte for byte, so a case difference is a difference.
            var manifest = new Dictionary<string, AppEntry>(StringComparer.Ordinal);
            foreach (var entry in read.Families.Where(f => f.Problem == FamilyProblem.None).SelectMany(f => f.Entries))
            {
                _ = manifest.TryAdd(entry.Id, entry);
            }
            var shell = new Dictionary<string, AppEntry>(StringComparer.Ordinal);
            foreach (var entry in (_checkScan?.Entries ?? []).Where(e => e.Kind == AppKind.Packaged && !skipped.Contains(e.Id[..e.Id.IndexOf('!', StringComparison.Ordinal)])))
            {
                _ = shell.TryAdd(entry.Id, entry);
            }
            families = read.Families.Count;
            apps = manifest.Count;
            unreadable = skipped.Count;
            onlyShell = shell.Keys.Count(id => !manifest.ContainsKey(id));
            onlyManifest = manifest.Keys.Count(id => !shell.ContainsKey(id));
            differing = manifest.Values.Count(m => shell.TryGetValue(m.Id, out var s)
                && (s.Name != m.Name || s.ModifiedMs != m.ModifiedMs || s.IconVersion != m.IconVersion));
            if (read.Families.FirstOrDefault(f => f.Problem != FamilyProblem.None) is { } first)
            {
                problem = ProblemName(first.Problem);
                AppLog.Info($"package check unreadable={unreadable} problem={ProblemName(first.Problem)} hr=0x{first.HResult:X8}");
            }
        }
        _checkScan = null;
        _timing.Line($"package-check families={families} apps={apps} unreadable={unreadable} differing={differing} only_shell={onlyShell} only_manifest={onlyManifest} problem={problem} result={Outcome(result.Scan)} ms={result.WallNs / 1e6:F1}");
        SettlePart();
    }

    // A package event's families, read again on the catalog worker. The wall time runs from the start
    // of that read to the end of the patch here, the core call included; the quiet window, any wait in
    // the worker's queue and the icon pass (its own line) are left out. The CPU comes in two parts, as
    // the work runs on two threads: the worker's read and this thread's patch.
    private void OnPackageUpdate(TimedScan result, int requested)
    {
        if (_quitting || _catalog is null || _scheduler is null)
        {
            return;
        }
        var read = result.Scan as AppScan.Packages;
        var patchCpu = ThreadCpu.Now();
        var change = read is null ? null : _catalog.Patch(read);
        var patchCpuNs = (ThreadCpu.Now() - patchCpu) * 100;
        var wallNs = result.StartedAt == 0 ? result.WallNs : (long)Stopwatch.GetElapsedTime(result.StartedAt).TotalNanoseconds;
        var apps = read?.Families.Sum(f => f.Entries.Count) ?? 0;
        var costs = $"cpu_ns={result.CpuNs} patch_cpu_ns={patchCpuNs} read_ns={result.WallNs} wall_ns={wallNs}";
        if (change is null)
        {
            _timing.Line($"package-update families={requested} apps={apps} sent=0 removed=0 result={Outcome(result.Scan)} fallback=1 {costs}");
            var problem = read?.Families.FirstOrDefault(f => f.Problem != FamilyProblem.None);
            var (reason, hr) = result.Scan switch
            {
                AppScan.Failed f => ("list", f.HResult),
                AppScan.TimedOut => ("timeout", 0),
                _ when problem is not null => (ProblemName(problem.Problem), problem.HResult),
                _ => ("before-first-scan", 0),
            };
            AppLog.Warn($"package read failed families={requested} problem={reason} hr=0x{hr:X8}");
            // What the reader could not answer, the full scan can: at once, not after another window.
            _scheduler.Finished(null);
            _scheduler.Now();
            return;
        }
        _model.Catalog = _catalog.Status;
        _opener?.AfterRescan();
        _model.Open = _opener?.Status;
        UpdateHolderNote();
        _scheduler.Finished(null);
        // A refused core call still returns the change (the catalog keeps the new state and sends all
        // of it on the next scan), so the counts alone would report a patch the list never got.
        var outcome = _catalog.Dirty ? "core-failed" : "0";
        AppLog.Info($"apps patched families={requested} sent={change.AddedOrChanged.Count} removed={change.Removed.Count} result={outcome}");
        _timing.Line($"package-update families={requested} apps={apps} sent={change.AddedOrChanged.Count} removed={change.Removed.Count} result={outcome} fallback=0 {costs}");
        // Only what changed: the unknown-version classic icons a full rescan checks again have nothing
        // to do with a package event.
        DrawIcons(change.AddedOrChanged, first: false, kind: "package");
    }

    private static string ProblemName(FamilyProblem problem) => problem switch
    {
        FamilyProblem.NoMain => "no-main",
        FamilyProblem.SeveralMains => "several-mains",
        FamilyProblem.Status => "status",
        FamilyProblem.Name => "name",
        FamilyProblem.Io => "io",
        _ => "none",
    };

    private static string Outcome(AppScan scan) => scan switch
    {
        AppScan.Done or AppScan.Packages => "0",
        AppScan.Failed f => $"0x{f.HResult:X8}",
        _ => "timeout",
    };

    private void OnRescan(TimedScan result)
    {
        if (_quitting || _catalog is null)
        {
            return;
        }
        DrawIcons(IconsAfterRescan(_catalog.Apply(result.Scan)), first: false);
        _model.Catalog = _catalog.Status;
        _opener?.AfterRescan();
        _model.Open = _opener?.Status;
        UpdateHolderNote();
        _scheduler?.Finished(result.Stamps);
        _timing.Line($"scan kind=change {ScanFields(result)}");
    }

    private string ScanFields(TimedScan result)
    {
        var (count, skipped) = result.Scan is AppScan.Done d ? (d.Entries.Count, d.SkippedWithoutId) : (0, 0);
        return $"result={Outcome(result.Scan)} cpu_ns={result.CpuNs} wall_ns={result.WallNs} items={count} skipped={skipped} chosen={_catalog?.Entries.Count() ?? 0} family_route={(_source?.FamilyRoute == true ? 1 : 0)} without_time={_source?.WithoutTime ?? 0} version_by_target={_source?.VersionByTarget ?? 0} packages={_source?.Packages} packages_ms={_source?.LastMs.Packages:F1} shell_ms={_source?.LastMs.Shell:F1} phases_ms={AppsFolderSource.TakePhases()}";
    }

    // Method names only, for the timing file: never a message, which can carry a path.
    private static string Frames(Exception e) =>
        string.Join(';', (e.StackTrace ?? "").Split('\n', StringSplitOptions.RemoveEmptyEntries).Take(4)
            .Select(l => l.Trim().Split(' ').ElementAtOrDefault(1) ?? ""));

    private static TimingProbe OpenTiming(string? path)
    {
        try
        {
            return TimingProbe.Open(path);
        }
        catch (IOException)
        {
            return TimingProbe.Off;
        }
        catch (UnauthorizedAccessException)
        {
            return TimingProbe.Off;
        }
    }

    private void StartLog()
    {
        try
        {
            Directory.CreateDirectory(_paths.Logs);
            Log.Initialize(_paths.Logs, LogLevel.Info);
        }
        catch (Exception e) when (e is FlashException or IOException or UnauthorizedAccessException or DllNotFoundException)
        {
            // Flash runs without a log file; the core's own start reports a missing library.
        }
    }

    private void StartCore()
    {
        try
        {
            AppLog.Info($"Flash {typeof(App).Assembly.GetName().Version} on Windows {Environment.OSVersion.Version.Build}, abi {FlashCore.AbiVersion()}, core {FlashCore.BuildVersion()}");
        }
        catch (DllNotFoundException)
        {
            // CoreStart reports a missing core in the status line.
        }
        var start = CoreStart.Open(_paths.Data, OnCoreEvent, SynchronizationContext.Current, _secrets, CoreStart.ResolveBoxHelper(AppContext.BaseDirectory));
        _core = start.Core;
        _coreClient = _core is not null ? new CoreClient(_core) : null;
        _startError = start.Error;
        _startErrorKind = start.ErrorKind;
        if (_core is not null)
        {
            StartPluginHostCalls(_core);
        }
    }

    // A taken shortcut whose holder is likely another Flash in this session says so instead of
    // blaming another app.
    private string? HotkeyStatus(HotKeyOutcome outcome)
    {
        if (outcome == HotKeyOutcome.Registered || _hotkey is null)
        {
            return null;
        }
        if (outcome != HotKeyOutcome.Taken || FlashInstances.OwnSession() is not { } session)
        {
            return _hotkey.StatusText;
        }
        return FlashInstances.TakenStatus(_hotkey.StatusText!, FlashInstances.OthersInSession(FlashInstances.Read(), Environment.ProcessId, session));
    }

    // The note is about the combo Flash holds (a kept one after a failed change included): one it could
    // not register has its own status line instead.
    private void UpdateHolderNote()
    {
        _holderNote = _hotkey?.Registered is { } combo && _catalog is not null && _uiState is not null
            ? KnownHolders.Note(combo, _catalog.Entries.Select(e => (e.Id, e.Name)), _uiState)
            : null;
        if (_holderNote is not null)
        {
            // That a note exists, never the app's name or the combo.
            AppLog.Info("launcher hotkey: an installed app uses the same combo by default");
        }
    }

    // The core's delivery swallows a handler's exception, so it is recorded here first.
    private void OnCoreEvent(FlashEvent e)
    {
        try
        {
            HandleCoreEvent(e);
        }
        catch (Exception ex)
        {
            _timing.Line($"event-error type={ex.GetType().Name} hr=0x{ex.HResult:X8} at={Frames(ex)}");
            AppLog.Error($"event handler failed type={ex.GetType().Name} hr=0x{ex.HResult:X8}");
            throw;
        }
    }

    private void HandleCoreEvent(FlashEvent e)
    {
        if (_core is null)
        {
            if (e is ResultsEvent dropped)
            {
                dropped.Block.Dispose();
            }
            return;
        }
        switch (e)
        {
            case ResultsEvent r:
                if (_session is { } session)
                {
                    session.OnResults(new CoreRowBlock(r.Block));
                }
                else
                {
                    r.Block.Dispose();
                }
                break;
            case ResultsStaleEvent:
                if (_session is { IsHome: true } || _controller?.IsVisible != true)
                {
                    HomeMayHaveChanged();
                }
                else
                {
                    _session?.ResultsStale(visible: true);
                }
                break;
            case AccountChangedEvent:
                // Only the snapshot is read again, by the page and the card on screen; no refresh is asked from here.
                _settings?.OnAccountChanged();
                break;
            case SettingsChangedEvent { Section: "home" }:
                HomeMayHaveChanged();
                _settings?.OnSettingsChanged("home");
                break;
            case SettingsChangedEvent { Section: "ui" } when _session is not null:
                _session.ModeChanged(WindowModes.Parse(ReadSetting("ui.window_mode")), _controller?.IsVisible == true);
                HomeMayHaveChanged();
                ApplyAppearance();
                _settings?.OnSettingsChanged("ui");
                break;
            case SettingsChangedEvent { Section: "commands" } when _hotkey is not null:
                var outcome = _hotkey.Apply(CoreStart.HotkeySetting(_core));
                _model.HotkeyError = HotkeyStatus(outcome);
                UpdateHolderNote();
                _window?.StatusChanged();
                _timing.Line($"hotkey status={(outcome == HotKeyOutcome.Registered ? 0 : Math.Max(_hotkey.Error, 1))}");
                ApplyCommandHotkeys();
                _settings?.OnSettingsChanged("commands");
                break;
            case SettingsChangedEvent { Section: "clipboard" }:
                OnClipboardSettingsChanged();
                _settings?.OnSettingsChanged("clipboard");
                break;
            case SettingsChangedEvent { Section: "snippets" }:
                EvaluateSnippets();
                _settings?.OnSettingsChanged("snippets");
                break;
            case SettingsChangedEvent { Section: "files" }:
                _files?.OnSettingsChanged("files");
                _settings?.OnSettingsChanged("files");
                break;
            case SettingsChangedEvent ergonomic when IsErgonomicSection(ergonomic.Section):
                OnErgonomicsSettingsChanged(ergonomic.Section);
                _settings?.OnSettingsChanged(ergonomic.Section);
                break;
            case SettingsChangedEvent { Section: "dictation" or "dictation_locale" }:
                OnDictationSettingsChanged();
                _settings?.OnSettingsChanged("dictation");
                break;
            case SettingsChangedEvent { Section: "ai" or "ai_routing" } aiSection:
                OnAiSettingsChanged();
                _settings?.OnSettingsChanged(aiSection.Section);
                break;
            case SettingsChangedEvent { Section: "mcp" }:
                OnMcpSettingsChanged();
                _settings?.OnSettingsChanged("mcp");
                break;
            case SettingsChangedEvent studio when IsStudioSection(studio.Section):
                OnStudioSettingsChanged(studio.Section);
                break;
            case SettingsChangedEvent other:
                _settings?.OnSettingsChanged(other.Section);
                break;
            case ShortcutsDanglingChangedEvent:
                _settings?.OnSettingsChanged("commands");
                break;
            case IndexProgressEvent p:
                OnIndexProgress(p.Status);
                break;
            case BackgroundErrorEvent b:
                // The core logs it; the app only shows it. An index error is the Files page's line too.
                OnIndexError(b.Error);
                _model.BackgroundError = b.Error.Message;
                _window?.StatusChanged();
                break;
            case PluginActionEvent calendar when calendar.Plugin == CalendarForm.Owner && calendar.Origin == PluginActionOrigin.Scope:
                OnCalendarAction(calendar.Action);
                break;
            case PluginActionEvent pa:
                if (pa.Origin == PluginActionOrigin.Menu)
                {
                    _executor?.Perform(pa.Action, ActionOrigin.CommandHotkey);
                }
                else if (pa.Origin == PluginActionOrigin.Scope
                    && _controller?.IsVisible == true
                    && _session is { InPluginScope: true } pluginSession
                    && string.Equals(
                        SearchSession.BasePluginId(pluginSession.PluginId),
                        SearchSession.BasePluginId(pa.Plugin),
                        StringComparison.Ordinal))
                {
                    _executor?.Perform(pa.Action, ActionOrigin.Panel);
                }
                break;
            case PluginImageEvent image:
                _window?.PluginImageReady(image.Plugin, image.ImageRef);
                break;
            case PageStateEvent calendarState when calendarState.Plugin == CalendarForm.Owner:
                OnCalendarPageState(calendarState.PageNo);
                break;
            case PageStateEvent ps:
                _pluginPage?.RefreshState(ps.Plugin, ps.PageNo);
                _pdfDriver?.OnPageState(ps.Plugin, ps.PageNo);
                break;
            case CalendarChangedEvent:
                OnCalendarChanged();
                break;
            case PluginsChangedEvent:
                _pluginMenus?.RefreshAll();
                _settings?.OnSettingsChanged("plugins");
                break;
            case PluginHostCallEvent req:
                _pluginHostCalls?.Handle(req);
                break;
            case PluginToastEvent toast:
                _pluginToast?.Show(toast);
                break;
            case StoreChangedEvent:
                _store?.OnStoreChanged();
                if (_session is { Scope: SearchScope.Store or SearchScope.StoreSource or SearchScope.StorePublish })
                {
                    _session.SetQuery(_session.Text);
                }
                break;
            case StoreNoticeEvent notice:
                _store?.OnStoreNotice(notice);
                break;
            case NotesChangedEvent:
                OnNotesChanged();
                break;
            case DictationChangedEvent:
                _settings?.OnSettingsChanged("dictation");
                break;
            case AiChangedEvent:
                OnAiChangedEvent();
                break;
            case McpChangedEvent:
                OnMcpChangedEvent();
                break;
            case StudioChangedEvent:
                OnStudioChangedEvent();
                break;
            case AgentsChangedEvent:
                OnAgentsChangedEvent();
                break;
            case OAuthChangedEvent oauth:
                _settings?.OnSettingsChanged("plugins");
                OnConnectOAuthChanged(oauth.Plugin);
                break;
            case PluginMenuChangedEvent pm:
                _pluginMenus?.RefreshPlugin(pm.Plugin);
                break;
            default:
                break;
        }
    }

    void IOwnerEvents.OnHotkey(int id)
    {
        if (id != Win32HotkeyRegistrar.LauncherId)
        {
            if (_commandHotkeys?.Dispatch(id) is { } combo)
            {
                OnCommandHotkey(combo);
            }
            return;
        }
        if (_controller is null || _window is null)
        {
            return;
        }
        _window.HandlerStamp = TimingProbe.Now();
        _controller.Toggle(ShowSource.Hotkey);
        VerifyKeys();
        // A toggle that hid the panel must not leave its stamp for the next show from the tray.
        _window.HandlerStamp = 0;
    }

    void IOwnerEvents.OnTrayCallback(uint notification, int anchorX, int anchorY)
    {
        if (_controller is null || _owner is null)
        {
            return;
        }
        if (notification is PInvoke.NIN_SELECT or (PInvoke.NIN_SELECT | 1))
        {
            _controller.Show(ShowSource.Tray);
        }
        else if (notification == PInvoke.WM_CONTEXTMENU)
        {
            var note = _holderNote;
            var items = TrayMenuModel.Items(_hotkey?.Registered?.Display, _model.Current?.Text, note?.Text, _core is null ? null : _expandOn, CalendarUpNextSection(), McpTraySection());
            if (note is not null && _uiState is not null)
            {
                // Shown once per app and combo: recorded as soon as the menu carries it.
                KnownHolders.MarkShown(note, _uiState);
                _holderNote = null;
            }
            var chosen = TrayMenu.Show(_owner.Handle, items, anchorX, anchorY);
            Run(chosen?.Command ?? TrayCommand.None, chosen?.Argument ?? "");
        }
    }

    void IOwnerEvents.OnTaskbarCreated()
    {
        OnDockTaskbarCreated();
        RestoreTrayPlayer();
        if (_tray is null)
        {
            return;
        }
        var result = _tray.OnTaskbarCreated(TaskbarTheme.IsLight());
        _timing.Line($"tray added={result}");
        if (result != 0)
        {
            AppLog.Warn("tray icon not added again");
        }
    }

    void IOwnerEvents.OnSettingChanged(string? area)
    {
        if (area == "ImmersiveColorSet" && _tray is not null)
        {
            _tray.OnThemeChanged(TaskbarTheme.IsLight());
            _timing.Line($"tray glyph={(_tray.Glyph == TrayGlyph.ForLightTaskbar ? "light-taskbar" : "dark-taskbar")}");
        }
    }

    void IOwnerEvents.OnSessionChanged(uint code)
    {
        if (code == PInvoke.WTS_SESSION_LOCK)
        {
            _controller?.Hide(HideReason.SessionLock);
            OnOverlaySessionLocked();
            LockKeys(true);
            _files?.OnSessionChanged(SessionChange.Lock);
            ErgonomicsSuspended();
        }
        else if (code == PInvoke.WTS_CONSOLE_CONNECT || code == PInvoke.WTS_REMOTE_CONNECT)
        {
            _files?.OnSessionChanged(code == PInvoke.WTS_CONSOLE_CONNECT ? SessionChange.ConsoleConnect : SessionChange.RemoteConnect);
        }
        else if (code == PInvoke.WTS_SESSION_UNLOCK)
        {
            _files?.OnSessionChanged(SessionChange.Unlock);
            _scheduler?.OnWake();
            LockKeys(false);
            EvaluateSnippets();
        }
    }

    void IOwnerEvents.OnPowerBroadcast(uint code)
    {
        if (code == PInvoke.PBT_APMSUSPEND)
        {
            _controller?.Hide(HideReason.Suspend);
            OnOverlaySessionLocked();
            ErgonomicsSuspended();
            SuspendKeys(true);
        }
        else if (code == PInvoke.PBT_APMRESUMEAUTOMATIC)
        {
            _commandHotkeys?.ReRegisterAll();
            _scheduler?.OnWake();
            _files?.OnResume();
            ErgonomicsResumed();
            SuspendKeys(false);
            EvaluateSnippets();
        }
    }

    void IOwnerEvents.OnDisplayChanged()
    {
        _controller?.Hide(HideReason.DisplayChange);
        OnOverlayDisplayChanged();
    }

    void IOwnerEvents.OnQuitRequested() => Quit();

    // Best effort: the session may end before every step has run.
    void IOwnerEvents.OnSessionEnding()
    {
        // Before the quit: the session may end before the quit reaches the shell surfaces.
        ReleaseShellReservations();
        Quit();
    }
}
