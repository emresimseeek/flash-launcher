using Flash.Core;
using Flash.Kit.Clipboard;
using Flash.Kit.Display;
using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

public sealed class TeleprompterTests
{
    private sealed class FakeDriver : ITeleprompterDriver
    {
        public int Shows { get; private set; }
        public int Updates { get; private set; }
        public int Hides { get; private set; }
        public bool IsTicking { get; private set; }

        public void ShowHud() => Shows++;

        public void UpdateHud() => Updates++;

        public void HideHud() => Hides++;

        public void SetTicking(bool active) => IsTicking = active;
    }

    [Fact]
    public void ClampSpeedAndFontSize_EnforceBounds()
    {
        Assert.Equal(20.0, TeleprompterModel.ClampSpeed(0.0), 3);
        Assert.Equal(20.0, TeleprompterModel.ClampSpeed(-10.0), 3);
        Assert.Equal(56.0, TeleprompterModel.ClampSpeed(56.0), 3);
        Assert.Equal(200.0, TeleprompterModel.ClampSpeed(500.0), 3);
        Assert.Equal(56.0, TeleprompterModel.ClampSpeed(double.NaN), 3);

        Assert.Equal(14.0, TeleprompterModel.ClampFontSize(8.0), 3);
        Assert.Equal(20.0, TeleprompterModel.ClampFontSize(20.0), 3);
        Assert.Equal(32.0, TeleprompterModel.ClampFontSize(64.0), 3);
        Assert.Equal(20.0, TeleprompterModel.ClampFontSize(double.PositiveInfinity), 3);
    }

    [Fact]
    public void LoadScript_CountsWordsCharsAndEstimatesDurationWithoutLeakingText()
    {
        var model = new TeleprompterModel();
        var driver = new FakeDriver();

        const string secretScript = "alpha beta gamma delta epsilon";
        model.LoadScript(secretScript, driver);

        Assert.Equal(5, model.WordCount);
        Assert.Equal(secretScript.Length, model.CharCount);
        Assert.Equal(0.0, model.ScrollOffsetPx, 3);
        Assert.True(model.EstimatedRemainingSeconds > 0);
        Assert.DoesNotContain("alpha", model.FormatStatus(), StringComparison.OrdinalIgnoreCase);
        Assert.False(driver.IsTicking);
    }

    [Fact]
    public void Tick_ScrollsMonotonicallyAndSetsSingleShotJustFinishedAtEnd()
    {
        var model = new TeleprompterModel();
        var driver = new FakeDriver();

        model.LoadScript("one two three four five six", driver);
        model.UpdateLayout(contentHeightPx: 400.0, viewportHeightPx: 200.0);
        _ = model.AdjustSpeed(44.0, driver); // 56 + 44 = 100 px/s

        Assert.True(model.TogglePlayPause(nowMs: 1_000, driver));
        Assert.True(driver.IsTicking);
        Assert.Equal(2, model.EstimatedRemainingSeconds);

        Assert.True(model.Tick(nowMs: 2_000, driver));
        Assert.Equal(100.0, model.ScrollOffsetPx, 3);
        Assert.Equal(0.5, model.Progress01, 3);
        Assert.False(model.JustFinished);

        // Reaching max scroll stops playback and fires single-shot JustFinished.
        Assert.False(model.Tick(nowMs: 3_000, driver));
        Assert.Equal(200.0, model.ScrollOffsetPx, 3);
        Assert.Equal(1.0, model.Progress01, 3);
        Assert.False(model.IsPlaying);
        Assert.False(driver.IsTicking);
        Assert.True(model.JustFinished);

        // Subsequent tick clears JustFinished.
        Assert.False(model.Tick(nowMs: 3_100, driver));
        Assert.False(model.JustFinished);
    }

    [Fact]
    public void ResetToTopAndAdjustControls_UpdateStateAndStopTicking()
    {
        var model = new TeleprompterModel();
        var driver = new FakeDriver();

        model.UpdateLayout(contentHeightPx: 500.0, viewportHeightPx: 200.0);
        model.Play(nowMs: 0, driver);
        _ = model.Tick(nowMs: 1_000, driver);
        Assert.True(model.ScrollOffsetPx > 0.0);

        model.ResetToTop(driver);
        Assert.Equal(0.0, model.ScrollOffsetPx, 3);
        Assert.False(model.IsPlaying);
        Assert.False(driver.IsTicking);

        Assert.Equal(22.0, model.AdjustFontSize(2.0, driver), 3);
        Assert.Equal(32.0, model.AdjustFontSize(50.0, driver), 3);
        Assert.Equal(14.0, model.AdjustFontSize(-50.0, driver), 3);
    }

    [Fact]
    public void ComputeTopCenterBounds_HandlesNegativeMultiMonitorCoordinates()
    {
        var leftMonitor = new TeleprompterBounds(X: -1920, Y: -100, Width: 1920, Height: 1080);
        var bounds = TeleprompterModel.ComputeTopCenterBounds(leftMonitor, scale: 1.5);

        var expectedWidth = (int)Math.Round(TeleprompterMetrics.WindowWidthDip * 1.5);
        var expectedHeight = (int)Math.Round(TeleprompterMetrics.WindowHeightDip * 1.5);
        var expectedMargin = (int)Math.Round(TeleprompterMetrics.TopMarginDip * 1.5);

        Assert.Equal(expectedWidth, bounds.Width);
        Assert.Equal(expectedHeight, bounds.Height);
        Assert.Equal(-1920 + ((1920 - expectedWidth) / 2), bounds.X);
        Assert.Equal(-100 + expectedMargin, bounds.Y);
    }

    [Fact]
    public void ActionsAndShutdown_MatchShortcutAndStopTimer()
    {
        var actions = TeleprompterAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(new Shortcut('P', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(TeleprompterActionKind.ToggleHud, TeleprompterAction.Match(actions[0]));
        Assert.Equal(TeleprompterActionKind.PasteScript, TeleprompterAction.Match(actions[1]));

        var model = new TeleprompterModel();
        var driver = new FakeDriver();
        model.UpdateLayout(contentHeightPx: 500.0, viewportHeightPx: 200.0);
        model.Play(nowMs: 100, driver);
        Assert.True(driver.IsTicking);

        model.Shutdown(driver);
        Assert.False(model.IsPlaying);
        Assert.False(driver.IsTicking);
        Assert.Equal(1, driver.Hides);
    }

    // The paste service and the reader share one clipboard, one set of formats and one record of own writes,
    // as the app wires them.
    private sealed class ScriptFixture
    {
        public ClockedTimers Clock { get; } = new();
        public FakeClipboard Io { get; } = new();
        public FakeProcesses Processes { get; } = new();
        public PasteService Paste { get; }
        public ClipboardWatcher Watcher { get; }
        public TeleprompterClipboard Reader { get; }

        public ScriptFixture()
        {
            Paste = new PasteService(Io, new FakeInjector(Clock), new FakeFront(Clock), Clock, () => Clock.Now, () => { }, _ => { });
            var identity = new SourceIdentity(Processes);
            Watcher = new ClipboardWatcher(Io, () => Paste.Ids, Paste.Own, identity, Clock, _ => { });
            _ = Watcher.Start();
            Reader = new TeleprompterClipboard(Io, () => Paste.Ids, Paste.Own, identity, () => Watcher.LastSource, Clock);
        }

        public void Copy(string text, params (uint Format, byte[] Data)[] extra)
        {
            Io.UserCopies(text, extra);
            Watcher.OnUpdate();
            // The watcher's own capture runs first, so the calls left are the reader's.
            Clock.Advance(ClipboardWatcher.QuietWindow);
            Io.Calls.Clear();
        }

        public (ScriptRead Read, string? Text) Read(params string[] ignored)
        {
            (ScriptRead, string?) result = (ScriptRead.Busy, "pending");
            Reader.Read(SkipRules.IgnoredSet(ignored), (read, text) => result = (read, text));
            Clock.AdvanceMs(1000);
            return result;
        }

        public bool ReadText() => Io.Calls.Contains($"read {StandardFormats.UnicodeText}");
    }

    [Fact]
    public void PasteScript_ReadsPlainTextFromTheClipboard()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("alpha beta");
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Loaded, read);
        Assert.Equal("alpha beta", text);
        Assert.Null(TeleprompterClipboard.Line(read));
        Assert.False(f.Io.IsOpen);
    }

    [Fact]
    public void PasteScript_RefusesFlashsOwnConcealedCopyWithoutReadingIt()
    {
        var f = new ScriptFixture();
        f.Paste.CopyConcealed("s3cr3t", _ => { });
        f.Io.Calls.Clear();
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Concealed, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
        Assert.Equal("Clipboard item is concealed and was not loaded", TeleprompterClipboard.Line(read));
    }

    [Fact]
    public void PasteScript_RefusesAPasswordManagersMarkedCopyWithoutReadingIt()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("hunter2", (f.Paste.Ids.Exclude, BitConverter.GetBytes(1u)));
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Concealed, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
    }

    [Fact]
    public void PasteScript_RefusesAnItemKeptOutOfClipboardHistory()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("hunter2", (f.Paste.Ids.History, BitConverter.GetBytes(0u)));
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Concealed, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
    }

    [Fact]
    public void PasteScript_RefusesAnItemFromAnIgnoredApp()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("from the vault");
        var (read, text) = f.Read("copier.exe");
        Assert.Equal(ScriptRead.Ignored, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
        Assert.NotNull(TeleprompterClipboard.Line(read));
    }

    [Fact]
    public void PasteScript_AttributesTheItemToTheAppThatCopiedItNotToFlashInFront()
    {
        var f = new ScriptFixture();
        f.Copy("from the vault");
        // By the time Paste Script runs the copier has quit and Flash's own window is in front.
        f.Processes.Owner = 0;
        f.Processes.Exes[30] = "flash.exe";
        f.Processes.Front = 30;
        var (read, text) = f.Read("copier.exe");
        Assert.Equal(ScriptRead.Ignored, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
    }

    [Fact]
    public void PasteScript_ReadsTheSourceLiveForAnItemTheWatcherNeverSaw()
    {
        var f = new ScriptFixture();
        f.Copy("earlier");
        f.Processes.Owner = 20;
        f.Io.UserCopies("later, with no update seen");
        // The watcher's identity belongs to the earlier item, so the later one is attributed live.
        Assert.Equal(ScriptRead.Loaded, f.Read("copier.exe").Read);
        f.Processes.Owner = 10;
        Assert.Equal(ScriptRead.Ignored, f.Read("copier.exe").Read);
    }

    [Fact]
    public void PasteScript_SaysSoWhenThereIsNoText()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("   ");
        Assert.Equal(ScriptRead.NoText, f.Read().Read);
        f.Io.Content.Clear();
        f.Io.Seq++;
        Assert.Equal(ScriptRead.NoText, f.Read().Read);
        Assert.Equal("Clipboard has no text to load", TeleprompterClipboard.Line(ScriptRead.NoText));
    }

    [Fact]
    public void PasteScript_ABusyClipboardLoadsNothing()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("alpha");
        f.Io.OpenFailures = 100;
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Busy, read);
        Assert.Null(text);
    }

    [Fact]
    public void PasteScript_ChecksAgainAnItemThatChangedWhileOpening()
    {
        var f = new ScriptFixture();
        f.Io.UserCopies("alpha");
        f.Io.OpenFailures = 1;
        f.Io.OpenFailed = () => f.Io.UserCopies("hunter2", (f.Paste.Ids.Exclude, BitConverter.GetBytes(1u)));
        var (read, text) = f.Read();
        Assert.Equal(ScriptRead.Concealed, read);
        Assert.Null(text);
        Assert.False(f.ReadText());
    }

    [Fact]
    public void PasteScript_EveryClipboardCallRunsOnTheClipboardThread()
    {
        var f = new ScriptFixture();
        // The fixture's watcher start reads the sequence here; only the reader's calls are under test.
        f.Io.Threads.Clear();
        var thread = new Thread(() =>
        {
            f.Io.UserCopies("alpha");
            _ = f.Read();
            f.Io.UserCopies("hunter2", (f.Paste.Ids.History, BitConverter.GetBytes(0u)));
            _ = f.Read();
        });
        thread.Start();
        thread.Join();
        Assert.Equal([thread.ManagedThreadId], f.Io.Threads);
    }
}
