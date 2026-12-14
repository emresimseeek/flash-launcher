using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;

namespace Flash.Kit.Tests;

/// <summary>Screen OCR: the selection's pixels at the monitor's scale, the recognizer's image size, the copied text,
/// the status lines and the empty, missing-engine, error and clipboard paths through an injected recognizer.</summary>
public sealed class ScreenOcrTests
{
    private sealed class FakeDriver : IQuickCaptureDriver
    {
        public QuickCaptureFrame? Frame { get; set; } =
            new(new QuickCaptureScreen(new PixelRect(1920, 0, 300, 150), 1.5), CaptureImages.Numbered(300, 150));
        public int Closes { get; private set; }
        public int ImageCopies { get; private set; }
        public string? CopiedText { get; private set; }
        public bool CopyWorks { get; set; } = true;
        public bool IsClipboardStuck { get; set; }
        public List<(string Line, QuickCaptureStatusKind Kind)> Statuses { get; } = [];

        public Task<QuickCaptureFrame?> FreezeAsync() => Task.FromResult(Frame);

        public void Show(QuickCaptureFrame frame, QuickCaptureSnapshot snapshot)
        {
        }

        public void Update(QuickCaptureSnapshot snapshot, CaptureImage? preview)
        {
        }

        public Task<CaptureImage?> RenderShapesAsync() => Task.FromResult<CaptureImage?>(null);

        public void Close() => Closes++;

        public Task<bool> CopyImageAsync(CaptureImage image)
        {
            ImageCopies++;
            return Task.FromResult(true);
        }

        public Task<bool?> SaveImageAsync(CaptureImage image, string suggestedFileName) => Task.FromResult<bool?>(true);

        public Task<bool> PinImageAsync(CaptureImage image, double scale) => Task.FromResult(true);

        public Task<IReadOnlyList<string>?> ReadTextAsync(CaptureImage image) => Task.FromResult<IReadOnlyList<string>?>(["from driver"]);

        public Task<bool> CopyTextAsync(string text)
        {
            CopiedText = text;
            return IsClipboardStuck ? new TaskCompletionSource<bool>().Task : Task.FromResult(CopyWorks);
        }

        public void ShowStatus(string line, QuickCaptureStatusKind kind) => Statuses.Add((line, kind));
    }

    private sealed class FakeEngine(ScreenTextResult result) : IScreenTextEngine
    {
        public CaptureImage? Read { get; private set; }
        public Exception? Throws { get; set; }

        public Task<ScreenTextResult> RecognizeAsync(CaptureImage image)
        {
            Read = image;
            return Throws is { } e ? Task.FromException<ScreenTextResult>(e) : Task.FromResult(result);
        }
    }

    private static async Task<(QuickCaptureSession Session, FakeDriver Driver)> SelectAsync(IScreenTextEngine? engine, FakeDriver? driver = null)
    {
        driver ??= new FakeDriver();
        var session = new QuickCaptureSession(driver, TimeSpan.FromMilliseconds(50)) { TextEngine = engine };
        await session.StartAsync(QuickCaptureMode.InstantText);
        Assert.True(session.Model.IsInstantText);
        Assert.True(session.Model.IsInstantCopy);
        session.PointerDown(new(10, 20));
        session.PointerMove(new(50, 40), isShift: false);
        await session.PointerUpAsync();
        return (session, driver);
    }

    [Fact]
    public async Task ReleasingASelectionReadsItsPixelsAtTheMonitorScaleAndCopiesTheText()
    {
        var engine = new FakeEngine(new ScreenTextResult(ScreenTextOutcome.Text, ["Total  ", "", "42 €"]));
        var (session, driver) = await SelectAsync(engine);

        // 40 × 20 effective pixels at 150 % are 60 × 30 image pixels from (15, 30).
        Assert.NotNull(engine.Read);
        Assert.Equal(60, engine.Read.Width);
        Assert.Equal(30, engine.Read.Height);
        Assert.Equal(CaptureImages.At(driver.Frame!.Image, 15, 30), CaptureImages.At(engine.Read, 0, 0));
        Assert.Equal("Total\n42 €", driver.CopiedText);
        Assert.Equal(0, driver.ImageCopies);
        Assert.Equal((ScreenOcr.ReadingText, QuickCaptureStatusKind.Progress), driver.Statuses[0]);
        Assert.Equal(("Copied 9 chars from screen", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
        Assert.False(session.IsActive);
        Assert.Equal(1, driver.Closes);
    }

    [Theory]
    [InlineData(ScreenTextOutcome.NoText, "No text found")]
    [InlineData(ScreenTextOutcome.NoEngine, "No text recognizer is installed for your languages.")]
    [InlineData(ScreenTextOutcome.Failed, "Couldn't read text from the screen.")]
    public async Task NothingToCopyShowsWhyAndLeavesTheClipboardAlone(ScreenTextOutcome outcome, string line)
    {
        var (_, driver) = await SelectAsync(new FakeEngine(ScreenTextResult.Of(outcome)));
        Assert.Null(driver.CopiedText);
        Assert.Equal((line, QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
    }

    [Fact]
    public async Task BlankLinesCountAsNoText()
    {
        var (_, driver) = await SelectAsync(new FakeEngine(new ScreenTextResult(ScreenTextOutcome.Text, ["  ", ""])));
        Assert.Null(driver.CopiedText);
        Assert.Equal((ScreenOcr.NoTextText, QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
    }

    [Fact]
    public async Task ARecognizerThatThrowsIsAFailureNotACrash()
    {
        var engine = new FakeEngine(ScreenTextResult.Of(ScreenTextOutcome.Text)) { Throws = new InvalidOperationException("boom") };
        var (session, driver) = await SelectAsync(engine);
        Assert.Equal((ScreenOcr.FailedText, QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
        Assert.False(session.IsActive);
    }

    [Fact]
    public async Task AClipboardThatRefusesOrHangsIsReported()
    {
        var engine = new FakeEngine(new ScreenTextResult(ScreenTextOutcome.Text, ["hi"]));
        var (_, refused) = await SelectAsync(engine, new FakeDriver { CopyWorks = false });
        Assert.Equal((ScreenOcr.CopyFailedText, QuickCaptureStatusKind.Failure), refused.Statuses[^1]);
        var (_, stuck) = await SelectAsync(engine, new FakeDriver { IsClipboardStuck = true });
        Assert.Equal((ScreenOcr.CopyFailedText, QuickCaptureStatusKind.Failure), stuck.Statuses[^1]);
    }

    [Fact]
    public async Task WithoutAnEngineTheDriversReaderIsUsed()
    {
        var (_, driver) = await SelectAsync(null);
        Assert.Equal("from driver", driver.CopiedText);
        Assert.Equal(("Copied 11 chars from screen", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
    }

    [Fact]
    public async Task EscCancelsWithoutReading()
    {
        var engine = new FakeEngine(new ScreenTextResult(ScreenTextOutcome.Text, ["x"]));
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver) { TextEngine = engine };
        await session.StartAsync(QuickCaptureMode.InstantText);
        await session.ApplyAsync(QuickCaptureKeys.ForKey(0x1B, default)!.Value);
        Assert.False(session.IsActive);
        Assert.Null(engine.Read);
        Assert.Empty(driver.Statuses);
    }

    [Fact]
    public async Task SelectAllReadsTheWholeMonitor()
    {
        var engine = new FakeEngine(new ScreenTextResult(ScreenTextOutcome.Text, ["x"]));
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver) { TextEngine = engine };
        await session.StartAsync(QuickCaptureMode.InstantText);
        await session.ApplyAsync(QuickCaptureKeys.ForCharacter('a')!.Value);
        Assert.Equal(300, engine.Read!.Width);
        Assert.Equal(150, engine.Read.Height);
    }

    [Fact]
    public void TheOverlayAsksForTextInScreenOcrMode()
    {
        var model = new QuickCaptureModel();
        model.Start(200, 100, QuickCaptureMode.InstantText);
        var flags = model.Snapshot().Flags;
        Assert.True(flags.IsInstantText);
        Assert.Equal("Drag over the text to copy  ·  A Full Screen  ·  Esc Cancel", QuickCaptureLayout.HintText(flags));
        Assert.Equal(QuickCaptureLayout.HintText(true), QuickCaptureLayout.HintText(flags with { IsInstantText = false }));
        model.BeginSelection(new(0, 0));
        model.UpdateSelection(new(10, 10));
        Assert.EndsWith("Release to Copy Text", QuickCaptureLayout.BadgeText(model.Snapshot(), new PixelRect(0, 0, 15, 15), isSelecting: true), StringComparison.Ordinal);
        model.Stop();
        Assert.False(model.IsInstantText);
    }

    [Theory]
    [InlineData(1, 0, 1.0)]
    [InlineData(1, 1, 1.0)]
    [InlineData(1.25, 0, 1.25)]
    [InlineData(1.5, 0, 1.5)]
    [InlineData(2, 0, 2.0)]
    public void SelectionPixelsFollowTheMonitorScale(double scale, int offset, double expectedFactor)
    {
        var screen = new QuickCaptureScreen(new PixelRect(-2560, 0, 2560, 1440), scale);
        var area = screen.ToImage(new CaptureRect(100 + offset, 50, 200, 30));
        Assert.Equal((int)Math.Floor((100 + offset) * expectedFactor), area.X);
        Assert.Equal((int)Math.Floor(50 * expectedFactor), area.Y);
        Assert.Equal((int)Math.Round(200 * expectedFactor), area.Width);
        Assert.Equal((int)Math.Round(30 * expectedFactor), area.Height);
        Assert.Equal(1.0 / scale * 2560, screen.CanvasWidth, 6);
    }

    [Fact]
    public void ASelectionPastTheEdgeStaysInsideTheImage()
    {
        var screen = new QuickCaptureScreen(new PixelRect(0, 0, 300, 150), 1.5);
        var area = screen.ToImage(new CaptureRect(190, 90, 50, 50));
        Assert.Equal(285, area.X);
        Assert.Equal(135, area.Y);
        Assert.Equal(15, area.Width);
        Assert.Equal(15, area.Height);
    }

    [Theory]
    [InlineData(400, 200, 10000, 1.0)]
    [InlineData(20000, 100, 10000, 0.5)]
    [InlineData(100, 30000, 10000, 1.0 / 3)]
    [InlineData(300, 24, 10000, 2.0)]
    [InlineData(300, 10, 10000, 4.0)]
    [InlineData(4000, 12, 10000, 2.0)]
    [InlineData(0, 10, 10000, 1.0)]
    public void TheRecognizerGetsAnImageItCanRead(int width, int height, int max, double expected) =>
        Assert.Equal(expected, ScreenOcr.FitScale(width, height, max), 6);

    [Fact]
    public void ScaledSizesNeverReachZero()
    {
        Assert.Equal((1, 1), ScreenOcr.Scaled(1, 1, 0.01));
        Assert.Equal((600, 48), ScreenOcr.Scaled(300, 24, 2));
    }

    [Fact]
    public void CharactersAreCountedAsPeopleCountThem()
    {
        Assert.Equal(0, ScreenOcr.CountChars(""));
        Assert.Equal(5, ScreenOcr.CountChars("ab\ncd\r\ne"));
        // An emoji made of a surrogate pair and an accent combined onto its letter are one each.
        Assert.Equal(2, ScreenOcr.CountChars("\U0001F600é"));
        Assert.Equal("Copied 1 char from screen", ScreenOcr.CopiedText(1));
        Assert.Equal("Copied 12 chars from screen", ScreenOcr.CopiedText(12));
    }
}
