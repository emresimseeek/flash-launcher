using System.Text.Json;
using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>A block the test builds row by row; records whether it was disposed.</summary>
internal sealed class FakeBlock(ulong queryNo, ulong blockNo, params (string Title, ushort Kind)[] rows) : IRowBlock
{
    public ulong QueryNo { get; } = queryNo;

    public ulong BlockNo { get; } = blockNo;

    public int Count => rows.Length;

    public bool Disposed { get; private set; }

    public ResultRecord Record(int index) =>
        new(0, 1, rows[index].Kind, 1, rows[index].Title, "", "", "", []);

    public void Dispose() => Disposed = true;
}

public sealed class SearchSessionTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly List<string> _opened = [];

    private SearchSession Session() => new(_core, _timers, p => _opened.Add(p.Action.Argument));

    private static FakeBlock Rows(ulong q, params string[] titles) => new(q, 1, [.. titles.Select(t => (t, SearchSession.AppKind))]);

    [Fact]
    public void TypingSendsOneSearchPerChange()
    {
        var s = Session();
        s.TextChanged("p");
        s.TextChanged("pa");
        s.TextChanged("pai");
        Assert.Equal(["p", "pa", "pai"], _core.Searches);
    }

    [Fact]
    public void CompositionIsNotSearchedUntilItEnds()
    {
        var s = Session();
        s.CompositionStarted();
        s.TextChanged("k");
        s.TextChanged("ka");
        Assert.Empty(_core.Searches);
        s.CompositionEnded("か");
        Assert.Equal(["か"], _core.Searches);
    }

    [Fact]
    public void OnlyTheLatestQueryIsShown()
    {
        var s = Session();
        s.TextChanged("p");
        s.TextChanged("pa");
        var old = Rows(1, "Paint");
        s.OnResults(old);
        Assert.True(old.Disposed);
        Assert.Null(s.Block);
        var latest = Rows(2, "Paint");
        s.OnResults(latest);
        Assert.Same(latest, s.Block);
    }

    [Fact]
    public void SecondBlockOfTheSameQueryRefillsTheRows()
    {
        var s = Session();
        var shown = new ShownBlock();
        var titles = new List<string>();
        s.Changed += () =>
        {
            // What the window does on each change: refill every realized row from the current block.
            if (s.Block is { } block && shown.NeedsRefill(block))
            {
                titles = [.. Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title)];
            }
        };
        s.TextChanged("p");
        s.OnResults(Rows(1, "Paint", "Photos"));
        Assert.Equal(["Paint", "Photos"], titles);
        s.OnResults(new FakeBlock(1, 2, ("Phone Link", 0), ("Paint", 0)));
        Assert.Equal(["Phone Link", "Paint"], titles);
        s.MoveDown();
        Assert.False(shown.NeedsRefill(s.Block!));
        s.Clear();
        shown.Clear();
        s.TextChanged("p");
        s.OnResults(Rows(2, "Paint"));
        Assert.Equal(["Paint"], titles);
    }

    [Fact]
    public void CompositionKeepsThePanelKeysForTheInputMethod()
    {
        var s = Session();
        Assert.False(s.Composing);
        s.CompositionStarted();
        Assert.True(s.Composing);
        s.CompositionEnded("か");
        Assert.False(s.Composing);
        s.CompositionStarted();
        s.Clear();
        Assert.False(s.Composing);
    }

    [Fact]
    public void ReplacingResultsDisposesTheOldBlock()
    {
        var s = Session();
        s.TextChanged("p");
        var first = Rows(1, "Paint", "Photos");
        s.OnResults(first);
        var second = new FakeBlock(1, 2, ("Paint", 0), ("Photos", 0));
        s.OnResults(second);
        Assert.True(first.Disposed);
        Assert.False(second.Disposed);
        s.Clear();
        Assert.True(second.Disposed);
    }

    [Fact]
    public void SecondBlockOfTheSameQueryKeepsTheSelection()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b", "c"));
        s.MoveDown();
        s.MoveDown();
        s.OnResults(new FakeBlock(1, 2, ("a", 0), ("b", 0), ("c", 0), ("d", 0)));
        Assert.Equal(2, s.Selection);
        s.TextChanged("pa");
        s.OnResults(Rows(2, "a", "b", "c"));
        Assert.Equal(0, s.Selection);
    }

    [Fact]
    public void ResultsStaleReRunsTheVisibleQuery()
    {
        var s = Session();
        s.TextChanged("pai");
        s.ResultsStale(visible: true);
        Assert.Equal(["pai", "pai"], _core.Searches);
        s.ResultsStale(visible: false);
        Assert.Equal(2, _core.Searches.Count);
    }

    [Fact]
    public void StaleReRunKeepsTheSelection()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b", "c"));
        s.MoveDown();
        s.MoveDown();
        s.ResultsStale(visible: true);
        s.OnResults(Rows(2, "a", "b"));
        Assert.Equal(1, s.Selection);
    }

    [Fact]
    public void EmptyQueryShowsTheSearchRowOnlyInCompactMode()
    {
        var s = Session();
        s.Mode = WindowMode.Compact;
        s.TextChanged("p");
        var block = Rows(1, "Paint");
        s.OnResults(block);
        s.TextChanged("   ");
        Assert.Equal(SessionView.SearchOnly, s.View);
        Assert.True(block.Disposed);
        Assert.Equal(["p"], _core.Searches);
        Assert.Equal(0, _core.HomeCount);
        // A late block of the old query is dropped.
        var late = Rows(1, "Paint");
        s.OnResults(late);
        Assert.True(late.Disposed);
    }

    [Fact]
    public void NoResultsShowsTheLine()
    {
        var s = Session();
        s.TextChanged("zzzz");
        s.OnResults(Rows(1));
        Assert.Equal(SessionView.NoResults, s.View);
        Assert.Equal("No results", AppModel.NoResults.Text);
        s.Activate();
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void ArrowKeysMoveSelectionWithinBounds()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b"));
        s.MoveUp();
        Assert.Equal(0, s.Selection);
        s.MoveDown();
        s.MoveDown();
        s.MoveDown();
        Assert.Equal(1, s.Selection);
        s.MoveUp();
        Assert.Equal(0, s.Selection);
    }

    [Fact]
    public void ClickThenEnterActivatesTheClickedRow()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b", "c"));
        s.Select(2);
        s.Activate();
        Assert.Equal((1UL, 1UL, 2U), _core.Activated.Single());
    }

    [Fact]
    public void DoubleClickActivatesTheClickedRow()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b"));
        s.ActivateRow(1);
        Assert.Equal((1UL, 1UL, 1U), _core.Activated.Single());
    }

    [Fact]
    public void EnterBeforeTheLatestBlockActivatesItsTopRow()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b"));
        s.MoveDown();
        s.TextChanged("pa");
        s.Activate();
        Assert.True(s.PendingEnter);
        Assert.Empty(_core.Activated);
        _core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.OpenApp, "Microsoft.Paint_8wekyb3d8bbwe!App"));
        s.OnResults(Rows(2, "a", "b"));
        Assert.Equal((2UL, 1UL, 0U), _core.Activated.Single());
        Assert.Equal(["Microsoft.Paint_8wekyb3d8bbwe!App"], _opened);
        Assert.False(s.PendingEnter);
    }

    [Fact]
    public void EnterRacingADeliveredBlockIsNotSwallowed()
    {
        var s = Session();
        s.TextChanged("p");
        s.Activate();
        // The block was already on its way when Enter came; its arrival performs the Enter.
        _core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.OpenApp, "x!App"));
        s.OnResults(Rows(1, "a"));
        Assert.Equal(["x!App"], _opened);
    }

    [Fact]
    public void EnterOnAStaleBlockReSearches()
    {
        var s = Session();
        s.TextChanged("p");
        s.OnResults(Rows(1, "a", "b"));
        _core.Activations.Enqueue((_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", ""));
        s.Activate();
        Assert.True(s.PendingEnter);
        Assert.Equal(["p", "p"], _core.Searches);
        _core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.OpenApp, "a!App"));
        s.OnResults(Rows(2, "a", "b"));
        Assert.Equal(["a!App"], _opened);
    }

    [Fact]
    public void PendingEnterExpiresAfter500Ms()
    {
        var s = Session();
        s.TextChanged("p");
        s.Activate();
        Assert.Equal(SearchSession.PendingEnterLimit, _timers.Live.Single().Delay);
        Assert.Equal(TimeSpan.FromMilliseconds(500), SearchSession.PendingEnterLimit);
        _timers.FireAll();
        Assert.False(s.PendingEnter);
        s.OnResults(Rows(1, "a"));
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void TypingClearsPendingEnter()
    {
        var s = Session();
        s.TextChanged("p");
        s.Activate();
        s.TextChanged("pa");
        Assert.False(s.PendingEnter);
        Assert.Empty(_timers.Live);
        s.OnResults(Rows(2, "a"));
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void MatchesBecomeBoldRunsAndOutOfRangeIsIgnored()
    {
        Assert.Equal([new TitleRun("Pai", true), new TitleRun("nt", false)], TitleRuns.Split("Paint", [(0, 3)]));
        Assert.Equal([new TitleRun("P", false), new TitleRun("a", true), new TitleRun("int", false)], TitleRuns.Split("Paint", [(1, 1), (3, 9), (0, 0)]));
        Assert.Equal([new TitleRun("Paint", false)], TitleRuns.Split("Paint", [(5, 1)]));
        Assert.Equal([new TitleRun("", false)], TitleRuns.Split("", []));
    }

    [Fact]
    public void HotkeyWhileVisibleHidesAndClears()
    {
        var panel = new FakePanel();
        var controller = new LauncherController(panel);
        var s = Session();
        controller.Toggle(ShowSource.Hotkey);
        s.TextChanged("p");
        var block = Rows(1, "a");
        s.OnResults(block);
        controller.Toggle(ShowSource.Hotkey);
        s.Clear();
        Assert.Equal(["show Hotkey", "hide Toggle", "reset"], panel.Calls);
        Assert.True(block.Disposed);
        Assert.Equal("", s.Text);
    }

    [Fact]
    public void FooterPrimaryActivatesLikeEnter()
    {
        var enter = Session();
        enter.TextChanged("p");
        enter.OnResults(Rows(1, "a", "b"));
        enter.MoveDown();
        enter.Activate();
        // The footer button calls the same Activate on the same state.
        var footer = new SearchSession(_core, _timers, p => _opened.Add(p.Action.Argument));
        footer.TextChanged("p");
        footer.OnResults(Rows(2, "a", "b"));
        footer.MoveDown();
        footer.Activate();
        Assert.Equal(_core.Activated[0].Row, _core.Activated[1].Row);
        Assert.True(footer.SelectedIsApp);
    }

    // The real core over the scenario fixture's app names.
    private static Flash.Core.Core RealCore(Scratch scratch, EventQueue events)
    {
        var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = events.Add });
        var fixture = Path.Combine(AppContext.BaseDirectory, "..", "..", "..", "..", "..", "..", "tests", "scenarios", "fixtures", "apps-small.json");
        using var json = JsonDocument.Parse(File.ReadAllText(fixture));
        var records = json.RootElement.EnumerateArray().Select(e => new AppRecord(
            e.GetProperty("stable_id").GetString()!,
            e.GetProperty("name").GetString()!,
            e.TryGetProperty("alt_names", out var alts) ? [.. alts.EnumerateArray().Select(a => a.GetString()!)] : [],
            e.GetProperty("stable_id").GetString()!,
            e.GetProperty("stable_id").GetString()!,
            0)).ToList();
        core.AppsSync(records);
        return core;
    }

    [Fact]
    public void EnterOnAnAppRowLaunchesItsAumid()
    {
        using var scratch = new Scratch("session-enter");
        using var events = new EventQueue();
        using var core = RealCore(scratch, events);
        var client = new CoreClient(core);
        var opened = new List<string>();
        var s = new SearchSession(client, _timers, p => opened.Add(p.Action.Argument));
        s.TextChanged("safari");
        s.OnResults(new CoreRowBlock(events.Block(1)));
        Assert.Equal("Safari", s.Block!.Record(0).Title);
        Assert.Equal("Application", SearchSession.KindLabel(s.Block.Record(0).Kind));
        s.Activate();
        Assert.Equal(["com.apple.Safari"], opened);
        s.Clear();
    }

    [Fact]
    public void RealCoreAnswersOnlyTheLatestQuery()
    {
        using var scratch = new Scratch("session-latest");
        using var events = new EventQueue();
        using var core = RealCore(scratch, events);
        var s = new SearchSession(new CoreClient(core), _timers, _ => { });
        s.TextChanged("s");
        s.TextChanged("sl");
        s.OnResults(new CoreRowBlock(events.Block(2)));
        Assert.Equal("Slack", s.Block!.Record(0).Title);
        s.TextChanged("zzzzqq");
        s.OnResults(new CoreRowBlock(events.Block(3)));
        Assert.Equal(SessionView.NoResults, s.View);
        s.Clear();
    }
}
