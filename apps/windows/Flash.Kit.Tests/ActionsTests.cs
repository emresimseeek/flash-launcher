using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>Records what the executor asks of the launcher.</summary>
internal sealed class FakeActionHost : IActionHost
{
    public List<string> Calls { get; } = [];

    public bool Foreground { get; set; } = true;

    public string? Status { get; private set; }

    public void HideForAction() => Calls.Add("hide");

    public void ShowClipboardScope(bool openPanel) => Calls.Add($"clipboard open={openPanel}");

    public void ReShowWithMessage(string line) => Calls.Add($"reshow {line}");

    public bool PanelHasForeground => Foreground;

    public void HideReShown() => Calls.Add("hide reshown");

    public void SetActionStatus(string? line)
    {
        Status = line;
        Calls.Add($"status {line ?? "-"}");
    }

    public bool InPluginSurface { get; set; }

    public void ShowPanelToast(string line, bool failed) => Calls.Add($"toast {line} failed={failed}");

    public void OpenWebPanel(string url, string initialTitle) => Calls.Add($"web-panel {url} title={initialTitle}");
}

/// <summary>Records which performer ran; each can be told to fail.</summary>
internal sealed class FakePerformers : IActionPerformers
{
    public List<string> Calls { get; } = [];

    public string? Fail { get; set; }

    public bool UrlOpens { get; set; } = true;

    private string? Record(string call)
    {
        Calls.Add(call);
        return Fail;
    }

    public void OpenApp(string id) => Calls.Add($"open-app {id}");

    public string? OpenFile(string path) => Record($"open-file {path}");

    public string? RevealFile(string path) => Record($"reveal {path}");

    public bool OpenUrl(Uri url)
    {
        Calls.Add($"open-url {url}");
        return UrlOpens;
    }

    public void CopyText(string text, Action<string?> done) => done(Record($"copy-text {text}"));

    public void CopyConcealed(string text, Action<string?> done) => done(Record($"copy-concealed {text}"));

    public void PasteText(string text, Action<string?> done) => done(Record($"paste-text {text}"));

    public void PasteCalcResult(string text, Action<string?> done) => done(Record($"paste-calc {text}"));

    public void PasteClip(string id, Action<string?> done) => done(Record($"paste-clip {id}"));

    public void CopyClip(string id, Action<string?> done) => done(Record($"copy-clip {id}"));

    public void OpenSettings() => Calls.Add("settings");

    public void ShowWhatsNew() => Calls.Add("whats-new");

    public void Quit() => Calls.Add("quit");

    public void ReloadApps() => Calls.Add("reload-apps");

    public void StartQuickCapture(bool isInstantCopy) => Calls.Add($"quick-capture instant={isInstantCopy}");

    public void OpenCalendarWindow(string eventKey) => Calls.Add($"calendar {eventKey}");

    public void OpenNotesWindow(string target) => Calls.Add($"notes {target}");
}

/// <summary>Records the system calls in order; the worker and UI hops run inline or are queued.</summary>
internal sealed class SpySystemApi : ISystemApi
{
    public List<string> Calls { get; } = [];

    public bool ModernStandby { get; set; }

    public int Error { get; set; }

    public int RecycleResult { get; set; }

    public int LockWorkStation() => Log("lock", Error);

    public bool IsModernStandby() => ModernStandby;

    public (int Error, IDisposable? Restore) EnableShutdownPrivilege()
    {
        Calls.Add("privilege on");
        return (0, new Restore(Calls));
    }

    public int Suspend() => Log("suspend", Error);

    public int ExitWindows(uint flags, uint reason) => Log($"exit flags=0x{flags:X} reason=0x{reason:X}", Error);

    public void GrantOwnerForeground() => Calls.Add("foreground");

    public int EmptyRecycleBin(uint flags) => Log($"recycle flags={flags}", RecycleResult);

    public void StartScreenSaver() => Calls.Add($"screensaver thread={Environment.CurrentManagedThreadId}");

    public void TurnOffDisplays() => Calls.Add($"displays-off thread={Environment.CurrentManagedThreadId}");

    private int Log(string call, int result)
    {
        Calls.Add(call);
        return result;
    }

    private sealed class Restore(List<string> calls) : IDisposable
    {
        public void Dispose() => calls.Add("privilege restored");
    }
}

public sealed class ActionsTests
{
    private readonly FakeActionHost _host = new();
    private readonly FakePerformers _performers = new();
    private readonly FakeTimers _timers = new();
    private readonly List<string> _timing = [];

    private ActionExecutor Executor() => new(_host, _performers, new RecordingRunner(_timing.Add), _timers);

    public static TheoryData<uint, string> Kinds => new()
    {
        { 0, "" },
        { 1, "hide|open-app arg" },
        { 2, "hide|open-file arg" },
        { 3, "hide|open-url https://example.com/" },
        { 4, "hide|copy-text arg" },
        { 5, "hide|paste-text arg" },
        { 6, "hide|system arg" },
        { 7, "clipboard open=False" },
        { 8, "hide|paste-clip arg" },
        { 9, "hide|paste-calc arg" },
        { 10, "hide|reveal arg" },
        { 11, "hide" },
        { 28, "hide|copy-concealed arg" },
        { 59, "web-panel arg title=" },
        { 64, "hide|calendar arg" },
        { 76, "hide|notes arg" },
        { 99, "" },
    };

    [Theory]
    [MemberData(nameof(Kinds))]
    public void EveryActionKindRoutesToItsPerformer(uint kind, string expected)
    {
        var arg = kind switch
        {
            3 => "https://example.com/",
            7 => "clipboard",
            _ => "arg",
        };
        Executor().Perform(new FlashAction((FlashActionKind)kind, arg), ActionOrigin.Panel);
        var calls = _host.Calls.Concat(_performers.Calls).Concat(_timing).ToList();
        Assert.Equal(expected, string.Join('|', calls));
    }

    [Fact]
    public void AWebPageCarriesThePickedRowsTitle()
    {
        Executor().Perform(new FlashAction(FlashActionKind.OpenWebPanel, "https://example.com/"), ActionOrigin.Panel, "Example");
        Assert.Equal(["web-panel https://example.com/ title=Example"], _host.Calls);
        Assert.Empty(_performers.Calls);
    }

    [Fact]
    public void ItemRunsAfterThePanelHid()
    {
        var order = new List<string>();
        var host = new OrderedHost(order);
        var performers = new OrderedPerformers(order);
        new ActionExecutor(host, performers, new RecordingRunner(order.Add), _timers)
            .Perform(new FlashAction(FlashActionKind.OpenApp, "a"), ActionOrigin.Panel);
        Assert.Equal(["hide", "open"], order);
    }

    [Fact]
    public void CtrlEnterAlwaysActivatesThroughCoreWithAlternatePick()
    {
        var core = new FakeCore();
        var performed = new List<PickedAction>();
        var s = new SearchSession(core, _timers, performed.Add);
        s.TextChanged("p");
        s.OnResults(new FakeBlock(1, 1, ("Paint", SearchSession.AppKind), ("2+2", RecordKinds.Calculator)));
        s.Activate(Pick.Alternate);
        Assert.Single(core.Activated);
        Assert.Equal([Pick.Alternate], core.Picks);
        Assert.Single(performed);
        Assert.Equal(SearchSession.AppKind, performed[0].RecordKind);
        s.MoveDown();
        s.Activate(Pick.Alternate);
        Assert.Equal([Pick.Alternate, Pick.Alternate], core.Picks);
        Assert.Equal(2, performed.Count);
        Assert.Equal(RecordKinds.Calculator, performed[1].RecordKind);
    }

    [Fact]
    public void CtrlEnterOnAQuicklinkDelegatesToCore()
    {
        var core = new FakeCore();
        var performed = new List<PickedAction>();
        var s = new SearchSession(core, _timers, performed.Add);
        s.TextChanged("g");
        s.OnResults(new FakeBlock(1, 1, ("Google", RecordKinds.Quicklink)));
        s.Activate(Pick.Alternate);
        Assert.Equal([Pick.Alternate], core.Picks);
        Assert.Single(performed);
        s.Activate(Pick.Primary);
        Assert.Equal([Pick.Alternate, Pick.Primary], core.Picks);
    }

    [Fact]
    public void PendingCtrlEnterKeepsItsPick()
    {
        var core = new FakeCore();
        var performed = new List<PickedAction>();
        var s = new SearchSession(core, _timers, performed.Add);
        s.TextChanged("6*7");
        // Ctrl+Enter before the block arrives waits for it, and runs with the pick it asked for.
        s.Activate(Pick.Alternate);
        Assert.True(s.PendingEnter);
        core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "newer block", ""));
        s.OnResults(new FakeBlock(1, 1, ("42", RecordKinds.Calculator)));
        // The core had moved on: the retry keeps the pick too.
        Assert.True(s.PendingEnter);
        s.OnResults(new FakeBlock(2, 2, ("42", RecordKinds.Calculator)));
        Assert.Equal([Pick.Alternate, Pick.Alternate], core.Picks);
        Assert.Single(performed);
        Assert.Equal(Pick.Alternate, performed[0].Pick);
    }

    [Fact]
    public void ShowListStaysShownAndHotkeyOpensTheScope()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "clipboard"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "clipboard"), ActionOrigin.CommandHotkey);
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "elsewhere"), ActionOrigin.Panel);
        Assert.Equal(["clipboard open=False", "clipboard open=True"], _host.Calls);
    }

    [Fact]
    public void ReShownFailurePanelIsActivatedOrFallsBackToTheTray()
    {
        _performers.Fail = "Paste failed";
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.PasteText, "t"), ActionOrigin.Panel);
        Assert.Equal(["hide", "status Paste failed", "reshow Paste failed"], _host.Calls);
        Assert.Equal(ActionExecutor.ReShowLimit, _timers.Live.Single().Delay);
        _timers.FireAll();
        Assert.DoesNotContain("hide reshown", _host.Calls);

        // Not the foreground in time: hidden again; the line stays for the tray and the next show.
        _host.Calls.Clear();
        _host.Foreground = false;
        executor.Perform(new FlashAction(FlashActionKind.PasteText, "t"), ActionOrigin.Panel);
        _timers.FireAll();
        Assert.Equal(["hide", "status Paste failed", "reshow Paste failed", "hide reshown"], _host.Calls);
        Assert.Equal("Paste failed", _host.Status);

        // From a command hotkey only the tray carries it; the next success of the same kind clears it.
        _host.Calls.Clear();
        executor.Perform(new FlashAction(FlashActionKind.PasteText, "t"), ActionOrigin.CommandHotkey);
        Assert.Equal(["hide", "status Paste failed"], _host.Calls);
        _performers.Fail = null;
        executor.Perform(new FlashAction(FlashActionKind.CopyText, "t"), ActionOrigin.Panel);
        Assert.Equal("Paste failed", _host.Status);
        executor.Perform(new FlashAction(FlashActionKind.PasteText, "t"), ActionOrigin.Panel);
        Assert.Null(_host.Status);
    }

    [Fact]
    public void GoneItemShowsTheStatus()
    {
        var executor = Executor();
        executor.ReportGone("That shortcut's item is gone");
        Assert.Equal("That shortcut's item is gone", _host.Status);
        executor.Perform(new FlashAction(FlashActionKind.CopyText, "t"), ActionOrigin.Panel);
        Assert.Null(_host.Status);
    }

    [Fact]
    public void NonAppRowsShowTheirKindGlyph()
    {
        Assert.Null(RowGlyphs.For(RecordKinds.App, "Microsoft.Paint_8wekyb3d8bbwe!App"));
        foreach (var kind in new[] { RecordKinds.File, RecordKinds.Clip, RecordKinds.Snippet, RecordKinds.Calculator, RecordKinds.Quicklink, RecordKinds.Folder,
            RecordKinds.SettingsPane, RecordKinds.Window, RecordKinds.Timer, RecordKinds.CalendarEvent, RecordKinds.Note })
        {
            Assert.False(string.IsNullOrEmpty(RowGlyphs.For(kind, "")));
        }
        // A command draws the symbol of its icon key; a key this app has no symbol for draws the fallback.
        foreach (var (key, symbol) in RowGlyphs.ByIconKey)
        {
            Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, key));
        }
        Assert.Equal(RowGlyphs.CommandFallback, RowGlyphs.For(RecordKinds.Command, "a.later_command"));
        Assert.Null(RowGlyphs.For(200, ""));
    }

    [Fact]
    public void UnknownFlashCommandLogsOnly()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.FlashCommand, "not_a_command"), ActionOrigin.Panel);
        Assert.Empty(_performers.Calls);
        Assert.Null(_host.Status);
        foreach (var (name, call) in new[] { ("settings", "settings"), ("whats_new", "whats-new"), ("quit", "quit"), ("reload_apps", "reload-apps") })
        {
            executor.Perform(new FlashAction(FlashActionKind.FlashCommand, name), ActionOrigin.Panel);
            Assert.Equal(call, _performers.Calls[^1]);
        }
    }

    [Fact]
    public void CaptureProgramsStartQuickCaptureAfterTheHide()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.RunProgram, "capture:area"), ActionOrigin.Panel);
        Assert.Equal(["hide"], _host.Calls);
        Assert.Equal(["quick-capture instant=False"], _performers.Calls);
        executor.Perform(new FlashAction(FlashActionKind.RunProgram, "capture:copy"), ActionOrigin.CommandHotkey);
        Assert.Equal(["hide", "hide"], _host.Calls);
        Assert.Equal(["quick-capture instant=False", "quick-capture instant=True"], _performers.Calls);
        Assert.Null(_host.Status);

        // The launcher must be gone before the screen is frozen, or it would be in the picture.
        var order = new List<string>();
        new ActionExecutor(new OrderedHost(order), new OrderedPerformers(order), new RecordingRunner(order.Add), _timers)
            .Perform(new FlashAction(FlashActionKind.RunProgram, "capture:area"), ActionOrigin.Panel);
        Assert.Equal(["hide", "capture instant=False"], order);
    }

    [Fact]
    public void OtherProgramsStillRunNothing()
    {
        var executor = Executor();
        foreach (var key in new[] { "packages:x", "image_tools:{}", "capture:text", "capture:window", "capture:screen", "capture", "" })
        {
            executor.Perform(new FlashAction(FlashActionKind.RunProgram, key), ActionOrigin.Panel);
        }
        Assert.Empty(_performers.Calls);
        Assert.All(_host.Calls, call => Assert.Equal("hide", call));
        Assert.Null(_host.Status);
    }

    [Fact]
    public void ReloadAppsShowsTheCountUntilTheNextFlashCommand()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.FlashCommand, "reload_apps"), ActionOrigin.Panel);
        executor.ReportFinished(ActionExecutor.FoundAppsText(12));
        Assert.Equal("Found 12 apps", _host.Status);
        Assert.DoesNotContain(_host.Calls, c => c.StartsWith("reshow", StringComparison.Ordinal));
        Assert.Equal("Found 1 app", ActionExecutor.FoundAppsText(1));
        executor.Perform(new FlashAction(FlashActionKind.FlashCommand, "settings"), ActionOrigin.Panel);
        Assert.Null(_host.Status);
    }

    [Fact]
    public void BadUrlShowsTheStatus()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.OpenUrl, "not a url"), ActionOrigin.Panel);
        Assert.Empty(_performers.Calls);
        Assert.Equal("That link could not be opened", _host.Status);
        _performers.UrlOpens = false;
        executor.Perform(new FlashAction(FlashActionKind.OpenUrl, "https://example.com/"), ActionOrigin.Panel);
        Assert.Equal("That link could not be opened", _host.Status);
    }

    [Fact]
    public void ClipKindsPasteAndCopy()
    {
        var executor = Executor();
        executor.Perform(new FlashAction(FlashActionKind.PasteClip, "7"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.CopyClip, "7"), ActionOrigin.Panel);
        Assert.Equal(["paste-clip 7", "copy-clip 7"], _performers.Calls);
        Assert.Equal(["hide", "hide"], _host.Calls);
    }

    [Fact]
    public void RevealAppHidesThenShowsTheFile()
    {
        var order = new List<string>();
        var executor = new ActionExecutor(new OrderedHost(order), new OrderedPerformers(order), new RecordingRunner(order.Add), _timers);
        executor.RevealApp(@"C:\Apps\paint.exe");
        Assert.Equal(["hide", @"reveal C:\Apps\paint.exe"], order);
    }

    [Fact]
    public void RevealAppWithoutAFileDoesNothing()
    {
        var executor = Executor();
        executor.RevealApp(null);
        executor.RevealApp("");
        // A packaged app has no file of its own: the launcher stays and nothing runs.
        Assert.Empty(_host.Calls);
        Assert.Empty(_performers.Calls);
    }

    [Fact]
    public void CopyNameHidesThenCopies()
    {
        var order = new List<string>();
        var executor = new ActionExecutor(new OrderedHost(order), new OrderedPerformers(order), new RecordingRunner(order.Add), _timers);
        executor.CopyName("Paint");
        Assert.Equal(["hide", "copy Paint"], order);
    }

    [Fact]
    public void KindLabelsAreKeyedByRecordKindOnly()
    {
        Assert.Equal("Application", SearchSession.KindLabel(RecordKinds.App));
        Assert.Equal("Command", KindLabels.For(RecordKinds.Command));
        Assert.Equal("", KindLabels.For(200));
        // The map's only key is the record kind: no member takes a command's id or title.
        var parameters = typeof(KindLabels).GetMethods().Where(m => m.DeclaringType == typeof(KindLabels)).SelectMany(m => m.GetParameters());
        Assert.All(parameters, p => Assert.Equal(typeof(ushort), p.ParameterType));
    }

    [Fact]
    public void SystemNamesMapToTheirRoutes()
    {
        var api = new SpySystemApi();
        var runner = new SystemCommandRunner(api, work => work(), work => work());
        var lines = new List<string?>();
        foreach (var name in new[] { "lock", "sleep", "restart", "shut_down", "log_out", "empty_trash", "screen_saver", "sleep_displays", "eject_all" })
        {
            runner.Run(name, lines.Add);
        }
        var thread = Environment.CurrentManagedThreadId;
        Assert.Equal(
            [
                "lock",
                "privilege on", "suspend", "privilege restored",
                "privilege on", "exit flags=0x2 reason=0x80000000", "privilege restored",
                "privilege on", "exit flags=0x400009 reason=0x80000000", "privilege restored",
                "exit flags=0x0 reason=0x80000000",
                "foreground", "recycle flags=0",
                $"screensaver thread={thread}",
                $"displays-off thread={thread}",
            ],
            api.Calls);
        Assert.Equal([null, null, null, null, null, null, null, null, "Eject All Disks is not available on this PC"], lines);

        // A machine with the always-on low-power idle (Modern Standby) turns the display off instead of suspending.
        api.Calls.Clear();
        api.ModernStandby = true;
        runner.Run("sleep", lines.Add);
        Assert.Equal([$"displays-off thread={thread}"], api.Calls);
    }

    [Fact]
    public void PrivilegeIsEnabledThenRestored()
    {
        var api = new SpySystemApi { Error = 1314 };
        var runner = new SystemCommandRunner(api, work => work(), work => work());
        string? line = "";
        runner.Run("shut_down", l => line = l);
        Assert.Equal(["privilege on", "exit flags=0x400009 reason=0x80000000", "privilege restored"], api.Calls);
        Assert.Equal("Shut Down failed (error 1314)", line);
    }

    [Fact]
    public void ShutdownReasonIsNeverZero()
    {
        Assert.NotEqual(0u, SystemCommandRunner.PlannedReason);
        Assert.Equal(0x80000000u, SystemCommandRunner.PlannedReason);
        Assert.Equal(0x00400009u, SystemCommandRunner.ShutDownFlags);
        Assert.Equal(0u, SystemCommandRunner.RecycleBinFlags);
    }

    [Fact]
    public void TimingModeNeverBuildsTheLiveRunner()
    {
        var built = 0;
        ISystemCommandRunner Live()
        {
            built++;
            return new SystemCommandRunner(new SpySystemApi(), w => w(), w => w());
        }
        foreach (var args in new[] { "--timing-file t --system-runner record", "--timing-file t", "--timing-file t --system-runner live" })
        {
            var runner = SystemRunners.Choose(LaunchArguments.Parse(args), _timing.Add, Live);
            Assert.IsType<RecordingRunner>(runner);
            runner.Run("shut_down", _ => { });
        }
        Assert.Equal(0, built);
        Assert.Equal(["system shut_down", "system shut_down", "system shut_down"], _timing);
        Assert.IsType<SystemCommandRunner>(SystemRunners.Choose(LaunchArguments.Parse(""), _timing.Add, Live));
        Assert.Equal(1, built);
    }

    [Fact]
    public void SecondEmptyTrashWhilePendingIsRefused()
    {
        var api = new SpySystemApi { RecycleResult = unchecked((int)0x8000FFFF) };
        var worker = new Queue<Action>();
        var runner = new SystemCommandRunner(api, worker.Enqueue, work => work());
        var lines = new List<string?>();
        runner.Run("empty_trash", lines.Add);
        runner.Run("empty_trash", lines.Add);
        Assert.Equal(["Empty Recycle Bin is already waiting for your answer"], lines);
        worker.Dequeue()();
        Assert.Equal("The Recycle Bin is already empty", lines[^1]);
        api.RecycleResult = unchecked((int)0x80004005);
        runner.Run("empty_trash", lines.Add);
        worker.Dequeue()();
        Assert.Equal("Empty Recycle Bin failed (error 0x80004005)", lines[^1]);
    }

    [Fact]
    public void DisplayRoutesRunOnTheUiThread()
    {
        var api = new SpySystemApi();
        var worker = new Queue<Action>();
        var runner = new SystemCommandRunner(api, worker.Enqueue, work => work());
        runner.Run("screen_saver", _ => { });
        runner.Run("sleep_displays", _ => { });
        runner.Run("lock", _ => { });
        // The display routes ran at once on the calling (UI) thread; only the lock went to the worker.
        Assert.Equal(2, api.Calls.Count);
        Assert.Single(worker);
    }

    [Fact]
    public void SystemFailureTextsNameTheCommand()
    {
        var api = new SpySystemApi { Error = 5 };
        var runner = new SystemCommandRunner(api, work => work(), work => work());
        var lines = new List<string?>();
        foreach (var name in new[] { "lock", "sleep", "restart", "shut_down", "log_out" })
        {
            runner.Run(name, lines.Add);
        }
        Assert.Equal(["Lock failed (error 5)", "Sleep failed (error 5)", "Restart failed (error 5)", "Shut Down failed (error 5)", "Sign Out failed (error 5)"], lines);
    }

    [Fact]
    public void ReadyLineCarriesTheSafetySwitches()
    {
        Assert.Equal("runner=record settings_store=memory login_item=fake",
            LaunchArguments.Parse("--timing-file t --system-runner record --settings-store memory --no-login-item").SafetyFields());
        Assert.Equal("runner=unset settings_store=unset login_item=unset", LaunchArguments.Parse("--timing-file t").SafetyFields());
        // Without a timing file the test switches count for nothing.
        Assert.Equal("runner=unset settings_store=unset login_item=unset",
            LaunchArguments.Parse("--system-runner record --settings-store memory --no-login-item").SafetyFields());
    }

    private sealed class OrderedHost(List<string> order) : IActionHost
    {
        public void HideForAction() => order.Add("hide");

        public void ShowClipboardScope(bool openPanel) => order.Add("clipboard");

        public void ReShowWithMessage(string line) => order.Add("reshow");

        public bool PanelHasForeground => true;

        public void HideReShown() => order.Add("hide reshown");

        public void SetActionStatus(string? line)
        {
        }
    }

    private sealed class OrderedPerformers(List<string> order) : IActionPerformers
    {
        public void OpenApp(string id) => order.Add("open");

        public string? OpenFile(string path) => null;

        public string? RevealFile(string path)
        {
            order.Add($"reveal {path}");
            return null;
        }

        public bool OpenUrl(Uri url) => true;

        public void CopyText(string text, Action<string?> done)
        {
            order.Add($"copy {text}");
            done(null);
        }

        public void CopyConcealed(string text, Action<string?> done) => done(null);

        public void PasteText(string text, Action<string?> done) => done(null);

        public void PasteCalcResult(string text, Action<string?> done) => done(null);

        public void PasteClip(string id, Action<string?> done) => done(null);

        public void CopyClip(string id, Action<string?> done) => done(null);

        public void OpenSettings()
        {
        }

        public void ShowWhatsNew()
        {
        }

        public void Quit()
        {
        }

        public void ReloadApps()
        {
        }

        public void StartQuickCapture(bool isInstantCopy) => order.Add($"capture instant={isInstantCopy}");
    }
}
