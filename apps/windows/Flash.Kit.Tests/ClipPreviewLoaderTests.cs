using Flash.Kit.Clipboard;

namespace Flash.Kit.Tests;

/// <summary>The inspector's reads: one at a time, the latest asked for next, a stale answer never shown, and the
/// recent clips kept.</summary>
public sealed class ClipPreviewLoaderTests
{
    private readonly List<string> _reads = [];
    private readonly Queue<Action> _background = new();
    private readonly Queue<Action> _ui = new();
    private readonly List<string> _shown = [];
    private readonly ClipPreviewLoader _loader;

    public ClipPreviewLoaderTests()
    {
        _loader = new ClipPreviewLoader(Read, _background.Enqueue, _ui.Enqueue);
        _loader.Ready += (id, _) => _shown.Add(id);
    }

    private ClipRead? Read(string id)
    {
        _reads.Add(id);
        return id.StartsWith("bad", StringComparison.Ordinal)
            ? null
            : new ClipRead(ClipPreview.Empty with { Text = id }, null);
    }

    // The running read ends: its work runs in the background, then its answer on the UI thread.
    private void FinishRead()
    {
        _background.Dequeue()();
        _ui.Dequeue()();
    }

    [Fact]
    public void AnUnkeptClipIsReadInTheBackgroundAndShown()
    {
        Assert.Null(_loader.Request("a"));
        Assert.Empty(_reads);
        FinishRead();
        Assert.Equal(["a"], _reads);
        Assert.Equal(["a"], _shown);
    }

    [Fact]
    public void OnlyOneReadRunsAndTheLatestRequestIsReadNext()
    {
        _ = _loader.Request("a");
        _ = _loader.Request("b");
        _ = _loader.Request("c");
        Assert.Single(_background);
        FinishRead();
        // The answer for "a" came after the selection moved on: kept, not shown; "b" was passed over.
        Assert.Empty(_shown);
        Assert.Single(_background);
        FinishRead();
        Assert.Equal(["a", "c"], _reads);
        Assert.Equal(["c"], _shown);
        Assert.Empty(_background);
        Assert.NotNull(_loader.Request("a"));
    }

    [Fact]
    public void AskingAgainForTheClipBeingReadQueuesNothing()
    {
        _ = _loader.Request("a");
        _ = _loader.Request("b");
        _ = _loader.Request("a");
        FinishRead();
        Assert.Empty(_background);
        Assert.Equal(["a"], _shown);
    }

    [Fact]
    public void AKeptClipComesBackAtOnceWithoutARead()
    {
        _ = _loader.Request("a");
        FinishRead();
        var kept = _loader.Request("a");
        Assert.Equal("a", kept?.Preview.Text);
        Assert.Equal(["a"], _reads);
        Assert.Empty(_background);
    }

    [Fact]
    public void AKeptClipCancelsTheWaitingRead()
    {
        _ = _loader.Request("a");
        FinishRead();
        _ = _loader.Request("b");
        _ = _loader.Request("c");
        Assert.NotNull(_loader.Request("a"));
        FinishRead();
        Assert.Equal(["a", "b"], _reads);
        Assert.Equal(["a"], _shown);
        Assert.Empty(_background);
    }

    [Fact]
    public void TheLeastRecentlyShownClipGoesFirstPastTheCapacity()
    {
        for (var i = 0; i < ClipPreviewLoader.Capacity; i++)
        {
            _ = _loader.Request($"c{i}");
            FinishRead();
        }
        // Showing c0 again makes c1 the oldest, which the next clip pushes out.
        Assert.NotNull(_loader.Request("c0"));
        _ = _loader.Request("new");
        FinishRead();
        Assert.NotNull(_loader.Request("c0"));
        Assert.NotNull(_loader.Request("c2"));
        Assert.Null(_loader.Request("c1"));
    }

    [Fact]
    public void AClearDropsTheKeptClipsAndTheRunningReadsAnswer()
    {
        _ = _loader.Request("a");
        FinishRead();
        _ = _loader.Request("b");
        _loader.Clear();
        FinishRead();
        Assert.Equal(["a"], _shown);
        Assert.Null(_loader.Request("a"));
        Assert.Null(_loader.Request("b"));
    }

    [Fact]
    public void AClipAskedForAgainAfterAClearIsReadAgain()
    {
        _ = _loader.Request("a");
        _loader.Clear();
        // The read running for "a" is one to drop, so asking again waits for it and then reads anew.
        _ = _loader.Request("a");
        FinishRead();
        Assert.Empty(_shown);
        FinishRead();
        Assert.Equal(["a", "a"], _reads);
        Assert.Equal(["a"], _shown);
    }

    [Fact]
    public void AForgottenClipIsKeptButNotShown()
    {
        _ = _loader.Request("a");
        _ = _loader.Request("b");
        _loader.Forget();
        FinishRead();
        Assert.Empty(_shown);
        Assert.Empty(_background);
        Assert.NotNull(_loader.Request("a"));
    }

    [Fact]
    public void AClipThatCannotBeReadIsNeitherKeptNorShownAndTheNextStillRuns()
    {
        _ = _loader.Request("bad");
        _ = _loader.Request("b");
        FinishRead();
        FinishRead();
        Assert.Equal(["b"], _shown);
        Assert.Null(_loader.Request("bad"));
    }

    [Fact]
    public void AReadThatThrowsStillHandsBackSoTheNextRuns()
    {
        var loader = new ClipPreviewLoader(_ => throw new IOException("disk"), _background.Enqueue, _ui.Enqueue);
        _ = loader.Request("a");
        _ = loader.Request("b");
        Assert.Throws<IOException>(() => _background.Dequeue()());
        _ui.Dequeue()();
        Assert.Single(_background);
    }
}
