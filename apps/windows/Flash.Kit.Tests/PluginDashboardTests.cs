using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// The dashboard and hero shapes without a window: which lines a dashboard draws, how the arrows move
/// from the hero into the cards and back, and how the session orders a list or agenda that has a hero.
/// </summary>
public sealed class PluginDashboardTests
{
    private static LayoutRecord Hero(uint row) => new(LayoutRecordKind.Hero, 0, row, 0, "", "");

    private static LayoutRecord Section(uint row, uint count, string title) =>
        new(LayoutRecordKind.Section, 0, row, count, title, "");

    private static LayoutRecord Metric(uint row, string value, uint tone = 0, uint count = 0) =>
        new(LayoutRecordKind.Metric, tone, row, count, value, "");

    private static LayoutRecord Spark(uint row, uint count, string text) =>
        new(LayoutRecordKind.Sparkline, 0, row, count, text, "");

    private static BlockLayoutInfo Dashboard(uint columns) => new(BlockLayoutKind.Dashboard, columns, 0, 0, false);

    [Theory]
    [InlineData(2u)]
    [InlineData(3u)]
    [InlineData(4u)]
    public void TheHeroIsOneFullWidthLineAboveTheCards(uint columns)
    {
        var cols = (int)columns;
        var grid = GridGeometry.Build(1 + (cols * 2), columns, [Hero(0)]);
        Assert.Equal(GridLine.HeroLine(0), grid.Lines[0]);
        Assert.Equal(GridLine.Cells(1, cols), grid.Lines[1]);
        Assert.Equal(GridLine.Cells(1 + cols, cols), grid.Lines[2]);
        Assert.Equal(3, grid.Lines.Count);
    }

    [Theory]
    [InlineData(2u)]
    [InlineData(3u)]
    [InlineData(4u)]
    public void UpFromTheFirstCardLineGoesToTheHeroAndDownComesBack(uint columns)
    {
        var cols = (int)columns;
        var grid = GridGeometry.Build(1 + (cols * 2), columns, [Hero(0)]);
        for (var c = 0; c < cols; c++)
        {
            Assert.Equal(0, grid.Move(1 + c, GridMove.Up));
        }
        Assert.Equal(1, grid.Move(0, GridMove.Down));
        Assert.Equal(0, grid.Move(0, GridMove.Up));
        Assert.Equal(1 + cols + 1, grid.Move(2, GridMove.Down));
    }

    [Theory]
    [InlineData(2u, 3, 3)]
    [InlineData(3u, 5, 5)]
    [InlineData(4u, 6, 6)]
    public void DownIntoAPartialLastLineLandsOnItsLastCard(uint columns, int rowsAfterHero, int lastRow)
    {
        // The hero plus one full line and a shorter last line.
        var grid = GridGeometry.Build(1 + rowsAfterHero, columns, [Hero(0)]);
        Assert.Equal(lastRow, grid.Move((int)columns, GridMove.Down));
        Assert.Equal(lastRow, grid.Move(lastRow, GridMove.Down));
    }

    [Fact]
    public void AHeroInTheMiddleIsLiftedOutAndShownOnce()
    {
        var grid = GridGeometry.Build(5, 2, [Hero(2)]);
        Assert.Equal([GridLine.HeroLine(0), GridLine.Cells(1, 2), GridLine.Cells(3, 2)], grid.Lines);
        Assert.Equal([2, 0, 1, 3, 4], Enumerable.Range(0, 5).Select(grid.RowAt));
        Assert.Equal(0, grid.LineOf(2));
        Assert.Equal((1, 1), (grid.LineOf(1), grid.ColumnOf(1)));
    }

    [Fact]
    public void LeftAndRightStepThroughTheShownOrder()
    {
        var grid = GridGeometry.Build(5, 2, [Hero(2)]);
        Assert.Equal(0, grid.Move(2, GridMove.Right));
        Assert.Equal(2, grid.Move(0, GridMove.Left));
        Assert.Equal(3, grid.Move(1, GridMove.Right));
        Assert.Equal(1, grid.Move(3, GridMove.Left));
        Assert.Equal(2, grid.Move(2, GridMove.Left));
        Assert.Equal(4, grid.Move(4, GridMove.Right));
        Assert.Equal(2, grid.Move(1, GridMove.Up));
    }

    [Fact]
    public void WithoutAHeroTheDashboardLinesAreTheGridLines()
    {
        var grid = GridGeometry.Build(7, 3, []);
        Assert.Equal([GridLine.Cells(0, 3), GridLine.Cells(3, 3), GridLine.Cells(6, 1)], grid.Lines);
        Assert.Equal(Enumerable.Range(0, 7), Enumerable.Range(0, 7).Select(grid.RowAt));
    }

    [Fact]
    public void AHeroOutsideTheBlockIsIgnored()
    {
        var grid = GridGeometry.Build(3, 3, [Hero(9)]);
        Assert.Equal([GridLine.Cells(0, 3)], grid.Lines);
        Assert.Equal(-1, PluginHero.RowOf([Hero(9)], 3));
    }

    [Fact]
    public void ASectionHoldingOnlyTheHeroDropsItsHeader()
    {
        var grid = GridGeometry.Build(4, 3, [Hero(0), Section(0, 1, "Now"), Section(1, 3, "History")]);
        Assert.Equal([GridLine.HeroLine(0), GridLine.Header("History"), GridLine.Cells(1, 3)], grid.Lines);
    }

    [Fact]
    public void TheHeroRowLeavesItsSectionButTheRestStays()
    {
        var grid = GridGeometry.Build(5, 2, [Hero(1), Section(0, 3, "Throughput"), Section(3, 2, "Latency")]);
        Assert.Equal(
            [GridLine.HeroLine(0), GridLine.Header("Throughput"), GridLine.Cells(1, 2), GridLine.Header("Latency"), GridLine.Cells(3, 2)],
            grid.Lines);
        Assert.Equal([1, 0, 2, 3, 4], Enumerable.Range(0, 5).Select(grid.RowAt));
        // Up from the first card under a header still reaches the hero.
        Assert.Equal(1, grid.Move(2, GridMove.Up));
    }

    [Fact]
    public void ProgressDecodesNoneZeroAndFull()
    {
        var metrics = PluginMetrics.From([Metric(0, "a", 0, 0), Metric(1, "b", 0, 1), Metric(2, "c", 0, 1001), Metric(3, "d", 0, 501)], 4);
        Assert.Null(metrics[0].ProgressPermille);
        Assert.Equal(0, metrics[1].ProgressPermille);
        Assert.Equal(1000, metrics[2].ProgressPermille);
        Assert.Equal(500, metrics[3].ProgressPermille);
        Assert.Equal("c", metrics[2].Value);
    }

    [Theory]
    [InlineData(0u, MetricTone.Neutral)]
    [InlineData(1u, MetricTone.Accent)]
    [InlineData(2u, MetricTone.Success)]
    [InlineData(3u, MetricTone.Warning)]
    [InlineData(4u, MetricTone.Danger)]
    [InlineData(5u, MetricTone.Purple)]
    [InlineData(6u, MetricTone.Orange)]
    [InlineData(7u, MetricTone.Neutral)]
    [InlineData(uint.MaxValue, MetricTone.Neutral)]
    public void ToneMapsTheCoreValueAndFallsBackToNeutral(uint flags, MetricTone tone) =>
        Assert.Equal(tone, PluginMetrics.From([Metric(0, "v", flags)], 1)[0].Tone);

    [Fact]
    public void SparklineDecodesOneAndThirtyTwoPoints()
    {
        var full = string.Join(',', Enumerable.Range(0, 32).Select(i => i * 30));
        var metrics = PluginMetrics.From([Metric(0, "a"), Spark(0, 1, "700"), Metric(1, "b"), Spark(1, 32, full)], 2);
        Assert.Equal([700], metrics[0].Sparkline);
        Assert.Equal(Enumerable.Range(0, 32).Select(i => i * 30), metrics[1].Sparkline);
    }

    [Theory]
    [InlineData(3u, "1,x,3")]
    [InlineData(3u, "1,2")]
    [InlineData(2u, "1,1001")]
    [InlineData(2u, "1,-2")]
    [InlineData(33u, "0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0")]
    [InlineData(0u, "")]
    public void AMalformedSparklineDrawsNoLine(uint count, string text) =>
        Assert.Empty(PluginMetrics.From([Metric(0, "a"), Spark(0, count, text)], 1)[0].Sparkline);

    [Fact]
    public void ASparklineWithoutAMetricIsDropped()
    {
        var metrics = PluginMetrics.From([Spark(0, 2, "1,2"), Metric(5, "out of block")], 2);
        Assert.Empty(metrics);
    }

    [Fact]
    public void SparklinePointsFillTheBoxBottomUp()
    {
        var line = SparklinePoints.Layout([1000, 500, 0], 100, 20);
        Assert.Equal<double>([0, 50, 100], line.Select(p => p.X));
        Assert.Equal<double>([0, 10, 20], line.Select(p => p.Y));
        // One point is a flat line across the box at its height.
        var flat = SparklinePoints.Layout([250], 100, 20);
        Assert.Equal<double>([0, 100], flat.Select(p => p.X));
        Assert.Equal<double>([15, 15], flat.Select(p => p.Y));
        Assert.Empty(SparklinePoints.Layout([], 100, 20));
        Assert.Empty(SparklinePoints.Layout([1, 2], 0, 20));
    }

    [Fact]
    public void AutomationNamesReadLabelThenValue()
    {
        var metric = PluginMetrics.From([Metric(0, "412.6 Mbps")], 1)[0];
        Assert.Equal("Download, 412.6 Mbps", PluginMetrics.AutomationName("Download", metric));
        Assert.Equal("Download", PluginMetrics.AutomationName("Download", null));
    }

    private sealed class Block(ulong queryNo, ulong blockNo, int count) : IRowBlock
    {
        public ulong QueryNo => queryNo;
        public ulong BlockNo => blockNo;
        public int Count => count;
        public ResultRecord Record(int index) => new(0, 1, 0, 1, $"Title {index}", $"Sub {index}", "", "", []);
        public void Dispose() { }
    }

    [Fact]
    public void ALiveRefreshWithTheSameShapeUpdatesValuesInPlace()
    {
        var model = new PluginGridModel();
        Assert.Equal(GridUpdate.Rebind, model.Update("speed", new Block(1, 1, 4), Dashboard(3), [Hero(0), Metric(0, "10 Mbps", 1, 101)], 2));
        var update = model.Update("speed", new Block(2, 1, 4), Dashboard(3), [Hero(0), Metric(0, "20 Mbps", 1, 201)], 2, live: true);
        Assert.Equal(GridUpdate.Values, update);
        Assert.Equal("20 Mbps", model.Metrics[0].Value);
        Assert.Equal(200, model.Metrics[0].ProgressPermille);
        Assert.Equal(2, model.Selection);
        Assert.Equal(0, model.HeroRow);
    }

    [Fact]
    public void ANewQueryOfTheSameShapeBindsAgainSoItsSelectionIsBroughtIntoView()
    {
        var model = new PluginGridModel();
        model.Update("p", new Block(1, 1, 6), Dashboard(3), [], 0);
        Assert.Equal(GridUpdate.Selection, model.Update("p", new Block(1, 1, 6), Dashboard(3), [], 5));
        // The next query has the same shape, and its selection starts over at the top.
        Assert.Equal(GridUpdate.Refresh, model.Update("p", new Block(2, 1, 6), Dashboard(3), [], 0));
        Assert.Empty(model.PreviousMetrics);
    }

    [Fact]
    public void ARefreshThatChangesTheShapeBindsAgainWhereScrolled()
    {
        var model = new PluginGridModel();
        model.Update("speed", new Block(1, 1, 4), Dashboard(3), [Hero(0)], 0);
        Assert.Equal(GridUpdate.Refresh, model.Update("speed", new Block(2, 1, 6), Dashboard(3), [Hero(0)], 0));
        Assert.Equal(GridUpdate.Refresh, model.Update("speed", new Block(3, 1, 6), Dashboard(3), [Hero(1)], 0));
        Assert.Equal(GridUpdate.Rebind, model.Update("speed", new Block(4, 1, 6), Dashboard(2), [Hero(1)], 0));
    }

    [Fact]
    public void TheSameBlockWithNewSelectionOnlyRestylesTheDashboard()
    {
        var model = new PluginGridModel();
        var block = new Block(1, 1, 4);
        model.Update("speed", block, Dashboard(3), [Hero(0)], 0);
        Assert.Equal(GridUpdate.Selection, model.Update("speed", block, Dashboard(3), [Hero(0)], 1));
        Assert.Equal((0, 1), (model.PreviousSelection, model.Selection));
    }

    private static SearchSession PluginSession(BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records, int rows)
    {
        var core = new FakeCore { Layout = (info, records) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("acme/demo", "x");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, [.. Enumerable.Range(0, rows).Select(i => ($"r{i}", (ushort)0))]));
        return session;
    }

    [Fact]
    public void ADashboardSessionStartsOnTheHeroAndMovesInTwoDimensions()
    {
        var session = PluginSession(Dashboard(2), [Hero(2)], 5);
        Assert.NotNull(session.Grid);
        Assert.Equal(2, session.Selection);
        Assert.Equal(2, session.PluginHeroRow);
        session.MoveDown();
        Assert.Equal(0, session.Selection);
        Assert.True(session.MoveRight());
        Assert.Equal(1, session.Selection);
        session.MoveDown();
        Assert.Equal(4, session.Selection);
        session.MoveUp();
        session.MoveUp();
        Assert.Equal(2, session.Selection);
    }

    [Theory]
    [InlineData(BlockLayoutKind.List)]
    [InlineData(BlockLayoutKind.Agenda)]
    public void AListOrAgendaWithAHeroStartsThereAndGoesDownInRowOrder(BlockLayoutKind kind)
    {
        var session = PluginSession(new BlockLayoutInfo(kind, 0, 0, 0, false), [Hero(2)], 5);
        Assert.Null(session.Grid);
        Assert.Equal(2, session.Selection);
        var seen = new List<int> { session.Selection };
        for (var i = 0; i < 5; i++)
        {
            session.MoveDown();
            seen.Add(session.Selection);
        }
        Assert.Equal([2, 0, 1, 3, 4, 4], seen);
        session.Select(0);
        session.MoveUp();
        Assert.Equal(2, session.Selection);
        session.MoveUp();
        Assert.Equal(2, session.Selection);
        Assert.False(session.MoveRight());
        Assert.False(session.MoveLeft());
    }

    [Fact]
    public void AListWithAHeroDoesNotRepeatItsRowBelow()
    {
        var session = PluginSession(new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false), [Hero(1)], 4);
        Assert.Equal([0, 2, 3], session.PluginItems.Select(i => i.Row));
        Assert.All(session.PluginItems, i => Assert.False(i.IsHeader));
    }

    [Fact]
    public void AListWithAHeroAndSectionsKeepsItsHeadersButNotTheHeroRow()
    {
        var session = PluginSession(
            new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false),
            [Hero(0), Section(0, 1, "Now"), Section(1, 2, "Earlier")],
            3);
        Assert.Equal(
            [new PluginListItem(true, -1, 1, "Earlier"), new PluginListItem(false, 1, -1, ""), new PluginListItem(false, 2, -1, "")],
            session.PluginItems);
    }

    [Theory]
    [InlineData(BlockLayoutKind.List)]
    [InlineData(BlockLayoutKind.Agenda)]
    public void AListOrAgendaWithoutAHeroIsUnchanged(BlockLayoutKind kind)
    {
        var session = PluginSession(new BlockLayoutInfo(kind, 0, 0, 0, false), [], 4);
        Assert.Equal(-1, session.PluginHeroRow);
        Assert.Equal(0, session.Selection);
        Assert.Empty(session.PluginItems);
        session.MoveDown();
        session.MoveDown();
        Assert.Equal(2, session.Selection);
        session.MoveUp();
        Assert.Equal(1, session.Selection);
    }

    [Fact]
    public void AStaleRerunKeepsTheSelectionOffTheHero()
    {
        var core = new FakeCore { Layout = (Dashboard(3), [Hero(0)]) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("acme/demo", "x");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, [.. Enumerable.Range(0, 4).Select(i => ($"r{i}", (ushort)0))]));
        session.MoveDown();
        Assert.Equal(1, session.Selection);
        session.OnResults(new FakeBlock(core.LastQueryNo, 2, [.. Enumerable.Range(0, 4).Select(i => ($"r{i}", (ushort)0))]));
        Assert.Equal(1, session.Selection);
    }

    [Fact]
    public void OnlyARerunOfTheQueryShownIsALiveRefresh()
    {
        var core = new FakeCore { Layout = (Dashboard(3), [Hero(0)]) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("acme/demo", "x");
        session.OnResults(Rows(core.LastQueryNo, 4));
        Assert.False(session.LiveRefresh);
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, 4));
        Assert.True(session.LiveRefresh);
        session.TextChanged("y");
        session.OnResults(Rows(core.LastQueryNo, 4));
        Assert.False(session.LiveRefresh);
    }

    private static FakeBlock Rows(ulong queryNo, int count) =>
        new(queryNo, 1, [.. Enumerable.Range(0, count).Select(i => ($"r{i}", (ushort)0))]);

    [Fact]
    public void ThePanelGivesTheHeroTheRoomOfItsRows()
    {
        Assert.Equal(PluginHero.RowSlots + 2, PluginHero.PanelRows(3, hasHero: true));
        Assert.Equal(PluginHero.RowSlots + PluginHero.ListRowsBelow, PluginHero.PanelRows(50, hasHero: true));
        Assert.Equal(3, PluginHero.PanelRows(3, hasHero: false));
        Assert.Equal((int)Flash.Design.FlashTokens.Launcher.MaxVisibleRows, PluginHero.RowSlots + PluginHero.ListRowsBelow);
    }
}
