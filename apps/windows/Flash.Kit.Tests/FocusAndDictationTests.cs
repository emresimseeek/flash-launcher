using System.Net;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.Dictation;
using Flash.Kit.Focus;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>Running apps the tests script; a close is recorded, never sent.</summary>
internal sealed class FocusApps : IRunningAppsSource
{
    public List<IdleAppCandidate> Running { get; } = [];

    public string? Front { get; set; }

    public List<string> Closed { get; } = [];

    public bool CloseTaken { get; set; } = true;

    public IReadOnlyList<IdleAppCandidate> RunningApps() => Running;

    public string? FrontmostAppId() => Front;

    public bool RequestClose(IdleAppCandidate app)
    {
        Closed.Add(app.AppId);
        return CloseTaken;
    }
}

/// <summary>The pairable tools as flags, with every call recorded.</summary>
internal sealed class FocusTools : IFocusPairedTools
{
    public List<string> Calls { get; } = [];

    public bool DimmerOn { get; set; }

    public bool AmbientPlaying { get; set; }

    public bool TimerRunning { get; set; }

    public void SetDimmer(bool on)
    {
        DimmerOn = on;
        Calls.Add($"dimmer {on}");
    }

    public void SetAmbient(bool on)
    {
        AmbientPlaying = on;
        Calls.Add($"ambient {on}");
    }

    public void StartTimer(int seconds, string label)
    {
        TimerRunning = true;
        Calls.Add($"timer {seconds > 0}");
    }

    public void StopTimer()
    {
        TimerRunning = false;
        Calls.Add("timer stop");
    }
}

/// <summary>A launcher that records targets.</summary>
internal sealed class FocusLauncher : IFocusRelauncher
{
    public List<string> Launched { get; } = [];

    public bool Launch(string target)
    {
        Launched.Add(target);
        return true;
    }
}

/// <summary>A Focus core that answers from a script, for transitions the real clock cannot reach in a test.</summary>
internal sealed class ScriptedFocusCore : IFocusCore
{
    public string StateJson { get; set; } = """{"status":"idle"}""";

    public List<string> Commands { get; } = [];

    public Func<string, string> Answer { get; set; } = _ => """{"status":"idle"}""";

    public string State() => StateJson;

    public string Command(string json)
    {
        Commands.Add(json);
        return Answer(json);
    }
}

/// <summary>A speech engine that returns a set transcript.</summary>
internal sealed class FakeEngine : IDictationEngine
{
    public string Transcript { get; set; } = "";

    public bool Starts { get; set; } = true;

    public bool ThrowsOnStop { get; set; }

    public List<string> Calls { get; } = [];

    public Action? OnStart { get; set; }

    public Task<bool> StartAsync(Action<double> level, CancellationToken ct = default)
    {
        Calls.Add("start");
        OnStart?.Invoke();
        level(0.5);
        return Task.FromResult(Starts);
    }

    public Task<string> StopAsync()
    {
        Calls.Add("stop");
        return ThrowsOnStop ? throw new InvalidOperationException("engine failed") : Task.FromResult(Transcript);
    }

    public Task CancelAsync()
    {
        Calls.Add("cancel");
        return Task.CompletedTask;
    }
}

/// <summary>The pill and the paste, recorded.</summary>
internal sealed class FakeSurface : IDictationSurface
{
    public List<string> Calls { get; } = [];

    public List<string> Inserted { get; } = [];

    public void Insert(string text, Action<string?> done)
    {
        Inserted.Add(text);
        done(null);
    }

    public void ShowPill(string style) => Calls.Add($"show {style}");

    public void PillLevel(double level) => Calls.Add("level");

    public void HidePill() => Calls.Add("hide");
}

/// <summary>An HTTP handler that answers every request with a set body or status.</summary>
internal sealed class FixedHandler(HttpStatusCode status, byte[] body, long? declaredLength = null) : HttpMessageHandler
{
    public int Requests { get; private set; }

    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
    {
        Requests++;
        var content = new ByteArrayContent(body);
        if (declaredLength is { } n)
        {
            content.Headers.ContentLength = n;
        }
        return Task.FromResult(new HttpResponseMessage(status) { Content = content });
    }
}

/// <summary>Flash Focus on Windows: enforcement, restore, pairing, the tray and the settings page, over the real
/// core where the clock allows and a scripted one where it does not.</summary>
public sealed class FocusAndDictationTests
{
    private const string Own = "flash.app!app";

    private static (Flash.Core.Core Core, CoreClient Client) RealCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    private static (FocusController Focus, FocusApps Apps, FocusTools Tools, FocusLauncher Launcher, FakeTimers Timers, List<string> Lines) Controller(
        IFocusCore core, Func<bool>? restore = null, long[]? clock = null)
    {
        var apps = new FocusApps();
        var tools = new FocusTools();
        var launcher = new FocusLauncher();
        var timers = new FakeTimers();
        var lines = new List<string>();
        var time = clock ?? [0];
        var focus = new FocusController(core, apps, launcher, tools, timers, lines.Add,
            launchPathOf: pid => pid switch
            {
                42 => @"C:\Apps\Slack\slack.exe",
                9 => @"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe",
                10 => @"C:\Program Files\WindowsApps\Contoso.Chat_1.0_x64__abc\slack.exe",
                _ => null,
            },
            restoreEnabled: restore, ownAppId: Own, clockMs: () => time[0]);
        return (focus, apps, tools, launcher, timers, lines);
    }

    [Fact]
    public void ABlockSessionClosesAListedAppRecordsItAndOpensItAgainAtTheEnd()
    {
        using var scratch = new Scratch("focus-block");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (focus, apps, tools, launcher, timers, _) = Controller(new CoreFocus(client));
            apps.Running.Add(new IdleAppCandidate("slack.exe", 42));
            apps.Running.Add(new IdleAppCandidate("notepad.exe", 7));

            Assert.True(focus.Start("social-distractions", 25));
            Assert.Equal(FocusStatus.Active, focus.Current.Status);
            Assert.Equal(FocusValues.Block, focus.Current.Mode);
            Assert.True(focus.NeedsForegroundWatch);
            Assert.Single(timers.Live);
            Assert.Contains("dimmer True", tools.Calls);

            focus.Foreground("notepad.exe");
            Assert.Empty(apps.Closed);
            focus.Foreground("slack.exe");
            Assert.Equal(["slack.exe"], apps.Closed);

            var state = FocusJson.State(client.FocusStateJson());
            var restore = Assert.Single(state.RestoreApps);
            Assert.Equal("slack.exe", restore.AppId);
            Assert.Equal(@"C:\Apps\Slack\slack.exe", restore.LaunchPath);
            Assert.Equal("slack", restore.Name);

            focus.Complete();
            Assert.Equal(FocusStatus.Idle, focus.Current.Status);
            Assert.Equal([@"C:\Apps\Slack\slack.exe"], launcher.Launched);
            Assert.False(tools.DimmerOn);
            Assert.Empty(timers.Live);
            Assert.False(focus.NeedsForegroundWatch);
        }
    }

    [Fact]
    public void AnAllowSessionClosesEverythingUnlistedButNeverFlashOrTheShell()
    {
        using var scratch = new Scratch("focus-allow");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (focus, apps, _, _, _, _) = Controller(new CoreFocus(client));
            foreach (var id in new[] { "code.exe", "notepad.exe", "explorer.exe", Own })
            {
                apps.Running.Add(new IdleAppCandidate(id, 1));
            }
            Assert.True(focus.Start("deep-coding", 30));
            Assert.Equal(FocusValues.Allow, focus.Current.Mode);

            foreach (var id in new[] { "code.exe", "explorer.exe", Own, "notepad.exe" })
            {
                focus.Foreground(id);
            }
            Assert.Equal(["notepad.exe"], apps.Closed);
            focus.Complete();
        }
    }

    [Fact]
    public void APackagedAppIsJudgedByItsExeNameTooAndOpensAgainThroughItsAumid()
    {
        using var scratch = new Scratch("focus-packaged");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            const string Terminal = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App";
            const string Chat = "Contoso.Chat_abc!App";
            var (focus, apps, _, launcher, _, _) = Controller(new CoreFocus(client));
            apps.Running.Add(new IdleAppCandidate(Terminal, 9));
            apps.Running.Add(new IdleAppCandidate(Chat, 10));

            Assert.True(focus.Start("deep-coding", 30));
            focus.Foreground(Terminal);
            Assert.Empty(apps.Closed);
            focus.Foreground(Chat);
            Assert.Equal([Chat], apps.Closed);
            focus.Complete();
            Assert.Equal([@"shell:AppsFolder\" + Chat], launcher.Launched);

            apps.Closed.Clear();
            Assert.True(focus.Start("social-distractions", 25));
            focus.Foreground(Terminal);
            focus.Foreground(Chat);
            Assert.Equal([Chat], apps.Closed);
            var restore = Assert.Single(FocusJson.State(client.FocusStateJson()).RestoreApps);
            Assert.Equal("", restore.LaunchPath);
            Assert.Equal("slack", restore.Name);
            focus.Complete();
        }
    }

    [Fact]
    public void ATickRedrawsOnlyTheSessionPartOfTheFocusPage()
    {
        var core = new ScriptedFocusCore { StateJson = """{"status":"active","remainingSeconds":90}""" };
        core.Answer = _ => """{"completed":false,"restoreApps":[],"state":{"status":"active","remainingSeconds":89}}""";
        var (focus, _, _, _, timers, _) = Controller(core);
        focus.Refresh();
        var model = new FocusPageModel(new SettingsCore(), new SettingsServices { Focus = focus });
        var full = 0;
        var session = 0;
        model.Changed += () => full++;
        model.SessionChanged += () => session++;
        timers.FireAll();
        Assert.Equal(0, full);
        Assert.Equal(1, session);
        Assert.Equal(89, model.State.RemainingSeconds);
        model.Dispose();
    }

    [Fact]
    public void ARepeatedSwitchInsideTheGapAsksOnlyOnce()
    {
        using var scratch = new Scratch("focus-gap");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            long[] clock = [1_000];
            var (focus, apps, _, _, _, _) = Controller(new CoreFocus(client), clock: clock);
            apps.Running.Add(new IdleAppCandidate("slack.exe", 42));
            Assert.True(focus.Start("social-distractions", 25));
            focus.Foreground("slack.exe");
            focus.Foreground("slack.exe");
            Assert.Single(apps.Closed);
            clock[0] += (long)FocusController.CloseGap.TotalMilliseconds + 1;
            focus.Foreground("slack.exe");
            Assert.Equal(2, apps.Closed.Count);
            focus.Complete();
        }
    }

    [Fact]
    public void SnoozeHoldsEnforcementAndAStrictPolicyRefusesItWithALine()
    {
        using var scratch = new Scratch("focus-snooze");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (focus, apps, _, _, _, lines) = Controller(new CoreFocus(client));
            apps.Running.Add(new IdleAppCandidate("slack.exe", 42));
            Assert.True(focus.Start("social-distractions", 25));
            Assert.True(focus.Current.CanSnooze);
            Assert.True(focus.Snooze());
            Assert.Equal(FocusStatus.Snoozed, focus.Current.Status);
            Assert.True(focus.Current.SnoozeRemainingSeconds > 0);
            focus.Foreground("slack.exe");
            Assert.Empty(apps.Closed);

            focus.PauseOrResume();
            Assert.Equal(FocusStatus.Paused, focus.Current.Status);
            Assert.False(focus.NeedsForegroundWatch);
            focus.PauseOrResume();
            Assert.Equal(FocusStatus.Active, focus.Current.Status);
            focus.Complete();

            client.SetSetting("focus.snooze_policy", "\"none\"");
            Assert.True(focus.Start("social-distractions", 25));
            Assert.False(focus.Current.CanSnooze);
            Assert.False(focus.Snooze());
            Assert.Equal(FocusStatus.Active, focus.Current.Status);
            Assert.Contains(lines, l => l.Contains("snooze", StringComparison.OrdinalIgnoreCase));
            focus.Complete();
        }
    }

    [Fact]
    public void PauseWithNoSessionSaysSoInsteadOfThrowing()
    {
        using var scratch = new Scratch("focus-idle-pause");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (focus, _, _, _, _, lines) = Controller(new CoreFocus(client));
            focus.PauseOrResume();
            Assert.Equal("No Focus session is running", lines[^1]);
            Assert.False(focus.Snooze());
            Assert.False(focus.IsTicking);
        }
    }

    [Fact]
    public void ToggleStartsThenCompletesAndRestores()
    {
        using var scratch = new Scratch("focus-toggle");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (focus, apps, _, launcher, _, _) = Controller(new CoreFocus(client));
            apps.Running.Add(new IdleAppCandidate("slack.exe", 42));
            focus.Toggle();
            Assert.True(focus.Current.IsRunning);
            focus.Foreground("slack.exe");
            focus.Toggle();
            Assert.False(focus.Current.IsRunning);
            Assert.Single(launcher.Launched);
        }
    }

    [Fact]
    public void CategoriesSaveExportDeleteAndImportRoundTripThroughTheCore()
    {
        using var scratch = new Scratch("focus-categories");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new FocusPageModel(client, new SettingsServices());
            model.Reload();
            var seeded = model.Categories.Count;
            Assert.True(seeded >= 3);

            Assert.True(model.SaveCategory(new FocusCategory
            {
                Name = "Exam Prep",
                Mode = FocusValues.Allow,
                Apps = FocusPageModel.ParseLines("winword.exe\nnotepad.exe\n\nwinword.exe"),
                Urls = ["docs.example.com"],
                PairAmbient = true,
            }));
            var saved = Assert.Single(model.Categories, c => c.Name == "Exam Prep");
            Assert.Equal(["winword.exe", "notepad.exe"], saved.Apps);
            Assert.False(string.IsNullOrEmpty(saved.Id));

            var exported = model.ExportCategories();
            Assert.NotNull(exported);
            Assert.Contains("Exam Prep", exported, StringComparison.Ordinal);

            Assert.True(model.DeleteCategory(saved.Id));
            Assert.DoesNotContain(model.Categories, c => c.Name == "Exam Prep");

            Assert.True(model.ImportCategories(exported!, replace: false));
            Assert.Contains(model.Categories, c => c.Name == "Exam Prep" && c.PairAmbient);
            Assert.Equal(seeded + 1, model.Categories.Count);

            Assert.False(model.ImportCategories("not json", replace: false));
            Assert.NotNull(model.ErrorOf("transfer"));

            var only = """[{"id":"solo","name":"Solo","mode":"block","apps":["game.exe"]}]""";
            Assert.True(model.ImportCategories(only, replace: true));
            Assert.Equal("Solo", Assert.Single(model.Categories).Name);
            Assert.False(model.SaveCategory(new FocusCategory { Name = "  " }));
            Assert.NotNull(model.ErrorOf("categories"));
        }
    }

    [Fact]
    public void FocusSettingsRoundTripAndTheCoreRefusesABadValue()
    {
        using var scratch = new Scratch("focus-settings");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new FocusPageModel(client, new SettingsServices());
            model.Reload();
            Assert.Equal(25, model.DefaultDuration);
            Assert.Equal(FocusValues.Block, model.DefaultMode);
            Assert.Equal("5m", model.SnoozePolicy);
            Assert.True(model.RestoreApps);
            Assert.True(model.TrayCountdown);

            model.SetDefaultDuration(45);
            model.SetDefaultMode(FocusValues.Allow);
            model.SetSnoozePolicy("10m");
            model.SetRestoreApps(false);
            model.SetPairDimmer(true);
            model.SetPairAmbient(true);
            model.SetPairPomodoro(true);
            model.SetTrayCountdown(false);

            var again = new FocusPageModel(client, new SettingsServices());
            again.Reload();
            Assert.Equal(45, again.DefaultDuration);
            Assert.Equal(FocusValues.Allow, again.DefaultMode);
            Assert.Equal("10m", again.SnoozePolicy);
            Assert.False(again.RestoreApps);
            Assert.True(again.PairDimmer && again.PairAmbient && again.PairPomodoro);
            Assert.False(again.TrayCountdown);
            Assert.Contains(45, again.DurationChoices);

            Assert.Throws<FlashException>(() => client.SetSetting("focus.default_mode", "\"sometimes\""));
            Assert.Throws<FlashException>(() => client.SetSetting("focus.default_duration_min", "0"));

            again.Start(null);
            Assert.Equal(FocusStatus.Active, again.State.Status);
            Assert.Equal("Focus started", again.SessionLine);
            again.Complete();
            Assert.Equal(FocusStatus.Idle, again.State.Status);
        }
    }

    [Fact]
    public void AnEndTheCoreFoundOutsideATickStillRestoresTheLastListUnderTheSetting()
    {
        var running = """{"status":"active","categoryName":"Deep","restoreApps":[{"app_id":"slack.exe","launch_path":"C:\\s.exe","name":"Slack"}],"pairDimmer":true,"remainingSeconds":60}""";
        var core = new ScriptedFocusCore { StateJson = running };
        var (focus, _, tools, launcher, timers, _) = Controller(core);
        focus.Refresh();
        Assert.True(focus.Current.IsRunning);
        Assert.True(tools.DimmerOn);
        Assert.True(focus.IsTicking);

        core.StateJson = """{"status":"idle"}""";
        focus.Refresh();
        Assert.Equal([@"C:\s.exe"], launcher.Launched);
        Assert.False(tools.DimmerOn);
        Assert.Empty(timers.Live);

        var off = new ScriptedFocusCore { StateJson = running };
        var (quiet, _, _, quietLauncher, _, _) = Controller(off, restore: () => false);
        quiet.Refresh();
        off.StateJson = """{"status":"idle"}""";
        quiet.Refresh();
        Assert.Empty(quietLauncher.Launched);
    }

    [Fact]
    public void ATickThatFindsTheSessionOverUsesTheCoresListAndStopsTicking()
    {
        var core = new ScriptedFocusCore { StateJson = """{"status":"active","remainingSeconds":1,"pairAmbient":true,"pairPomodoro":true}""" };
        core.Answer = json => json.Contains("\"tick\"", StringComparison.Ordinal)
            ? """{"completed":true,"restoreApps":[{"app_id":"Contoso.Chat_abc!App"}],"state":{"status":"idle"}}"""
            : """{"blocked":false}""";
        var (focus, _, tools, launcher, timers, lines) = Controller(core);
        focus.Refresh();
        Assert.True(tools.AmbientPlaying && tools.TimerRunning);
        timers.FireAll();
        Assert.Equal([@"shell:AppsFolder\Contoso.Chat_abc!App"], launcher.Launched);
        Assert.False(tools.AmbientPlaying || tools.TimerRunning);
        Assert.Empty(timers.Live);
        Assert.Equal("Focus complete", lines[^1]);
    }

    [Fact]
    public void AToolTheUserHadOnBeforeTheSessionStaysOn()
    {
        var core = new ScriptedFocusCore { StateJson = """{"status":"active","pairDimmer":true,"remainingSeconds":60}""" };
        var (focus, _, tools, _, _, _) = Controller(core);
        tools.DimmerOn = true;
        focus.Refresh();
        core.StateJson = """{"status":"idle"}""";
        focus.Refresh();
        Assert.True(tools.DimmerOn);
        Assert.Empty(tools.Calls);
    }

    [Theory]
    [InlineData("slack.exe", @"C:\Slack\slack.exe", @"C:\Slack\slack.exe")]
    [InlineData("Contoso.App_x!App", "", @"shell:AppsFolder\Contoso.App_x!App")]
    [InlineData("notepad.exe", "", "notepad.exe")]
    [InlineData("  ", "", null)]
    public void TheRestoreTargetPrefersThePathThenTheAppsFolder(string id, string path, string? expected) =>
        Assert.Equal(expected, FocusRestore.LaunchTarget(new RestoreApp(id, path)));

    [Fact]
    public void TheTrayShowsTheCountdownAndTheSessionCommandsOnlyWhileRunningAndShown()
    {
        var core = new ScriptedFocusCore { StateJson = """{"status":"paused","statusTitle":"Focus Paused: Deep — 10:00","snoozePolicy":"none"}""" };
        var (focus, _, _, _, _, _) = Controller(core);
        Assert.Null(focus.TrayStatus(true));
        Assert.Equal("Flash", focus.TrayTooltip(true));
        focus.Refresh();
        Assert.Null(focus.TrayStatus(false));
        Assert.Equal("Flash", focus.TrayTooltip(false));
        var status = focus.TrayStatus(true)!;
        Assert.Equal("Flash · Focus Paused: Deep — 10:00", focus.TrayTooltip(true));

        var items = TrayMenuModel.Items(null, null, null, focus: status);
        Assert.Equal("Focus Paused: Deep — 10:00", items[0].Title);
        Assert.Equal(TrayCommand.FocusPauseResume, items[1].Command);
        Assert.Equal("Resume Focus", items[1].Title);
        Assert.DoesNotContain(items, i => i.Command == TrayCommand.FocusSnooze);
        Assert.Contains(items, i => i.Command == TrayCommand.FocusComplete);
        Assert.DoesNotContain(TrayMenuModel.Items(null, null, null), i => i.Command == TrayCommand.FocusComplete);

        core.Answer = _ => """{"restoreApps":[],"state":{"status":"idle"}}""";
        Assert.True(focus.RunTray(TrayCommand.FocusComplete));
        Assert.False(focus.RunTray(TrayCommand.OpenFlash));
        Assert.False(focus.Current.IsRunning);
    }

    [Theory]
    [InlineData("focus.start")]
    [InlineData("focus.toggle")]
    [InlineData("focus.pause")]
    [InlineData("focus.complete")]
    [InlineData("focus.edit")]
    [InlineData("focus.categories")]
    [InlineData("dictation.dictate")]
    [InlineData("dictation.to_note")]
    [InlineData("dictation.history")]
    [InlineData("dictation.vocabulary")]
    public void EveryNewCommandHasItsOwnSymbol(string id) =>
        Assert.NotEqual(RowGlyphs.CommandFallback, RowGlyphs.For(RecordKinds.Command, id));

    [Fact]
    public void TheCoreListsTheTenNewCommands()
    {
        using var scratch = new Scratch("focus-commands");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var keys = client.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
            foreach (var id in new[] { "focus.start", "focus.toggle", "focus.pause", "focus.complete", "focus.edit", "focus.categories", "dictation.dictate", "dictation.to_note", "dictation.history", "dictation.vocabulary" })
            {
                Assert.Contains(id, keys);
            }
        }
    }

    // Dictation.

    [Fact]
    public void FormattingAppliesTheVocabularyAndTheTargetAppsStyle()
    {
        using var scratch = new Scratch("dictation-format");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var formal = DictationJson.Formatted(client.DictationCommandJson(DictationJson.Format("please check sqlite and graphql", "outlook.exe")));
            Assert.Equal("formal", formal.Style);
            Assert.Equal("Please check SQLite and GraphQL.", formal.Text);

            var casual = DictationJson.Formatted(client.DictationCommandJson(DictationJson.Format("shipping the build now.", "slack.exe")));
            Assert.Equal("casual", casual.Style);
            Assert.Equal("shipping the build now", casual.Text);

            var raw = DictationJson.Formatted(client.DictationCommandJson(DictationJson.Format("hello there", "slack.exe", "raw")));
            Assert.Equal("raw", raw.Style);

            var vocabulary = DictationJson.Vocabulary(client.DictationCommandJson(DictationJson.Op("default_vocabulary")));
            Assert.True(vocabulary.Count >= 50);

            client.SetSetting("dictation.vocabulary", "[\"Flashboard\"]");
            client.SetSetting("dictation.app_styles", "{ \"notepad.exe\" = \"code\" }");
            var custom = DictationJson.Formatted(client.DictationCommandJson(DictationJson.Format("open flashboard", "notepad.exe")));
            Assert.Equal("code", custom.Style);
            Assert.Contains("Flashboard", custom.Text, StringComparison.Ordinal);

            client.SetSetting("dictation.auto_styling", "false");
            Assert.Equal("raw", DictationJson.Formatted(client.DictationCommandJson(DictationJson.Format("hi", "outlook.exe"))).Style);
        }
    }

    [Fact]
    public async Task DictateCapturesTheTargetFirstDucksAndPutsTheAudioBackExactly()
    {
        using var scratch = new Scratch("dictation-run");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var output = new FakeOutput();
            var engine = new FakeEngine { Transcript = "please review the sqlite migration" };
            var surface = new FakeSurface();
            var order = new List<string>();
            engine.OnStart = () => order.Add("engine");
            var lines = new List<string>();
            var controller = new DictationController(engine, new MediaOutputDucker(output), surface, client.DictationCommandJson,
                client.NotesSave, () =>
                {
                    order.Add("front");
                    return "outlook.exe";
                }, () => DictationSettings.Read(client.GetSetting), lines.Add);

            Assert.True(await controller.StartAsync(DictationTarget.Cursor));
            Assert.Equal(["front", "engine"], order);
            Assert.Equal("outlook.exe", controller.TargetApp);
            Assert.Equal("formal", controller.Style);
            Assert.Equal(DictationPhase.Recording, controller.Phase);
            Assert.Equal(["volume 0.10"], output.Writes);
            Assert.Contains("show formal", surface.Calls);

            await controller.StopAsync();
            Assert.Equal(DictationPhase.Idle, controller.Phase);
            Assert.Equal(["volume 0.10", "volume 0.50", "mute False"], output.Writes);
            Assert.Equal(0.5f, output.Device.Volume);
            Assert.Equal("Please review the SQLite migration.", Assert.Single(surface.Inserted));
            Assert.Equal("hide", surface.Calls[^1]);

            var history = DictationJson.History(client.DictationCommandJson(DictationJson.HistoryList()));
            var item = Assert.Single(history);
            Assert.Equal("outlook.exe", item.AppId);
            Assert.Equal("formal", item.Style);
        }
    }

    [Fact]
    public async Task MuteCancelAndEngineFailureAllRestoreTheAudio()
    {
        var output = new FakeOutput { Device = new(0.8f, false, true, "Speakers") };
        var engine = new FakeEngine();
        var surface = new FakeSurface();
        var settings = new DictationSettings { Duck = DuckMode.Mute };
        var controller = new DictationController(engine, new MediaOutputDucker(output), surface,
            _ => """{"text":"","style":"raw"}""", (_, _) => "", () => "code.exe", () => settings, _ => { });

        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        Assert.True(output.Device.IsMuted);
        await controller.CancelAsync();
        Assert.False(output.Device.IsMuted);
        Assert.Equal(0.8f, output.Device.Volume);
        Assert.Equal(DictationPhase.Idle, controller.Phase);

        engine.Starts = false;
        output.Writes.Clear();
        Assert.False(await controller.StartAsync(DictationTarget.Cursor));
        Assert.False(output.Device.IsMuted);
        Assert.Equal(["mute True", "volume 0.80", "mute False"], output.Writes);

        engine.Starts = true;
        engine.ThrowsOnStop = true;
        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        await controller.StopAsync();
        Assert.False(output.Device.IsMuted);
        Assert.Empty(surface.Inserted);

        settings = new DictationSettings { Duck = DuckMode.Off };
        engine.ThrowsOnStop = false;
        output.Writes.Clear();
        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        Assert.Empty(output.Writes);
        await controller.CancelAsync();
    }

    [Fact]
    public async Task AnUnreadableVolumeIsNeverWrittenAndDictationOffDoesNothing()
    {
        var output = new FakeOutput { Device = new(null, false, false, null) };
        var engine = new FakeEngine();
        var controller = new DictationController(engine, new MediaOutputDucker(output), new FakeSurface(),
            _ => """{"text":"","style":"raw"}""", (_, _) => "", () => null, () => new DictationSettings(), _ => { });
        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        await controller.CancelAsync();
        Assert.Empty(output.Writes);

        var lines = new List<string>();
        var off = new DictationController(engine, new MediaOutputDucker(output), new FakeSurface(),
            _ => "{}", (_, _) => "", () => null, () => new DictationSettings { Enabled = false }, lines.Add);
        Assert.False(await off.StartAsync(DictationTarget.Cursor));
        Assert.Equal("Dictation is turned off in Settings", Assert.Single(lines));
    }

    [Fact]
    public async Task DictateToNoteSavesANoteAndKeepsHistoryOnlyWhenAllowed()
    {
        using var scratch = new Scratch("dictation-note");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var saved = new List<(string Title, string Body)>();
            var engine = new FakeEngine { Transcript = "remember to rotate the api keys before friday" };
            var surface = new FakeSurface();
            var controller = new DictationController(engine, new MediaOutputDucker(new FakeOutput()), surface, client.DictationCommandJson,
                (title, body) =>
                {
                    saved.Add((title, body));
                    return client.NotesSave(title, body);
                }, () => "notepad.exe", () => DictationSettings.Read(client.GetSetting), _ => { });

            Assert.True(await controller.StartAsync(DictationTarget.Note));
            await controller.StopAsync();
            var note = Assert.Single(saved);
            Assert.Contains("API", note.Body, StringComparison.Ordinal);
            Assert.Empty(surface.Inserted);
            Assert.Single(DictationJson.History(client.DictationCommandJson(DictationJson.HistoryList())));

            client.SetSetting("dictation.keep_history", "false");
            Assert.True(await controller.StartAsync(DictationTarget.Note));
            await controller.StopAsync();
            Assert.Single(DictationJson.History(client.DictationCommandJson(DictationJson.HistoryList())));

            engine.Transcript = "   ";
            Assert.True(await controller.StartAsync(DictationTarget.Note));
            await controller.StopAsync();
            Assert.Equal(2, saved.Count);
        }
    }

    [Fact]
    public async Task TheLocalEngineRefusesInsteadOfFallingBackToTheSystemRecognizer()
    {
        var engine = new FakeEngine();
        var lines = new List<string>();
        var output = new FakeOutput();
        var settings = new DictationSettings { Engine = DictationValues.WhisperLocal };
        var controller = new DictationController(engine, new MediaOutputDucker(output), new FakeSurface(),
            _ => """{"text":"","style":"raw"}""", (_, _) => "", () => "notepad.exe", () => settings, lines.Add);
        Assert.False(await controller.StartAsync(DictationTarget.Cursor));
        Assert.Empty(engine.Calls);
        Assert.Empty(output.Writes);
        Assert.Contains("System Speech", lines[^1], StringComparison.Ordinal);
        Assert.Null(DictationValues.EngineRefusal(new DictationSettings(), localRuntimeAvailable: false));
        Assert.Null(DictationValues.EngineRefusal(settings, localRuntimeAvailable: true));
    }

    [Theory]
    [InlineData("short line", "short line")]
    [InlineData("", "Dictation")]
    [InlineData("one two three four five six seven eight nine ten eleven twelve", "one two three four five six seven eight nine ten…")]
    public void ANotesTitleIsItsFirstWords(string text, string title) => Assert.Equal(title, DictationController.NoteTitle(text));

    [Fact]
    public void DictationSettingsHistoryAndVocabularyRoundTripThroughThePage()
    {
        using var scratch = new Scratch("dictation-page");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var copied = new List<string>();
            var services = new SettingsServices { CopyText = copied.Add, WhisperModels = new WhisperModelManager(Path.Combine(scratch.Path, "models")) };
            var model = new DictationPageModel(client, services);
            model.Reload();
            Assert.True(model.Settings.Enabled);
            Assert.Equal(DictationValues.SystemSpeech, model.Settings.Engine);
            Assert.Equal("toggle", model.HotkeyModeValue);
            Assert.Equal("duck", model.DuckValue);
            Assert.True(model.DefaultVocabulary.Count >= 50);
            Assert.Empty(model.History);

            model.SetEngine(DictationValues.WhisperLocal);
            model.SetWhisperModel("small");
            model.SetHotkeyMode("double_tap");
            model.SetDuck("mute");
            model.SetAutoStyling(false);
            Assert.True(model.AddTerm("Kubernetes Operator"));
            Assert.False(model.AddTerm("kubernetes operator"));
            Assert.True(model.SetAppStyle("winword.exe", "formal"));
            Assert.True(model.SetAppStyle("wt.exe", "nonsense"));

            var again = new DictationPageModel(client, services);
            again.Reload();
            Assert.Equal(DictationValues.WhisperLocal, again.Settings.Engine);
            Assert.Equal("small", again.Settings.WhisperModel);
            Assert.Equal(DictationHotkeyMode.DoubleTap, again.Settings.HotkeyMode);
            Assert.Equal(DuckMode.Mute, again.Settings.Duck);
            Assert.False(again.Settings.AutoStyling);
            Assert.Equal(["Kubernetes Operator"], again.Vocabulary);
            Assert.Contains(again.AppStyles, r => r.AppId == "winword.exe" && r.Value == "formal");
            Assert.Contains(again.AppStyles, r => r.AppId == "wt.exe" && r.Value == "raw");
            Assert.Contains("Download", again.EngineNote, StringComparison.Ordinal);

            Assert.True(again.RemoveTerm("Kubernetes Operator"));
            Assert.True(again.RemoveAppStyle("wt.exe"));
            Assert.Empty(again.Vocabulary);
            Assert.DoesNotContain(again.AppStyles, r => r.AppId == "wt.exe");

            Assert.Throws<FlashException>(() => client.SetSetting("dictation.engine", "\"cloud\""));
            Assert.Throws<FlashException>(() => client.SetSetting("dictation.app_styles", "{ \"x.exe\" = \"loud\" }"));

            foreach (var text in new[] { "first dictation", "second dictation" })
            {
                _ = client.DictationCommandJson(DictationJson.HistoryAdd(text, "notepad.exe", "raw", 900));
            }
            again.Reload();
            Assert.Equal(2, again.History.Count);
            Assert.Equal("second dictation", again.History[0].Text);
            again.Copy(0);
            Assert.Equal(["second dictation"], copied);
            Assert.True(again.DeleteHistory(0));
            Assert.Equal("first dictation", Assert.Single(again.History).Text);
            Assert.True(again.ClearHistory());
            Assert.Empty(again.History);
            Assert.False(again.DeleteHistory(0));
        }
    }

    [Fact]
    public void ToggleStartsAndStopsOnPresses()
    {
        var machine = new DictationStateMachine(DictationHotkeyMode.Toggle);
        Assert.Equal(DictationTrigger.Start, machine.KeyDown(0));
        Assert.Equal(DictationTrigger.None, machine.KeyDown(10));
        Assert.Equal(DictationTrigger.None, machine.KeyUp(20));
        Assert.Equal(DictationTrigger.Stop, machine.KeyDown(500));
        Assert.False(machine.IsRecording);
    }

    [Fact]
    public void HoldRecordsFromDownToUpAndIgnoresRepeat()
    {
        var machine = new DictationStateMachine(DictationHotkeyMode.Hold);
        Assert.Equal(DictationTrigger.Start, machine.KeyDown(0));
        Assert.Equal(DictationTrigger.None, machine.KeyDown(30));
        Assert.Equal(DictationTrigger.Stop, machine.KeyUp(900));
        Assert.Equal(DictationTrigger.None, machine.KeyUp(950));
        Assert.Equal(DictationTrigger.Start, machine.Command(1_000));
        Assert.Equal(DictationTrigger.Stop, machine.Command(2_000));
    }

    [Fact]
    public void DoubleTapNeedsTwoQuickPressesToStartAndOneToStop()
    {
        var machine = new DictationStateMachine(DictationHotkeyMode.DoubleTap);
        Assert.Equal(DictationTrigger.None, machine.KeyDown(0));
        machine.KeyUp(50);
        Assert.Equal(DictationTrigger.None, machine.KeyDown(1_000));
        machine.KeyUp(1_050);
        Assert.Equal(DictationTrigger.Start, machine.KeyDown(1_300));
        machine.KeyUp(1_350);
        Assert.Equal(DictationTrigger.Stop, machine.KeyDown(5_000));
        machine.KeyUp(5_050);
        Assert.Equal(DictationTrigger.None, machine.Command(6_000));
        Assert.Equal(DictationTrigger.Start, machine.Command(6_200));
        machine.Reset();
        Assert.False(machine.IsRecording);
        machine.SetMode(DictationHotkeyMode.Toggle);
        Assert.Equal(DictationTrigger.Start, machine.Command(7_000));
    }

    [Fact]
    public async Task AModelDownloadsIntoPlaceAndDeletes()
    {
        using var scratch = new Scratch("whisper-models");
        var body = new byte[4096];
        var handler = new FixedHandler(HttpStatusCode.OK, body);
        using var http = new HttpClient(handler);
        var models = new WhisperModelManager(Path.Combine(scratch.Path, "whisper"), http);
        Assert.False(models.IsInstalled("tiny"));
        Assert.StartsWith("Not downloaded", models.StatusLine("tiny"), StringComparison.Ordinal);
        Assert.Equal("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin", WhisperModelManager.SourceOf("tiny").ToString());

        Assert.True(await models.DownloadAsync("tiny", TestContext.Current.CancellationToken));
        Assert.True(models.IsInstalled("tiny"));
        Assert.Equal(4096, new FileInfo(models.PathOf("tiny")).Length);
        Assert.StartsWith("Installed", models.StatusLine("tiny"), StringComparison.Ordinal);
        Assert.True(await models.DownloadAsync("tiny", TestContext.Current.CancellationToken));
        Assert.Equal(1, handler.Requests);

        Assert.True(models.Delete("tiny"));
        Assert.False(models.IsInstalled("tiny"));
        Assert.False(models.Delete("tiny"));
        Assert.Empty(Directory.GetFiles(models.Folder));
    }

    [Fact]
    public async Task AFailedOrShortDownloadLeavesNothingBehind()
    {
        using var scratch = new Scratch("whisper-fail");
        using var refused = new HttpClient(new FixedHandler(HttpStatusCode.NotFound, []));
        var models = new WhisperModelManager(Path.Combine(scratch.Path, "whisper"), refused);
        Assert.False(await models.DownloadAsync("base", TestContext.Current.CancellationToken));
        Assert.False(models.IsInstalled("base"));

        using var empty = new HttpClient(new FixedHandler(HttpStatusCode.OK, []));
        var emptyModels = new WhisperModelManager(Path.Combine(scratch.Path, "whisper2"), empty);
        Assert.False(await emptyModels.DownloadAsync("base", TestContext.Current.CancellationToken));
        Assert.False(emptyModels.IsInstalled("base"));
        Assert.Empty(Directory.GetFiles(emptyModels.Folder));

        var offline = new WhisperModelManager(Path.Combine(scratch.Path, "whisper3"));
        Assert.False(await offline.DownloadAsync("small", TestContext.Current.CancellationToken));
        Assert.False(Directory.Exists(offline.Folder));
    }

    [Fact]
    public void ThePillDocksAtTheTopCentreAndScales()
    {
        var (x, y, w, h) = DictationPill.Bounds((0, 0, 1920, 1040), 1.0);
        Assert.Equal((790, 20, 340, 44), (x, y, w, h));
        var scaled = DictationPill.Bounds((100, 0, 1000, 600), 2.0);
        Assert.Equal(680, scaled.Width);
        Assert.Equal(100 + 160, scaled.X);
        Assert.Equal(40, scaled.Y);
        Assert.Equal("Formal", DictationPill.StyleBadge("formal"));
    }

    [Fact]
    public void DictationSettingsReadFallsBackToTheCoresDefaults()
    {
        var read = DictationSettings.Read(_ => null);
        Assert.True(read.Enabled && read.KeepHistory && read.AutoStyling);
        Assert.Equal(DictationValues.SystemSpeech, read.Engine);
        Assert.Equal("base", read.WhisperModel);
        Assert.Equal(DuckMode.Duck, read.Duck);
        var odd = DictationSettings.Read(key => key == "dictation.whisper_model" ? "\"huge\"" : key == "dictation.hotkey_mode" ? "\"hold\"" : null);
        Assert.Equal("base", odd.WhisperModel);
        Assert.Equal(DictationHotkeyMode.Hold, odd.HotkeyMode);
    }
}
