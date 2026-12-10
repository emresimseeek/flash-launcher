using Flash.Core;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>
/// What the grid host rebuilds on each render, how cell images are resolved and refreshed, and how the
/// session's arrows behave per layout (grid moves in two dimensions, list and agenda stay linear).
/// </summary>
public sealed class PluginGridModelTests
{
    private sealed class Block(ulong queryNo, ulong blockNo, int count) : IRowBlock
    {
        public ulong QueryNo => queryNo;
        public ulong BlockNo => blockNo;
        public int Count => count;
        public int Reads { get; private set; }
        public ResultRecord Record(int index)
        {
            Reads++;
            return new(0, 1, 0, 1, $"Title {index}", $"Sub {index}", "", "", []);
        }
        public void Dispose() { }
    }

    private static readonly BlockLayoutInfo _grid3 = new(BlockLayoutKind.Grid, 3, 1, 1, false);

    [Fact]
    public void FirstShowRebindsAndSnapshotsRowsWithTheirImages()
    {
        var model = new PluginGridModel();
        var block = new Block(1, 1, 4);
        var update = model.Update("acme/icons", block, _grid3, [new(LayoutRecordKind.Item, 0, 2, 0, "", "two.png")], 0);
        Assert.Equal(GridUpdate.Rebind, update);
        Assert.Equal(4, model.Cells.Count);
        Assert.Equal(new GridCell(2, "Title 2", "Sub 2", "two.png"), model.Cells[2]);
        Assert.Equal("", model.Cells[0].ImageRef);
        Assert.Equal(2, model.Geometry.Lines.Count);
    }

    [Fact]
    public void SameBlockWithANewSelectionOnlyRestyles()
    {
        var model = new PluginGridModel();
        var block = new Block(1, 1, 6);
        model.Update("p", block, _grid3, [], 0);
        var reads = block.Reads;
        Assert.Equal(GridUpdate.Selection, model.Update("p", block, _grid3, [], 4));
        Assert.Equal((0, 4), (model.PreviousSelection, model.Selection));
        Assert.Equal(GridUpdate.None, model.Update("p", block, _grid3, [], 4));
        Assert.Equal(reads, block.Reads);
    }

    [Fact]
    public void ANewBlockOrLayoutRebinds()
    {
        var model = new PluginGridModel();
        model.Update("p", new Block(1, 1, 6), _grid3, [], 0);
        Assert.Equal(GridUpdate.Rebind, model.Update("p", new Block(1, 2, 6), _grid3 with { Columns = 4 }, [], 0));
        Assert.Equal(GridUpdate.Rebind, model.Update("p", new Block(1, 2, 6), _grid3 with { FitFill = true }, [], 0));
        Assert.Equal(GridUpdate.Rebind, model.Update("q", new Block(1, 2, 6), _grid3 with { Columns = 4 }, [], 0));
        model.Reset();
        Assert.Equal(GridUpdate.Rebind, model.Update("q", new Block(1, 2, 6), _grid3 with { Columns = 4 }, [], 0));
    }

    [Fact]
    public void ARefreshedBlockOfTheSamePluginAndLayoutKeepsItsPlace()
    {
        var model = new PluginGridModel();
        model.Update("p", new Block(1, 1, 6), _grid3, [], 0);
        // A stale rerun of the same query, then the next query, both with the same layout.
        Assert.Equal(GridUpdate.Refresh, model.Update("p", new Block(1, 2, 8), _grid3, [], 4));
        Assert.Equal(8, model.Cells.Count);
        Assert.Equal(4, model.Selection);
        Assert.Equal(GridUpdate.Refresh, model.Update("p", new Block(2, 1, 3), _grid3, [], 0));
        Assert.Equal(3, model.Cells.Count);
    }

    private sealed class Opener
    {
        public Dictionary<string, ImageOpenResult> Answers { get; } = [];
        public List<string> Opened { get; } = [];
        public Queue<Action> Background { get; } = new();
        public Queue<Action> Ui { get; } = new();

        public GridImages Images() => new(
            (plugin, imageRef) =>
            {
                Opened.Add($"{plugin}|{imageRef}");
                return Answers.TryGetValue(imageRef, out var r) ? r : throw new FlashException(FlashErrorKind.NotFound, "x", "");
            },
            Background.Enqueue,
            work =>
            {
                Ui.Enqueue(work);
                return true;
            });

        public void Drain()
        {
            while (Background.Count > 0 || Ui.Count > 0)
            {
                while (Background.Count > 0)
                {
                    Background.Dequeue()();
                }
                while (Ui.Count > 0)
                {
                    Ui.Dequeue()();
                }
            }
        }
    }

    private static ImageOpenResult Ready(string path) => new(ImageOpenState.Ready, PluginImageType.Png, 10, path);

    private static readonly ImageOpenResult _loading = new(ImageOpenState.Loading, PluginImageType.None, 0, "");

    [Fact]
    public void AnUnknownImageIsOpenedOffTheUiThreadOnceAndReportedWhenResolved()
    {
        var opener = new Opener();
        opener.Answers["a.png"] = Ready("C:\\cache\\a.png");
        var images = opener.Images();
        images.Plugin = "acme/icons";
        var resolved = new List<string>();
        images.Resolved += resolved.Add;

        Assert.Equal(GridImageState.Loading, images.State("a.png", out _));
        Assert.Equal(GridImageState.Loading, images.State("a.png", out _));
        Assert.Empty(opener.Opened);
        opener.Drain();
        Assert.Equal(["acme/icons|a.png"], opener.Opened);
        Assert.Equal(["a.png"], resolved);
        Assert.Equal(GridImageState.Ready, images.State("a.png", out var path));
        Assert.Equal("C:\\cache\\a.png", path);
        Assert.Equal("C:\\cache\\a.png", images.KnownPath("a.png"));
        Assert.Equal("", images.KnownPath("unknown.png"));
    }

    [Fact]
    public void AnEmptyReferenceIsAPlaceholderWithoutAsking()
    {
        var opener = new Opener();
        var images = opener.Images();
        images.Plugin = "p";
        Assert.Equal(GridImageState.Placeholder, images.State("", out _));
        opener.Drain();
        Assert.Empty(opener.Opened);
    }

    [Fact]
    public void AFailedOpenIsAPlaceholder()
    {
        var opener = new Opener();
        var images = opener.Images();
        images.Plugin = "p";
        _ = images.State("missing.png", out _);
        opener.Drain();
        Assert.Equal(GridImageState.Placeholder, images.State("missing.png", out _));
    }

    [Fact]
    public void ALoadingImageIsOpenedAgainWhenTheCoreSaysItFinished()
    {
        var opener = new Opener();
        opener.Answers["r.png"] = _loading;
        var images = opener.Images();
        images.Plugin = "p";
        var resolved = new List<string>();
        images.Resolved += resolved.Add;
        _ = images.State("r.png", out _);
        opener.Drain();
        Assert.Equal(GridImageState.Loading, images.State("r.png", out _));

        opener.Answers["r.png"] = Ready("C:\\cache\\r.png");
        Assert.False(images.ImageReady("other", "r.png"));
        Assert.False(images.ImageReady("p", "never-asked.png"));
        Assert.True(images.ImageReady("p", "r.png"));
        opener.Drain();
        Assert.Equal(GridImageState.Ready, images.State("r.png", out _));
        Assert.Equal(["r.png", "r.png"], resolved);
        Assert.Equal(2, opener.Opened.Count);
    }

    [Fact]
    public void ResultsForAnEarlierPluginAreDropped()
    {
        var opener = new Opener();
        opener.Answers["a.png"] = Ready("C:\\a.png");
        var images = opener.Images();
        images.Plugin = "first";
        var resolved = new List<string>();
        images.Resolved += resolved.Add;
        _ = images.State("a.png", out _);
        images.Plugin = "second";
        opener.Drain();
        Assert.Empty(resolved);
        Assert.Equal(GridImageState.Loading, images.State("a.png", out _));
    }

    private static (SearchSession Session, FakeCore Core) PluginSession(BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records, int rows)
    {
        var core = new FakeCore { Layout = (info, records) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("acme/demo", "x");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, [.. Enumerable.Range(0, rows).Select(i => ($"r{i}", (ushort)0))]));
        return (session, core);
    }

    [Fact]
    public void GridSessionMovesInTwoDimensions()
    {
        var (session, _) = PluginSession(_grid3, [], 7);
        Assert.NotNull(session.Grid);
        session.MoveDown();
        Assert.Equal(3, session.Selection);
        Assert.True(session.MoveRight());
        Assert.Equal(4, session.Selection);
        session.MoveDown();
        Assert.Equal(6, session.Selection);
        session.MoveUp();
        Assert.Equal(3, session.Selection);
        Assert.True(session.MoveLeft());
        Assert.Equal(2, session.Selection);
    }

    [Theory]
    [InlineData(BlockLayoutKind.List)]
    [InlineData(BlockLayoutKind.Agenda)]
    public void ListAndAgendaSelectionStaysLinear(BlockLayoutKind kind)
    {
        var (session, _) = PluginSession(new BlockLayoutInfo(kind, 0, 0, 0, false), [new(LayoutRecordKind.Section, 0, 0, 4, "Day", "")], 7);
        Assert.Null(session.Grid);
        session.MoveDown();
        Assert.Equal(1, session.Selection);
        session.MoveDown();
        session.MoveUp();
        Assert.Equal(1, session.Selection);
        Assert.False(session.MoveRight());
        Assert.False(session.MoveLeft());
        Assert.Equal(1, session.Selection);
    }

    [Fact]
    public void EnterAndTheActionsActOnTheGridSelectedRow()
    {
        var (session, core) = PluginSession(_grid3, [], 7);
        session.MoveDown();
        _ = session.MoveRight();
        Assert.Equal(4, session.Selection);

        session.Activate(Pick.Primary);
        session.Activate(Pick.Alternate);
        Assert.Equal([4u, 4u], core.Activated.Select(a => a.Row));
        Assert.Equal([Pick.Primary, Pick.Alternate], core.Picks);

        _ = session.SelectedActions(fresh: true);
        Assert.Equal(4u, core.RowActionsAsked[^1].Row);
    }

    [Fact]
    public void LeavingThePluginScopeDropsTheGrid()
    {
        var (session, _) = PluginSession(_grid3, [], 7);
        Assert.True(session.Escape());
        Assert.True(session.Escape());
        Assert.Null(session.Grid);
    }
}
