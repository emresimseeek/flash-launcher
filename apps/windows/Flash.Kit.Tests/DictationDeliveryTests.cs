using Flash.Kit.Dictation;
using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

/// <summary>The dictation surface over the real paste service and an in-memory clipboard.</summary>
internal sealed class PasteServiceSurface(PasteService paste) : IDictationSurface
{
    public List<string> Calls { get; } = [];

    public void Insert(string text, Action<string?> done) => paste.PasteTemporary(text, done);

    public void Copy(string text, Action<string?> done) => paste.Copy([ClipData.UnicodeText(text)], done);

    public void ShowPill(string style) => Calls.Add($"show {style}");

    public void PillLevel(double level)
    {
    }

    public void HidePill() => Calls.Add("hide");
}

public sealed class DictationDeliveryTests
{
    private const string Formatted = """{"text":"Ship the release notes today.","style":"raw"}""";
    private const string Spoken = "Ship the release notes today.";

    private static DictationController Controller(IDictationSurface surface, List<string> lines) =>
        new(new FakeEngine { Transcript = "ship the release notes today" }, new MediaOutputDucker(new FakeOutput()), surface,
            _ => Formatted, (_, _) => "", () => "notepad.exe", () => new DictationSettings(), lines.Add);

    private static async Task Dictate(DictationController controller)
    {
        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        await controller.StopAsync();
    }

    [Fact]
    public async Task APasteThatWorksIsNotCopiedAgain()
    {
        var surface = new FakeSurface();
        var lines = new List<string>();
        await Dictate(Controller(surface, lines));
        Assert.Equal(Spoken, Assert.Single(surface.Inserted));
        Assert.Empty(surface.Copied);
        Assert.Equal(DictationController.InsertedText, lines[^1]);
    }

    [Fact]
    public async Task ARefusedPasteCopiesTheTranscriptAndSaysSo()
    {
        var surface = new FakeSurface { InsertLine = PasteService.ElevatedText };
        var lines = new List<string>();
        await Dictate(Controller(surface, lines));
        Assert.Equal(Spoken, Assert.Single(surface.Copied));
        Assert.Equal(DictationController.CopiedFallbackText, lines[^1]);
    }

    [Fact]
    public async Task AFailedCopyKeepsThePastesOwnReason()
    {
        var surface = new FakeSurface { InsertLine = PasteService.NoAppText, CopyLine = PasteService.BusyText };
        var lines = new List<string>();
        await Dictate(Controller(surface, lines));
        Assert.Single(surface.Copied);
        Assert.Equal(PasteService.NoAppText, lines[^1]);
        Assert.DoesNotContain(DictationController.CopiedFallbackText, lines);
    }

    [Fact]
    public async Task AnAppAlreadyInFrontGetsThePasteInPlace()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock);
        // The user switched to another app while dictating: it is in front from the start.
        var front = new FakeFront(clock) { Before = FrontKind.App, AppAt = TimeSpan.Zero };
        var surface = new PasteServiceSurface(new PasteService(io, input, front, clock, () => clock.Now, () => { }, _ => { }));
        io.UserCopies("mine");
        var lines = new List<string>();

        await Dictate(Controller(surface, lines));
        clock.AdvanceMs(50);

        // One paste, sent at once to the window in front: no wait for another window to come back.
        var sent = Assert.Single(input.Sent);
        Assert.Equal(TimeSpan.Zero, sent.At);
        Assert.Equal(DictationController.InsertedText, lines[^1]);
        clock.Advance(PasteService.RestoreDelay);
        Assert.Equal("mine", io.Text());
    }

    [Fact]
    public async Task NoAppInFrontLeavesTheTranscriptOnTheClipboard()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock);
        var front = new FakeFront(clock) { Before = FrontKind.Shell, After = FrontKind.Shell };
        var surface = new PasteServiceSurface(new PasteService(io, input, front, clock, () => clock.Now, () => { }, _ => { }));
        io.UserCopies("mine");
        var lines = new List<string>();

        await Dictate(Controller(surface, lines));
        clock.Advance(PasteService.FrontLimit + PasteService.RestoreDelay + PasteService.RestoreDelay);

        Assert.Empty(input.Sent);
        Assert.Equal(Spoken, io.Text());
        Assert.Equal(DictationController.CopiedFallbackText, lines[^1]);
    }

    [Fact]
    public async Task BlockedKeysDoNotLetTheRestoreWipeTheCopiedTranscript()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock) { InsertLimit = 0 };
        var front = new FakeFront(clock) { Before = FrontKind.App, AppAt = TimeSpan.Zero };
        var surface = new PasteServiceSurface(new PasteService(io, input, front, clock, () => clock.Now, () => { }, _ => { }));
        io.UserCopies("mine");
        var lines = new List<string>();

        await Dictate(Controller(surface, lines));
        clock.Advance(PasteService.RestoreDelay + PasteService.RestoreDelay);

        Assert.Single(input.Sent);
        Assert.Equal(Spoken, io.Text());
        Assert.Equal(DictationController.CopiedFallbackText, lines[^1]);
    }
}
