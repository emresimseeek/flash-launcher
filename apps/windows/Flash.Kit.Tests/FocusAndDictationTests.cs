using System.Net;
using System.Text;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.Dictation;
using Flash.Kit.Focus;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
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

    public List<string> Copied { get; } = [];

    /// <summary>The paste's line: null pastes, any text refuses.</summary>
    public string? InsertLine { get; set; }

    /// <summary>The copy's line: null copies, any text fails.</summary>
    public string? CopyLine { get; set; }

    public void Insert(string text, Action<string?> done)
    {
        Inserted.Add(text);
        done(InsertLine);
    }

    public void Copy(string text, Action<string?> done)
    {
        Copied.Add(text);
        done(CopyLine);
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
    public void FocusCoreReturnsIdleNoOpAndRemovesFocusCommands()
    {
        using var scratch = new Scratch("focus-removed");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var state = FocusJson.State(client.FocusStateJson());
            Assert.Equal(FocusStatus.Idle, state.Status);
            var keys = client.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
            foreach (var removed in new[] { "focus.start", "focus.toggle", "focus.pause", "focus.complete", "focus.edit", "focus.categories" })
            {
                Assert.DoesNotContain(removed, keys);
                Assert.False(RowGlyphs.ByIconKey.ContainsKey(removed));
            }
            foreach (var kept in new[] { "dictation.dictate", "dictation.to_note", "dictation.history", "dictation.vocabulary" })
            {
                Assert.Contains(kept, keys);
                Assert.NotEqual(RowGlyphs.CommandFallback, RowGlyphs.For(RecordKinds.Command, kept));
            }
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

    [Theory]
    [InlineData("dictation.dictate")]
    [InlineData("dictation.to_note")]
    [InlineData("dictation.history")]
    [InlineData("dictation.vocabulary")]
    public void EveryDictationCommandHasItsOwnSymbol(string id) =>
        Assert.NotEqual(RowGlyphs.CommandFallback, RowGlyphs.For(RecordKinds.Command, id));

    [Fact]
    public void DictationEnginesAndLocaleLanguageRoundTripThroughCore()
    {
        using var scratch = new Scratch("dictation-locale");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var page = new DictationPageModel(client, new SettingsServices());
            page.Reload();
            Assert.Equal("auto", page.Settings.Language);
            Assert.Equal(DictationValues.SystemSpeech, page.Settings.Engine);

            page.SetEngine(DictationValues.AppleOnDevice);
            Assert.Equal(DictationValues.AppleOnDevice, page.Settings.Engine);
            page.SetLanguage("tr-TR");
            Assert.Equal("tr-TR", page.Settings.Language);
            Assert.Equal("TR", DictationValues.LanguageBadge(page.Settings.Language));

            var again = new DictationPageModel(client, new SettingsServices());
            again.Reload();
            Assert.Equal(DictationValues.AppleOnDevice, again.Settings.Engine);
            Assert.Equal("tr-TR", again.Settings.Language);
            Assert.True(DictationPill.BarHeight(0.8, 7, 14) > DictationPill.BarHeight(0.0, 7, 14));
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
        Assert.Contains("Windows Speech", lines[^1], StringComparison.Ordinal);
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
        var models = new WhisperModelManager(Path.Combine(scratch.Path, "whisper"), http, verifyChecksum: false);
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
        Assert.True(read.PhoneticCorrection && read.AutoContext && read.AutoDownloadTurbo);
        Assert.Equal("auto", read.AiCleanup);
    }

    [Fact]
    public async Task BaseMetadataChecksumRejectionAndSmartCoreRoundTrip()
    {
        Assert.Equal("ggml-base.bin", WhisperModelManager.FileName("base"));
        Assert.Equal(142, WhisperModelManager.SizeMb("base"));
        Assert.Equal("465707469ff3a37a2b9b8d8f89f2f99de7299dac", WhisperModelManager.ExpectedSha1("base"));
        Assert.Equal("bd577a113a864445d4c299885e0cb97d4ba92b5f", WhisperModelManager.ExpectedSha1("tiny"));
        Assert.DoesNotContain(DictationValues.Models, m => m.Value == "turbo");
        Assert.Equal("base", DictationValues.Pick("turbo", DictationValues.Models, "base"));
        Assert.Equal("base", DictationSettings.Read(key => key == "dictation.whisper_model" ? "\"turbo\"" : null).WhisperModel);

        using var badScratch = new Scratch("whisper-base-bad-sha");
        using var badHttp = new HttpClient(new FixedHandler(HttpStatusCode.OK, Encoding.UTF8.GetBytes("corrupt")));
        var badModels = new WhisperModelManager(Path.Combine(badScratch.Path, "whisper"), badHttp, verifyChecksum: true);
        Assert.False(await badModels.DownloadAsync("base", TestContext.Current.CancellationToken));
        Assert.False(badModels.IsInstalled("base"));
        Assert.Empty(Directory.GetFiles(badModels.Folder));

        using var scratch = new Scratch("dictation-smart-core");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var smart = DictationJson.Formatted(client.DictationCommandJson(
                DictationJson.Format("lazer bir tarafında enciniks keşi temizlenmiyor", "code.exe", language: "tr-TR")));
            Assert.Equal("Layer 1 tarafında Nginx cache'i temizlenmiyor", smart.Text);

            var page = new DictationPageModel(client, new SettingsServices());
            page.Reload();
            Assert.True(page.Settings.PhoneticCorrection);
            Assert.True(page.Settings.AutoContext);
            Assert.Equal("auto", page.Settings.AiCleanup);
            Assert.True(page.Settings.AutoDownloadTurbo);
            page.SetPhoneticCorrection(false);
            page.SetAutoContext(false);
            page.SetAiCleanup("flash_ai");
            page.SetAutoDownloadTurbo(false);
            Assert.True(page.SetReplacement("kaneo", "Kaneo"));
            page.Reload();
            Assert.False(page.Settings.PhoneticCorrection);
            Assert.False(page.Settings.AutoContext);
            Assert.Equal("flash_ai", page.Settings.AiCleanup);
            Assert.False(page.Settings.AutoDownloadTurbo);
            Assert.Equal("Kaneo", Assert.Single(page.Replacements).Value);
            Assert.True(page.RemoveReplacement("kaneo"));
            page.Reload();
            Assert.Empty(page.Replacements);
        }
    }

    [Fact]
    public async Task CancelDuringPendingAiCleanupDiscardsLateDelivery()
    {
        var enteredCleanup = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using var releaseCleanup = new ManualResetEventSlim();
        var surface = new FakeSurface();
        var engine = new FakeEngine { Transcript = "stale words" };
        var historyAdded = 0;
        var controller = new DictationController(
            engine,
            new MediaOutputDucker(new FakeOutput()),
            surface,
            json =>
            {
                if (json.Contains("\"ai_cleanup_run\"", StringComparison.Ordinal))
                {
                    enteredCleanup.TrySetResult();
                    _ = releaseCleanup.Wait(TimeSpan.FromSeconds(5));
                    return """{"usedAi":true,"provider":"ollama","text":"STALE CLEANED","style":"code"}""";
                }
                if (json.Contains("\"history_add\"", StringComparison.Ordinal))
                {
                    Interlocked.Increment(ref historyAdded);
                }
                return """{"text":"stale words","style":"code"}""";
            },
            (_, _) => "",
            () => "code.exe",
            () => new DictationSettings { AiCleanup = "auto" },
            _ => { });

        try
        {
            Assert.True(await controller.StartAsync(DictationTarget.Cursor));
            var stopTask = controller.StopAsync();
            await enteredCleanup.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            await controller.CancelAsync();
            Assert.Equal(DictationPhase.Idle, controller.Phase);
            releaseCleanup.Set();
            await stopTask;

            Assert.Equal(DictationPhase.Idle, controller.Phase);
            Assert.Empty(surface.Inserted);
            Assert.Equal(0, historyAdded);
        }
        finally
        {
            releaseCleanup.Set();
        }
    }
}
