using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Speech;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class ReadAloudTests
{
    [Fact]
    public void SanitizeForSpeech_CleansMarkdownUrlsCodeBlocksAndWhitespace()
    {
        const string raw = "  # Heading\n**Hello**   world! Check https://example.com/docs/path?x=1 and ```csharp\nvar x = 1;\n``` done.\t";

        var sanitized = ReadAloudModel.SanitizeForSpeech(raw);

        Assert.Equal("Heading Hello world! Check link to example.com and code block done.", sanitized);
    }

    [Fact]
    public void SanitizeForSpeech_ReturnsEmptyForWhitespaceAndCapsLength()
    {
        Assert.Equal(string.Empty, ReadAloudModel.SanitizeForSpeech(null));
        Assert.Equal(string.Empty, ReadAloudModel.SanitizeForSpeech("   \r\n\t  "));

        var longText = string.Join(' ', Enumerable.Repeat("word", 5000));
        var capped = ReadAloudModel.SanitizeForSpeech(longText);

        Assert.True(capped.Length <= ReadAloudMetrics.MaxCharacters);
        Assert.True(capped.Length > ReadAloudMetrics.MaxCharacters / 2);
    }

    [Fact]
    public void RateHelpers_ClampFormatAndCyclePresets()
    {
        Assert.Equal(0.85, ReadAloudModel.ClampRate(0.1));
        Assert.Equal(2.0, ReadAloudModel.ClampRate(4.5));
        Assert.Equal(1.0, ReadAloudModel.ClampRate(double.NaN));

        Assert.Equal("0.85x", ReadAloudModel.FormatRate(0.85));
        Assert.Equal("1x", ReadAloudModel.FormatRate(1.0));
        Assert.Equal("1.25x", ReadAloudModel.FormatRate(1.25));
        Assert.Equal("1.5x", ReadAloudModel.FormatRate(1.5));
        Assert.Equal("2x", ReadAloudModel.FormatRate(2.0));

        var model = new ReadAloudModel();
        Assert.Equal(1.0, model.Rate);
        Assert.Equal(1.25, model.CycleRate());
        Assert.Equal(1.5, model.CycleRate());
        Assert.Equal(2.0, model.CycleRate());
        Assert.Equal(0.85, model.CycleRate());
        Assert.Equal(1.0, model.CycleRate());
    }

    [Fact]
    public async Task SpeakPauseResumeStopAndComplete_TransitionStateAndHud()
    {
        var driver = new FakeDriver();
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Equal("Idle", model.FormatStatus());

        var started = await model.SpeakAsync("Hello Flash read aloud", driver, hud);
        Assert.True(started);
        Assert.Equal(ReadAloudState.Speaking, model.State);
        Assert.True(model.IsActive);
        Assert.Equal(4, model.WordCount);
        Assert.Equal("Reading \u00B7 1x \u00B7 4 words", model.FormatStatus());
        Assert.Equal(1, hud.Shows);
        Assert.False(hud.LastPaused);

        model.TogglePause(driver, hud);
        Assert.Equal(ReadAloudState.Paused, model.State);
        Assert.Equal(1, driver.Pauses);
        Assert.True(hud.LastPaused);
        Assert.Equal("Paused \u00B7 1x \u00B7 4 words", model.FormatStatus());

        model.TogglePause(driver, hud);
        Assert.Equal(ReadAloudState.Speaking, model.State);
        Assert.Equal(1, driver.Resumes);
        Assert.False(hud.LastPaused);

        _ = model.SetRate(1.5, hud);
        Assert.Equal("Reading \u00B7 1.5x \u00B7 4 words", hud.LastStatus);

        driver.Complete();
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.False(model.IsActive);
        Assert.Equal(1, hud.Hides);

        Assert.True(await model.SpeakAsync("One", driver, hud));
        Assert.Equal("Reading \u00B7 1.5x \u00B7 1 word", model.FormatStatus());

        model.Stop(driver, hud);
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Equal(2, hud.Hides);
    }

    [Fact]
    public async Task SpeakAsync_HandlesEmptyInputAndDriverFailure()
    {
        var driver = new FakeDriver { ShouldSucceed = false };
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        Assert.False(await model.SpeakAsync("   ", driver, hud));
        Assert.Equal("Nothing to read", model.LastError);
        Assert.Equal(ReadAloudState.Idle, model.State);

        Assert.False(await model.SpeakAsync("Valid sentence", driver, hud));
        Assert.Equal("Speech synthesis unavailable", model.LastError);
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Equal(2, hud.Hides);
    }

    [Fact]
    public void ActionsAndBounds_MatchExpectedMetadata()
    {
        var readAction = ReadAloudAction.CreateReadRowAction();
        var stopAction = ReadAloudAction.CreateStopRowAction();

        Assert.True(ReadAloudAction.IsReadMatch(readAction));
        Assert.False(ReadAloudAction.IsReadMatch(stopAction));
        Assert.True(ReadAloudAction.IsStopMatch(stopAction));
        Assert.False(ReadAloudAction.IsStopMatch(readAction));
        Assert.Equal('S', readAction.Shortcut?.Key);
        Assert.True(readAction.Shortcut?.Primary);
        Assert.True(readAction.Shortcut?.Shift);

        Assert.True(ReadAloudAction.IsEligibleTextRow(RecordKinds.Clip, SearchScope.Root, "Copied text"));
        Assert.True(ReadAloudAction.IsEligibleTextRow(RecordKinds.Snippet, SearchScope.Root, "Snippet"));
        Assert.True(ReadAloudAction.IsEligibleTextRow(RecordKinds.Note, SearchScope.Root, "Note"));
        Assert.True(ReadAloudAction.IsEligibleTextRow(RecordKinds.File, SearchScope.Text, "Text row"));
        Assert.False(ReadAloudAction.IsEligibleTextRow(RecordKinds.Clip, SearchScope.Clipboard, "   "));
        Assert.False(ReadAloudAction.IsEligibleTextRow(RecordKinds.App, SearchScope.Root, "Notepad"));

        var bounds = ReadAloudModel.TopCenterBounds(new ReadAloudBounds(0, 0, 1920, 1080), 1.0);
        Assert.Equal(790, bounds.X);
        Assert.Equal(20, bounds.Y);
        Assert.Equal(340, bounds.Width);
        Assert.Equal(44, bounds.Height);
    }

    [Fact]
    public async Task StopDuringSynthesis_WinsOverTheLateStart()
    {
        var driver = new PendingDriver();
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        var speaking = model.SpeakAsync("A long clip still being synthesized", driver, hud);
        Assert.Equal(ReadAloudState.Speaking, model.State);

        model.Stop(driver, hud);
        driver.Finish(0, started: true);

        Assert.False(await speaking);
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Null(model.LastError);
        Assert.Equal(1, hud.Shows);
        Assert.Equal(1, hud.Hides);
        Assert.Equal("Idle", model.FormatStatus());
    }

    [Fact]
    public async Task StopDuringSynthesis_FailureOfTheStoppedCallLeavesNoError()
    {
        var driver = new PendingDriver();
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        var speaking = model.SpeakAsync("Stopped then failed", driver, hud);
        model.Stop(driver, hud);
        driver.Finish(0, started: false);

        Assert.False(await speaking);
        Assert.Null(model.LastError);
        Assert.Equal(1, hud.Hides);
    }

    [Fact]
    public async Task OverlappingSpeak_OnlyTheNewestCallOwnsTheState()
    {
        var driver = new PendingDriver();
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        var first = model.SpeakAsync("First clip", driver, hud);
        var second = model.SpeakAsync("Second clip here", driver, hud);

        driver.Finish(1, started: true);
        Assert.True(await second);
        Assert.Equal(ReadAloudState.Speaking, model.State);

        // The replaced call failing late must not idle or hide the newer one.
        driver.Finish(0, started: false);
        Assert.False(await first);
        Assert.Equal(ReadAloudState.Speaking, model.State);
        Assert.Null(model.LastError);
        Assert.Equal(0, hud.Hides);
        Assert.Equal("Second clip here", model.CurrentText);

        // Nor may its end callback, should the driver still raise one.
        driver.Complete(0);
        Assert.Equal(ReadAloudState.Speaking, model.State);
        driver.Complete(1);
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Equal(1, hud.Hides);
    }

    [Fact]
    public async Task EmptyInput_StopsAnUtteranceStillBeingSynthesized()
    {
        var driver = new PendingDriver();
        var hud = new FakeHud();
        var model = new ReadAloudModel();

        var speaking = model.SpeakAsync("Pending clip", driver, hud);
        Assert.False(await model.SpeakAsync("   ", driver, hud));
        driver.Finish(0, started: true);

        Assert.False(await speaking);
        Assert.Equal(ReadAloudState.Idle, model.State);
        Assert.Equal("Nothing to read", model.LastError);
    }

    [Fact]
    public void LatestRequest_NewerStartOrCancelMakesOlderTicketsStale()
    {
        var requests = new LatestRequest();
        var first = requests.Begin();
        Assert.True(requests.IsCurrent(first));

        var second = requests.Begin();
        Assert.False(requests.IsCurrent(first));
        Assert.True(requests.IsCurrent(second));

        requests.Cancel();
        Assert.False(requests.IsCurrent(second));
        Assert.True(requests.IsCurrent(requests.Begin()));
    }

    // Holds each synthesis open until the test finishes it, so a Stop or a second call can land mid-await.
    private sealed class PendingDriver : IReadAloudDriver
    {
        private readonly List<(TaskCompletionSource<bool> Started, Action OnCompleted)> _calls = [];

        public Task<bool> SpeakAsync(string text, double rate, Action onCompleted)
        {
            var started = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            _calls.Add((started, onCompleted));
            return started.Task;
        }

        public void Finish(int call, bool started) => _calls[call].Started.SetResult(started);

        public void Complete(int call) => _calls[call].OnCompleted();

        public void Pause()
        {
        }

        public void Resume()
        {
        }

        public void Stop()
        {
        }

        public void Dispose()
        {
        }
    }

    private sealed class FakeDriver : IReadAloudDriver
    {
        private Action? _onCompleted;

        public bool ShouldSucceed { get; set; } = true;

        public int Pauses { get; private set; }

        public int Resumes { get; private set; }

        public int Stops { get; private set; }

        public Task<bool> SpeakAsync(string text, double rate, Action onCompleted)
        {
            _onCompleted = onCompleted;
            return Task.FromResult(ShouldSucceed);
        }

        public void Pause() => Pauses++;

        public void Resume() => Resumes++;

        public void Stop() => Stops++;

        public void Complete() => _onCompleted?.Invoke();

        public void Dispose()
        {
        }
    }

    private sealed class FakeHud : IReadAloudHud
    {
        public int Shows { get; private set; }

        public int Updates { get; private set; }

        public int Hides { get; private set; }

        public string? LastStatus { get; private set; }

        public bool LastPaused { get; private set; }

        public void Show(string statusText, bool isPaused)
        {
            Shows++;
            LastStatus = statusText;
            LastPaused = isPaused;
        }

        public void Update(string statusText, bool isPaused)
        {
            Updates++;
            LastStatus = statusText;
            LastPaused = isPaused;
        }

        public void Hide() => Hides++;
    }
}
