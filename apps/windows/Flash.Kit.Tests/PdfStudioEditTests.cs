using Flash.Kit.PdfStudio;

namespace Flash.Kit.Tests;

public sealed class PdfStudioEditTests
{
    private static readonly PdfToolOutcome _written = new(@"C:\data\out.pdf", null);

    // The queue's plugin side: every run is kept, with the callback that finishes it.
    private sealed class FakeRuns
    {
        public List<(PdfToolRequest Request, Action<PdfToolOutcome> Done)> Runs { get; } = [];

        public int Cancels { get; private set; }

        public PdfEditQueue Queue() => new((request, done) => Runs.Add((request, done)), () => Cancels++);
    }

    private static PdfToolRequest Request(int page) => PdfStudioForms.Rotate(@"C:\w.pdf", page, isClockwise: true);

    private static PdfEdit Edit(string label, List<string> log, int page = 1, Func<Task>? apply = null) => new(
        label,
        () =>
        {
            log.Add($"build {label}");
            return Request(page);
        },
        (_, _) =>
        {
            log.Add($"apply {label}");
            return apply?.Invoke() ?? Task.CompletedTask;
        });

    // An apply that awaited a task finishes on the test's context; this waits for it without a fixed sleep.
    private static async Task Until(Func<bool> condition)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (!condition() && DateTime.UtcNow < deadline)
        {
            await Task.Delay(1, TestContext.Current.CancellationToken);
        }
        Assert.True(condition());
    }

    [Fact]
    public void Queue_KeepsAnEditQueuedWhileOneRuns()
    {
        var runs = new FakeRuns();
        var log = new List<string>();
        var queue = runs.Queue();
        queue.Enqueue(Edit("Rotating page…", log));
        queue.Enqueue(Edit("Stamping…", log));
        Assert.Single(runs.Runs);
        Assert.True(queue.IsBusy);
        Assert.Equal("Rotating page… (1 more waiting)", queue.Status);

        runs.Runs[0].Done(_written);
        Assert.Equal(2, runs.Runs.Count);
        Assert.Equal("Stamping…", queue.Status);
        runs.Runs[1].Done(_written);
        Assert.Equal(["build Rotating page…", "apply Rotating page…", "build Stamping…", "apply Stamping…"], log);
        Assert.False(queue.IsBusy);
        Assert.Null(queue.Status);
    }

    [Fact]
    public async Task Queue_BuildsTheNextEditOnlyAfterThePreviousOneApplied()
    {
        var runs = new FakeRuns();
        var log = new List<string>();
        var applying = new TaskCompletionSource();
        var queue = runs.Queue();
        queue.Enqueue(Edit("first", log, apply: () => applying.Task));
        queue.Enqueue(Edit("second", log));
        runs.Runs[0].Done(_written);
        Assert.Equal(["build first", "apply first"], log);
        Assert.Single(runs.Runs);

        applying.SetResult();
        await Until(() => runs.Runs.Count == 2);
        Assert.Equal("build second", log[^1]);
    }

    [Fact]
    public void Queue_SkipsAnEditThatNoLongerApplies()
    {
        var runs = new FakeRuns();
        var log = new List<string>();
        var queue = runs.Queue();
        queue.Enqueue(new PdfEdit("gone", () => null, (_, _) => Task.CompletedTask));
        queue.Enqueue(Edit("kept", log));
        Assert.Single(runs.Runs);
        Assert.Equal(["build kept"], log);
    }

    [Fact]
    public void Queue_SuspendPutsTheRunningEditBackFirst()
    {
        var runs = new FakeRuns();
        var log = new List<string>();
        var queue = runs.Queue();
        queue.Enqueue(Edit("first", log, page: 1));
        queue.Enqueue(Edit("second", log, page: 2));
        queue.Suspend();
        Assert.Equal(1, runs.Cancels);
        Assert.True(queue.IsBusy);

        // The stopped run's late answer is not taken.
        runs.Runs[0].Done(_written);
        Assert.DoesNotContain("apply first", log);

        queue.Resume();
        Assert.Equal(2, runs.Runs.Count);
        Assert.Equal("1", runs.Runs[1].Request.Values["pages"]);
    }

    [Fact]
    public void Queue_WaitsWhileSuspended()
    {
        var runs = new FakeRuns();
        var queue = runs.Queue();
        queue.Suspend();
        queue.Enqueue(Edit("first", []));
        Assert.Empty(runs.Runs);
        queue.Resume();
        Assert.Single(runs.Runs);
    }

    [Fact]
    public void Queue_ClearDropsALateOutcome()
    {
        var runs = new FakeRuns();
        var log = new List<string>();
        var queue = runs.Queue();
        queue.Enqueue(Edit("first", log));
        queue.Enqueue(Edit("second", log));
        queue.Clear();
        Assert.Equal(1, runs.Cancels);
        Assert.False(queue.IsBusy);
        runs.Runs[0].Done(_written);
        Assert.Equal(["build first"], log);
        Assert.Single(runs.Runs);
    }

    [Fact]
    public async Task Queue_ClearTellsARunningApplyItNoLongerCounts()
    {
        var runs = new FakeRuns();
        var applying = new TaskCompletionSource();
        bool? counted = null;
        var queue = runs.Queue();
        queue.Enqueue(new PdfEdit("first", () => Request(1), async (_, stillCounts) =>
        {
            await applying.Task;
            counted = stillCounts();
        }));
        runs.Runs[0].Done(_written);
        queue.Clear();
        Assert.Equal(0, runs.Cancels);
        applying.SetResult();
        await Until(() => counted is not null);
        Assert.False(counted);
    }

    [Fact]
    public void Guard_TheSameCommandTwiceGoesAhead()
    {
        var guard = new PdfConfirmGuard();
        Assert.False(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
        guard.Disarm(PdfStudioCommand.CloseDocument);
        Assert.True(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
        Assert.False(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
    }

    [Fact]
    public void Guard_AnotherCommandForgetsTheWarning()
    {
        var guard = new PdfConfirmGuard();
        Assert.False(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
        guard.Disarm(PdfStudioCommand.NextPage);
        Assert.False(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
        guard.Reset();
        Assert.False(guard.Confirm(PdfStudioCommand.CloseDocument, isNeeded: true));
        Assert.False(guard.Confirm(PdfStudioCommand.Browse, isNeeded: true));
    }

    [Fact]
    public void Guard_NeverStopsAStepThatLosesNothing() =>
        Assert.True(new PdfConfirmGuard().Confirm(PdfStudioCommand.CloseDocument, isNeeded: false));

    [Fact]
    public void Limits_EditsTakeAtMostTheAttachmentCap()
    {
        Assert.Equal(25L * 1024 * 1024, PdfStudioLimits.AttachBytes);
        Assert.True(PdfStudioLimits.CanEdit(PdfStudioLimits.AttachBytes));
        Assert.False(PdfStudioLimits.CanEdit(PdfStudioLimits.AttachBytes + 1));
    }

    [Fact]
    public void Limits_ViewingNeedsNoPlugin()
    {
        Assert.True(PdfStudioLimits.NeedsPlugin(PdfStudioCommand.Stamp));
        Assert.True(PdfStudioLimits.NeedsPlugin(PdfStudioCommand.CopyAllText));
        Assert.False(PdfStudioLimits.NeedsPlugin(PdfStudioCommand.Save));
        Assert.False(PdfStudioLimits.NeedsPlugin(PdfStudioCommand.ExportPng));
        Assert.False(PdfStudioLimits.NeedsPlugin(PdfStudioCommand.ZoomIn));
    }

    [Fact]
    public void Limits_MergeChecksTheTotal()
    {
        var half = PdfStudioLimits.AttachBytes / 2;
        Assert.Null(PdfStudioLimits.MergeError([half, half]));
        Assert.NotNull(PdfStudioLimits.MergeError([half, half, 2]));
        Assert.Null(PdfStudioLimits.MergeError([-5, 10]));
    }

    [Fact]
    public void Model_ALargeFileOpensButCannotEdit()
    {
        var model = new PdfStudioModel();
        model.SetDocument(new PdfOpenedDocument("big.pdf", @"C:\big.pdf", 1, null), 3, PdfStudioLimits.AttachBytes + 1);
        Assert.True(model.HasDocument);
        Assert.False(model.CanEdit);
    }

    [Fact]
    public void PageKeys_ATurnRedrawsOnlyThatPage()
    {
        var keys = new PdfPageKeys();
        keys.Reset(3);
        var look = keys.Look.ToList();
        var text = keys.Text.ToList();
        keys.Apply(PdfPageChange.Turned(2), 3);
        Assert.Equal(look[0], keys.Look[0]);
        Assert.NotEqual(look[1], keys.Look[1]);
        Assert.Equal(look[2], keys.Look[2]);
        Assert.Equal(text, keys.Text);
    }

    [Fact]
    public void PageKeys_AStampRenewsTheKeysOfItsPages()
    {
        var keys = new PdfPageKeys();
        keys.Reset(3);
        var look = keys.Look.ToList();
        var text = keys.Text.ToList();
        keys.Apply(PdfPageChange.Stamped("1,3", 3), 3);
        Assert.NotEqual(look[0], keys.Look[0]);
        Assert.Equal(look[1], keys.Look[1]);
        Assert.NotEqual(text[2], keys.Text[2]);
        Assert.Equal(text[1], keys.Text[1]);
    }

    [Fact]
    public void PageKeys_AReorderMovesTheKeysWithThePages()
    {
        var keys = new PdfPageKeys();
        keys.Reset(3);
        var look = keys.Look.ToList();
        var edit = PdfPageOrder.Move(3, 3, -1)!;
        keys.Apply(PdfPageChange.Reordered(edit), 3);
        Assert.Equal([look[0], look[2], look[1]], keys.Look);
        var duplicate = PdfPageOrder.Duplicate(3, 1)!;
        keys.Apply(PdfPageChange.Reordered(duplicate), 4);
        Assert.Equal(keys.Look[0], keys.Look[1]);
    }

    [Fact]
    public void PageKeys_AnAppendKeepsTheFirstPages()
    {
        var keys = new PdfPageKeys();
        keys.Reset(2);
        var look = keys.Look.ToList();
        keys.Apply(PdfPageChange.Appended(2), 5);
        Assert.Equal(5, keys.Look.Count);
        Assert.Equal(look, keys.Look.Take(2));
        Assert.Equal(5, keys.Look.Distinct().Count());
    }

    [Fact]
    public void PageKeys_ACountThatDoesNotAddUpStartsOver()
    {
        var keys = new PdfPageKeys();
        keys.Reset(3);
        var look = keys.Look.ToList();
        keys.Apply(PdfPageChange.Turned(1), 4);
        Assert.Equal(4, keys.Look.Count);
        Assert.Empty(keys.Look.Intersect(look));
    }

    [Fact]
    public void Model_KeepsTheTextAcrossATurn()
    {
        var model = TextModel();
        model.SetDocument(new PdfOpenedDocument("a.pdf", @"C:\a.pdf", 2, PdfPageChange.Turned(2)), 3, 100);
        Assert.NotNull(model.Texts);
        Assert.Equal("two", model.Texts!.Of(2));
    }

    [Fact]
    public void Model_KeepsTheTextAcrossAReorder()
    {
        var model = TextModel();
        model.SetDocument(new PdfOpenedDocument("a.pdf", @"C:\a.pdf", 2, PdfPageChange.Reordered(PdfPageOrder.Delete(3, 1)!)), 2, 100);
        Assert.Equal("two", model.Texts!.Of(1));
        Assert.Equal("three", model.Texts.Of(2));
    }

    [Fact]
    public void Model_ReadsTheTextAgainAfterAStamp()
    {
        var model = TextModel();
        model.SetDocument(new PdfOpenedDocument("a.pdf", @"C:\a.pdf", 1, PdfPageChange.Stamped("", 3)), 3, 100);
        Assert.Null(model.Texts);
    }

    [Fact]
    public void Model_KeepsTheSearchAcrossAnEditThatKeptTheText()
    {
        var model = TextModel();
        model.SetFieldText("three");
        Assert.Equal(3, model.Search.CurrentPage);
        model.SetDocument(new PdfOpenedDocument("a.pdf", @"C:\a.pdf", 1, PdfPageChange.Turned(1)), 3, 100);
        Assert.Equal("1 of 1", model.Search.Status);
    }

    [Fact]
    public void RenderWidth_KeepsTheWantedWidthWhenItFits() =>
        Assert.Equal(1200.0, PdfZoom.RenderWidth(612, 792, 1200));

    [Fact]
    public void RenderWidth_CapsTheArea()
    {
        var width = PdfZoom.RenderWidth(612, 792, 8000);
        var height = width * 792 / 612;
        Assert.True(width * height <= PdfZoom.MaxRenderArea);
        Assert.True(width > 3000);
    }

    [Fact]
    public void RenderWidth_CapsATallPagesHeight()
    {
        var width = PdfZoom.RenderWidth(100, 10000, 2000);
        Assert.True(width * 100 <= PdfZoom.MaxRenderPixels);
    }

    [Fact]
    public void RenderWidth_FallsBackForAnUnknownSize()
    {
        Assert.Equal(1.0, PdfZoom.RenderWidth(0, 792, 800));
        Assert.Equal(1.0, PdfZoom.RenderWidth(612, 792, double.NaN));
    }

    private static PdfStudioModel TextModel()
    {
        var model = new PdfStudioModel();
        model.SetDocument(new PdfOpenedDocument("a.pdf", @"C:\a.pdf", 1, null), 3, 100);
        model.SetTexts(PdfPageTexts.Parse("--- Page 1 ---\none\n--- Page 2 ---\ntwo\n--- Page 3 ---\nthree"));
        return model;
    }
}
