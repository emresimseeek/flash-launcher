using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using static Flash.Kit.Tests.CaptureImages;

namespace Flash.Kit.Tests;

public sealed class QuickCaptureSessionTests
{
    // A 400 × 200 frame at scale 2: a 200 × 100 canvas, so one canvas unit is two image pixels.
    private sealed class FakeDriver : IQuickCaptureDriver
    {
        public QuickCaptureFrame? Frame { get; set; } = new(new QuickCaptureScreen(new PixelRect(-400, 0, 400, 200), 2), Numbered(400, 200));
        public int Freezes { get; private set; }
        public int Shows { get; private set; }
        public int Closes { get; private set; }
        public int Renders { get; private set; }
        public List<CaptureImage?> Previews { get; } = [];
        public CaptureImage? RenderResult { get; set; } = Solid(400, 200, 0, 0, 0, 0);
        public bool IsRenderFailing { get; set; }
        public CaptureImage? Copied { get; private set; }
        public int Copies { get; private set; }
        public bool IsClipboardStuck { get; set; }
        public TaskCompletionSource<bool?>? SaveGate { get; set; }
        public TaskCompletionSource<IReadOnlyList<string>?>? ReadGate { get; set; }
        public CaptureImage? Saved { get; private set; }
        public string? SuggestedName { get; private set; }
        public bool? SaveResult { get; set; } = true;
        public (CaptureImage Image, double Scale)? Pinned { get; private set; }
        public CaptureImage? Read { get; private set; }
        public IReadOnlyList<string>? Lines { get; set; } = new[] { "Total", "42" };
        public string? CopiedText { get; private set; }
        public List<(string Line, QuickCaptureStatusKind Kind)> Statuses { get; } = [];

        public Task<QuickCaptureFrame?> FreezeAsync()
        {
            Freezes++;
            return Task.FromResult(Frame);
        }

        public QuickCaptureFrame? Shown { get; private set; }

        public void Show(QuickCaptureFrame frame, QuickCaptureSnapshot snapshot)
        {
            Shows++;
            Shown = frame;
        }

        public void Update(QuickCaptureSnapshot snapshot, CaptureImage? preview) => Previews.Add(preview);

        public Task<CaptureImage?> RenderShapesAsync()
        {
            Renders++;
            return Task.FromResult(IsRenderFailing ? null : RenderResult);
        }

        public void Close() => Closes++;

        public Task<bool> CopyImageAsync(CaptureImage image)
        {
            Copied = image;
            Copies++;
            // A clipboard callback that never comes back.
            return IsClipboardStuck ? new TaskCompletionSource<bool>().Task : Task.FromResult(true);
        }

        public Task<bool?> SaveImageAsync(CaptureImage image, string suggestedFileName)
        {
            Saved = image;
            SuggestedName = suggestedFileName;
            return SaveGate?.Task ?? Task.FromResult(SaveResult);
        }

        public Task<bool> PinImageAsync(CaptureImage image, double scale)
        {
            Pinned = (image, scale);
            return Task.FromResult(true);
        }

        public Task<IReadOnlyList<string>?> ReadTextAsync(CaptureImage image)
        {
            Read = image;
            return ReadGate?.Task ?? Task.FromResult(Lines);
        }

        public Task<bool> CopyTextAsync(string text)
        {
            CopiedText = text;
            return Task.FromResult(true);
        }

        public void ShowStatus(string line, QuickCaptureStatusKind kind) => Statuses.Add((line, kind));
    }

    [Fact]
    public async Task RetargetMovesTheCaptureToAnotherMonitorAndStartsOver()
    {
        var (session, driver) = await SelectedAsync();
        session.SelectInk(QuickCaptureInk.Sky);
        var other = new QuickCaptureFrame(new QuickCaptureScreen(new PixelRect(0, 0, 300, 120), 1.5), Numbered(300, 120));
        session.Retarget(other);
        Assert.Same(other, session.Frame);
        Assert.Same(other, driver.Shown);
        Assert.Null(session.Model.Selection);
        Assert.Equal(200, session.Model.CanvasWidth);
        Assert.Equal(80, session.Model.CanvasHeight);
        Assert.Equal(QuickCaptureInk.Sky, session.Model.Ink);
        var shows = driver.Shows;
        session.Retarget(other);
        Assert.Equal(shows, driver.Shows);
    }

    [Fact]
    public async Task RetargetWaitsWhileADragIsUnderway()
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy: false);
        var first = session.Frame;
        session.PointerDown(new(10, 10));
        session.Retarget(new QuickCaptureFrame(new QuickCaptureScreen(new PixelRect(0, 0, 300, 120), 1), Numbered(300, 120)));
        Assert.Same(first, session.Frame);
    }

    [Fact]
    public async Task RetargetKeepsTheInstantMode()
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(QuickCaptureMode.InstantText);
        session.Retarget(new QuickCaptureFrame(new QuickCaptureScreen(new PixelRect(0, 0, 300, 120), 1), Numbered(300, 120)));
        Assert.True(session.Model.IsInstantText);
    }

    private static async Task<(QuickCaptureSession Session, FakeDriver Driver)> SelectedAsync(bool isInstantCopy = false)
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy);
        session.PointerDown(new(10, 10));
        session.PointerMove(new(60, 40), isShift: false);
        await session.PointerUpAsync();
        return (session, driver);
    }

    private static async Task DrawAsync(QuickCaptureSession session, QuickCaptureTool tool, CapturePoint from, CapturePoint to)
    {
        await session.ApplyAsync(new QuickCaptureIntent(QuickCaptureIntentKind.Tool) { Tool = tool });
        session.PointerDown(from);
        session.PointerMove(to, isShift: false);
        await session.PointerUpAsync();
    }

    private static Task PressAsync(QuickCaptureSession session, uint virtualKey) =>
        session.ApplyAsync(QuickCaptureKeys.ForKey(virtualKey, default)!.Value);

    [Fact]
    public async Task EnterCopiesTheSelectionAtFullResolutionAndCloses()
    {
        var (session, driver) = await SelectedAsync();
        Assert.Equal(1, driver.Shows);
        Assert.Equal(new CaptureRect(10, 10, 50, 30), session.Model.Selection);
        await PressAsync(session, 0x0D);
        var copied = driver.Copied;
        Assert.NotNull(copied);
        Assert.Equal(100, copied.Width);
        Assert.Equal(60, copied.Height);
        Assert.Equal(At(driver.Frame!.Image, 20, 20), At(copied, 0, 0));
        Assert.Equal(("Screenshot copied (100×60)", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
        Assert.Equal(1, driver.Closes);
        Assert.False(session.IsActive);
        Assert.Equal(0, driver.Renders);
    }

    [Fact]
    public async Task InstantCopyCopiesOnRelease()
    {
        var (session, driver) = await SelectedAsync(isInstantCopy: true);
        Assert.NotNull(driver.Copied);
        Assert.False(session.IsActive);
    }

    [Fact]
    public async Task InstantCopyOfTheFullScreenCopiesTheWholeMonitor()
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy: true);
        await session.ApplyAsync(QuickCaptureKeys.ForCharacter('a')!.Value);
        Assert.Equal(400, driver.Copied!.Width);
        Assert.Equal(200, driver.Copied.Height);
    }

    [Fact]
    public async Task NothingIsCopiedBeforeASelectionExists()
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy: false);
        await PressAsync(session, 0x0D);
        Assert.Null(driver.Copied);
        Assert.True(session.IsActive);
    }

    [Fact]
    public async Task EscapeClosesWithoutOutput()
    {
        var (session, driver) = await SelectedAsync();
        await PressAsync(session, 0x1B);
        Assert.False(session.IsActive);
        Assert.Null(driver.Copied);
        Assert.Empty(driver.Statuses);
        Assert.Equal(1, driver.Closes);
    }

    [Fact]
    public async Task AFailedFreezeSaysSoAndOpensNothing()
    {
        var driver = new FakeDriver { Frame = null };
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy: false);
        Assert.False(session.IsActive);
        Assert.Equal(0, driver.Shows);
        Assert.Equal(("Couldn't capture the screen.", QuickCaptureStatusKind.Failure), Assert.Single(driver.Statuses));
    }

    [Fact]
    public async Task StartingAgainWhileOpenDoesNotFreezeTwice()
    {
        var (session, driver) = await SelectedAsync();
        await session.StartAsync(isInstantCopy: false);
        Assert.Equal(1, driver.Freezes);
    }

    [Fact]
    public async Task ACancelledSaveSaysNothing()
    {
        var (session, driver) = await SelectedAsync();
        driver.SaveResult = null;
        await session.RunAsync(QuickCaptureAction.Save);
        Assert.NotNull(driver.Saved);
        Assert.Empty(driver.Statuses);
        Assert.False(session.IsActive);
    }

    [Fact]
    public async Task ASavedFileReportsItsSizeAndTheMacName()
    {
        var (session, driver) = await SelectedAsync();
        await session.ApplyAsync(QuickCaptureKeys.ForKey(0x53, new(IsCtrl: true, IsShift: false, IsAlt: false))!.Value);
        Assert.Matches(@"^Screenshot \d{4}-\d{2}-\d{2} at \d{2}\.\d{2}\.\d{2}\.png$", driver.SuggestedName);
        Assert.Equal(("Screenshot saved (100×60)", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
    }

    [Fact]
    public async Task PinPassesTheMonitorScale()
    {
        var (session, driver) = await SelectedAsync();
        await session.RunAsync(QuickCaptureAction.Pin);
        Assert.Equal(2, driver.Pinned!.Value.Scale);
        Assert.Equal(("Screenshot pinned (100×60)", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
    }

    [Fact]
    public async Task OcrReadsTheCleanCropAndCopiesTheLines()
    {
        var (session, driver) = await SelectedAsync();
        await DrawAsync(session, QuickCaptureTool.Blur, new(25, 20), new(50, 35));
        Assert.Single(session.Model.Annotations);
        await session.RunAsync(QuickCaptureAction.Ocr);
        Assert.Equal(At(driver.Frame!.Image, 60, 50), At(driver.Read!, 40, 30));
        Assert.Equal("Total\n42", driver.CopiedText);
        Assert.Equal(("Reading text…", QuickCaptureStatusKind.Progress), driver.Statuses[0]);
        Assert.Equal(("Copied 2 lines of text", QuickCaptureStatusKind.Success), driver.Statuses[^1]);
    }

    [Fact]
    public async Task OcrWithoutARecognizerOrTextSaysWhy()
    {
        var (session, driver) = await SelectedAsync();
        driver.Lines = null;
        await session.RunAsync(QuickCaptureAction.Ocr);
        Assert.Equal(("No text recognizer is installed for your languages.", QuickCaptureStatusKind.Failure), driver.Statuses[^1]);

        (session, driver) = await SelectedAsync();
        driver.Lines = Array.Empty<string>();
        await session.RunAsync(QuickCaptureAction.Ocr);
        Assert.Equal(("No text found in that area.", QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
        Assert.Null(driver.CopiedText);
    }

    [Fact]
    public async Task ABlurBoxIsInTheCopyWithoutRenderingShapes()
    {
        var (session, driver) = await SelectedAsync();
        await DrawAsync(session, QuickCaptureTool.Blur, new(25, 20), new(35, 30));
        await session.RunAsync(QuickCaptureAction.Copy);
        Assert.Equal(0, driver.Renders);
        Assert.NotEqual(At(driver.Frame!.Image, 50, 40), At(driver.Frame.Image, 63, 53));
        Assert.Equal(At(driver.Copied!, 30, 20), At(driver.Copied!, 43, 33));
    }

    [Fact]
    public async Task TextStartsAtAPressAndIsRenderedIntoTheCopy()
    {
        var (session, driver) = await SelectedAsync();
        await session.ApplyAsync(QuickCaptureKeys.ForCharacter('t')!.Value);
        Assert.Equal(QuickCapturePress.BeginText, session.PointerDown(new(20, 20)));
        session.CommitText("Invoice", new(20, 20));
        Assert.Equal("Invoice", Assert.Single(session.Model.Annotations).Text);
        await session.RunAsync(QuickCaptureAction.Copy);
        Assert.Equal(1, driver.Renders);
        Assert.NotNull(driver.Copied);
    }

    [Fact]
    public async Task AFailedRenderCopiesNothing()
    {
        var (session, driver) = await SelectedAsync();
        await DrawAsync(session, QuickCaptureTool.Pen, new(20, 20), new(30, 30));
        driver.IsRenderFailing = true;
        await session.RunAsync(QuickCaptureAction.Copy);
        Assert.Null(driver.Copied);
        Assert.Equal(("Couldn't copy screenshot.", QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
        Assert.False(session.IsActive);
    }

    [Fact]
    public async Task OnlyACommittedRasterMarkSendsANewFrame()
    {
        var (session, driver) = await SelectedAsync();
        driver.Previews.Clear();
        await DrawAsync(session, QuickCaptureTool.Pen, new(20, 20), new(30, 30));
        Assert.All(driver.Previews, p => Assert.Null(p));
        driver.Previews.Clear();
        await session.ApplyAsync(new QuickCaptureIntent(QuickCaptureIntentKind.Tool) { Tool = QuickCaptureTool.Marker });
        session.PointerDown(new(20, 20));
        for (var x = 21; x < 60; x++)
        {
            session.PointerMove(new(x, 25), isShift: false);
        }
        // The view draws the stroke being dragged; no move composes or sends a frame.
        Assert.All(driver.Previews, p => Assert.Null(p));
        await session.PointerUpAsync();
        Assert.NotNull(driver.Previews[^1]);
        Assert.Single(driver.Previews, p => p is not null);
        driver.Previews.Clear();
        await DrawAsync(session, QuickCaptureTool.Pen, new(25, 25), new(35, 35));
        Assert.All(driver.Previews, p => Assert.Null(p));
    }

    [Fact]
    public async Task UndoOfARasterMarkSendsTheFrameBack()
    {
        var (session, driver) = await SelectedAsync();
        await DrawAsync(session, QuickCaptureTool.Blur, new(20, 20), new(40, 30));
        driver.Previews.Clear();
        await session.ApplyAsync(QuickCaptureKeys.ForKey(0x5A, new(IsCtrl: true, IsShift: false, IsAlt: false))!.Value);
        Assert.Same(driver.Frame!.Image, Assert.Single(driver.Previews));
    }

    [Fact]
    public async Task DoubleClickInsideWithTheSelectToolCopies()
    {
        var (session, driver) = await SelectedAsync();
        await session.DoubleTapAsync(new(100, 90));
        Assert.Null(driver.Copied);
        await session.DoubleTapAsync(new(30, 30));
        Assert.NotNull(driver.Copied);
    }

    [Fact]
    public async Task TheWheelChangesTheThickness()
    {
        var (session, _) = await SelectedAsync();
        session.Wheel(120);
        Assert.Equal(QuickCaptureLimits.DefaultThickness + QuickCaptureLimits.ThicknessStep, session.Model.Thickness);
        session.Wheel(-120);
        session.Wheel(-120);
        Assert.Equal(QuickCaptureLimits.DefaultThickness - QuickCaptureLimits.ThicknessStep, session.Model.Thickness);
    }

    [Fact]
    public async Task DraggingInsideWithTheSelectToolMovesAndAHandleResizes()
    {
        var (session, _) = await SelectedAsync();
        session.PointerDown(new(30, 30));
        session.PointerMove(new(40, 35), isShift: false);
        await session.PointerUpAsync();
        Assert.Equal(new CaptureRect(20, 15, 50, 30), session.Model.Selection);
        session.PointerDown(new(70, 45));
        session.PointerMove(new(90, 60), isShift: false);
        await session.PointerUpAsync();
        Assert.Equal(new CaptureRect(20, 15, 70, 45), session.Model.Selection);
    }

    [Fact]
    public async Task ASecondReleaseEndsNothing()
    {
        var driver = new FakeDriver();
        var session = new QuickCaptureSession(driver);
        await session.StartAsync(isInstantCopy: true);
        session.PointerDown(new(10, 10));
        session.PointerMove(new(60, 40), isShift: false);
        Assert.True(session.IsDragging);
        await session.PointerUpAsync();
        Assert.False(session.IsDragging);
        await session.PointerUpAsync();
        Assert.Equal(1, driver.Copies);
    }

    [Fact]
    public async Task CloseAndOtherActionsWaitWhileASaveRuns()
    {
        var (session, driver) = await SelectedAsync();
        driver.SaveGate = new TaskCompletionSource<bool?>();
        var save = session.RunAsync(QuickCaptureAction.Save);
        Assert.False(save.IsCompleted);
        await session.RunAsync(QuickCaptureAction.Close);
        await session.RunAsync(QuickCaptureAction.Copy);
        Assert.True(session.IsActive);
        Assert.Equal(0, driver.Copies);
        Assert.Equal(0, driver.Closes);
        driver.SaveGate.SetResult(true);
        await save;
        Assert.False(session.IsActive);
        Assert.Equal(1, driver.Closes);
        Assert.Equal(QuickCaptureStatusKind.Success, driver.Statuses[^1].Kind);
    }

    [Fact]
    public async Task NoNewCaptureStartsWhileTextIsBeingRead()
    {
        var (session, driver) = await SelectedAsync();
        driver.ReadGate = new TaskCompletionSource<IReadOnlyList<string>?>();
        var read = session.RunAsync(QuickCaptureAction.Ocr);
        Assert.False(session.IsActive);
        await session.StartAsync(isInstantCopy: false);
        await session.RunAsync(QuickCaptureAction.Close);
        Assert.Equal(1, driver.Freezes);
        driver.ReadGate.SetResult(new[] { "42" });
        await read;
        Assert.Equal("42", driver.CopiedText);
        await session.StartAsync(isInstantCopy: false);
        Assert.Equal(2, driver.Freezes);
    }

    [Fact]
    public async Task AClipboardThatNeverAnswersFailsTheCopyAndFreesTheSession()
    {
        var driver = new FakeDriver { IsClipboardStuck = true };
        var session = new QuickCaptureSession(driver, TimeSpan.FromMilliseconds(50));
        await session.StartAsync(isInstantCopy: false);
        session.PointerDown(new(10, 10));
        session.PointerMove(new(60, 40), isShift: false);
        await session.PointerUpAsync();
        await session.RunAsync(QuickCaptureAction.Copy);
        Assert.Equal(("Couldn't copy screenshot.", QuickCaptureStatusKind.Failure), driver.Statuses[^1]);
        await session.StartAsync(isInstantCopy: false);
        Assert.Equal(2, driver.Freezes);
        Assert.True(session.IsActive);
    }

    [Fact]
    public void TheSuggestedNameIsTheMacs() =>
        Assert.Equal("Screenshot 2026-12-10 at 09.05.07.png", QuickCaptureSession.SuggestedFileName(new DateTime(2026, 12, 10, 9, 5, 7)));
}

public sealed class QuickCaptureStatusTests
{
    [Fact]
    public void TheStatusPillHidesAfterTheHudDelayAndANewLineRestartsIt()
    {
        var timers = new FakeTimers();
        var model = new QuickCaptureStatusModel(timers);
        var changes = 0;
        model.Changed += () => changes++;
        model.Show("Reading text…", QuickCaptureStatusKind.Progress);
        model.Show("Copied 2 lines of text", QuickCaptureStatusKind.Success);
        Assert.True(model.IsShown);
        Assert.Equal(QuickCaptureStatusKind.Success, model.Kind);
        Assert.Equal(QuickCaptureStatusModel.DismissDelay, Assert.Single(timers.Live).Delay);
        timers.FireAll();
        Assert.False(model.IsShown);
        Assert.Equal(3, changes);
    }

    [Fact]
    public void ThePillSitsCentredNearTheTopOfTheWorkArea()
    {
        var bounds = QuickCaptureStatusModel.Bounds(new PixelRect(-1920, 40, 1920, 1040), 1.5);
        Assert.Equal(420, bounds.Width);
        Assert.Equal(-1920 + ((1920 - 420) / 2), bounds.X);
        Assert.Equal(40 + 24, bounds.Y);
        Assert.Equal(60, bounds.Height);
    }

    [Fact]
    public void ThePillIsAsWideAsItsLineButNeverWiderThanTheWorkArea()
    {
        var area = new PixelRect(0, 0, 1280, 720);
        var line = QuickCaptureStatusModel.Bounds(area, 2, 150.25);
        Assert.Equal(301, line.Width);
        Assert.Equal((1280 - 301) / 2, line.X);
        var margin = (int)Math.Round(FlashTokens.Space.L * 2);
        var wide = QuickCaptureStatusModel.Bounds(area, 2, 5000);
        Assert.Equal(1280 - (2 * margin), wide.Width);
        Assert.Equal(margin, wide.X);
        Assert.Equal(420, QuickCaptureStatusModel.Bounds(area, 1.5, double.NaN).Width);
    }
}
