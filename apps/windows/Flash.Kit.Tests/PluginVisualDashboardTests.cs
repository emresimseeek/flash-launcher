using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using P = Flash.Design.FlashTokens.Color.AccentPalette;

namespace Flash.Kit.Tests;

/// <summary>
/// A dashboard laid out by its visual primitives, without a window: the order of its lines, the bands a
/// plugin places, where the arrows go, the row a block starts on, and the countdown, colours and readouts
/// the views draw from.
/// </summary>
public sealed class PluginVisualDashboardTests
{
    private static LayoutRecord Hero(uint row) => new(LayoutRecordKind.Hero, 0, row, 0, "", "");

    private static LayoutRecord Section(uint row, uint count, string title) =>
        new(LayoutRecordKind.Section, 0, row, count, title, "");

    private static LayoutRecord Metric(uint row, string value = "1") => new(LayoutRecordKind.Metric, 0, row, 0, value, "");

    private static LayoutRecord Gauge(uint row, uint permille = 500) =>
        new(LayoutRecordKind.Gauge, 1, row, permille, "50", "Load");

    private static LayoutRecord Compass(uint row) => new(LayoutRecordKind.Compass, 0, row, 270, "W", "12 km/h");

    private static LayoutRecord Range(uint row) => new(LayoutRecordKind.RangeBar, 0, row, (200u << 16) | 700u, "8°", "21°");

    private static LayoutRecord Countdown(uint row, long target, uint total) =>
        new(LayoutRecordKind.Countdown, 2, row, total, target.ToString(System.Globalization.CultureInfo.InvariantCulture), "Tea");

    private static LayoutRecord Place(uint row, uint x, uint y, uint w = 1, uint h = 1) =>
        new(LayoutRecordKind.Placement, (x << 8) | y, row, (w << 8) | h, "", "");

    private static LayoutRecord Progress(uint permille) => new(LayoutRecordKind.Progress, 1, 0, permille, "Phase", "");

    private static LayoutRecord Backdrop(uint token) => new(LayoutRecordKind.Backdrop, token, 0, 0, "rain", "");

    private static BlockLayoutInfo Dashboard(uint columns) => new(BlockLayoutKind.Dashboard, columns, 0, 0, false);

    private static FakeBlock Rows(ulong queryNo, int count) =>
        new(queryNo, 1, [.. Enumerable.Range(0, count).Select(i => ($"r{i}", (ushort)0))]);

    private static int[] Shown(GridGeometry grid) => [.. Enumerable.Range(0, grid.RowCount).Select(grid.RowAt)];

    private static GridLine Line(GridLineKind kind, int first, int count) => GridLine.Of(kind, first, count);

    [Fact]
    public void RowsFollowTheMacOrderAndSectionsAreNotDrawn()
    {
        // Row 0: secondary; 1: KPI; 2: range; 3: standalone gauge; 4: hero; 5 and 6: placed in two bands
        // (6 above 5); 7: KPI.
        var grid = GridGeometry.ForLayout(8, Dashboard(3),
        [
            Section(0, 8, "All"), Hero(4), Metric(1), Range(2), Gauge(3), Gauge(5), Place(5, 0, 2), Compass(6),
            Place(6, 0, 1), Metric(7),
        ]);
        Assert.True(grid.IsVisualDashboard);
        Assert.Equal([4, 6, 5, 3, 1, 7, 2, 0], Shown(grid));
        Assert.Equal(
            [
                GridLine.HeroLine(0), Line(GridLineKind.Band, 1, 1), Line(GridLineKind.Band, 2, 1),
                Line(GridLineKind.Visual, 3, 1), GridLine.Cells(4, 2), Line(GridLineKind.Range, 6, 1),
                Line(GridLineKind.Secondary, 7, 1),
            ],
            grid.Lines);
    }

    [Fact]
    public void ARangeRowStaysARangeEvenWithAVisualAndAPlacementWinsOverBoth()
    {
        var grid = GridGeometry.ForLayout(3, Dashboard(3), [Range(0), Gauge(0), Range(1), Place(1, 0, 0), Gauge(2)]);
        Assert.Equal([1, 2, 0], Shown(grid));
        Assert.Equal([GridLineKind.Band, GridLineKind.Visual, GridLineKind.Range], grid.Lines.Select(l => l.Kind));
    }

    [Fact]
    public void TheProgressBarIsDrawnOnTopAndNeverSelected()
    {
        var grid = GridGeometry.ForLayout(3, Dashboard(3), [Progress(400), Hero(1), Metric(0), Metric(2)]);
        Assert.Equal(Line(GridLineKind.Progress, 0, 0), grid.Lines[0]);
        Assert.Equal(GridLine.HeroLine(0), grid.Lines[1]);
        Assert.Equal(1, grid.Move(1, GridMove.Up));
        Assert.Equal(0, grid.Move(1, GridMove.Down));
        Assert.Equal(1, grid.Move(0, GridMove.Up));
    }

    [Fact]
    public void ABandOfCompactMetricsIsOneTelemetryStrip()
    {
        var grid = GridGeometry.ForLayout(4, Dashboard(4),
            [Metric(0), Place(0, 0, 0), Metric(1), Place(1, 1, 0), Metric(2), Place(2, 2, 0), Gauge(3), Place(3, 0, 1)]);
        Assert.Equal([Line(GridLineKind.Telemetry, 0, 3), Line(GridLineKind.Band, 3, 1)], grid.Lines);
        // Down from the strip's middle cell lands on the gauge, the nearest card starting before its column.
        Assert.Equal(3, grid.Move(1, GridMove.Down));
        Assert.Equal(0, grid.Move(3, GridMove.Up));
    }

    [Fact]
    public void ABandWithOneMetricOrAVisualIsAPlacedBand()
    {
        var single = GridGeometry.ForLayout(1, Dashboard(3), [Metric(0), Place(0, 0, 0)]);
        Assert.Equal(GridLineKind.Band, single.Lines[0].Kind);
        var mixed = GridGeometry.ForLayout(2, Dashboard(3), [Metric(0), Place(0, 0, 0), Gauge(1), Place(1, 1, 0)]);
        Assert.Equal([Line(GridLineKind.Band, 0, 2)], mixed.Lines);
    }

    [Fact]
    public void PlacementsKeepTheirColumnsAndSpansInsideTheGrid()
    {
        var grid = GridGeometry.ForLayout(3, Dashboard(4),
            [Gauge(0), Place(0, 0, 0, w: 2, h: 3), Gauge(1), Place(1, 2, 0), Gauge(2), Place(2, 3, 0, w: 5)]);
        Assert.Equal(
            [new GridSpan(0, 2, 3), new GridSpan(2, 1, 1), new GridSpan(3, 1, 1)],
            Enumerable.Range(0, 3).Select(grid.SpanAt));
    }

    [Fact]
    public void PackingClampsOverlapsWidthsHeightsAndWrapsOverflow()
    {
        var packed = DashboardVisuals.PackBand(
            [new PluginPlacement(0, 0, 3, 0), new PluginPlacement(1, 0, 2, 20), new PluginPlacement(5, 0, 1, 1)],
            4);
        Assert.Equal(
            new (int, GridSpan)[] { (0, new GridSpan(0, 3, 1)), (0, new GridSpan(3, 1, DashboardVisuals.MaxRowUnits)), (1, new GridSpan(0, 1, 1)) },
            packed);
    }

    [Fact]
    public void AnOverflowingBandWrapsToASecondLine()
    {
        var grid = GridGeometry.ForLayout(2, Dashboard(2), [Gauge(0), Place(0, 0, 0, w: 2), Gauge(1), Place(1, 1, 0)]);
        Assert.Equal([Line(GridLineKind.Band, 0, 1), Line(GridLineKind.Band, 1, 1)], grid.Lines);
    }

    [Fact]
    public void StripCellsShareTheColumns()
    {
        Assert.Equal([new GridSpan(0, 2, 1), new GridSpan(2, 2, 1)], DashboardVisuals.StripSpans(2, 4));
        Assert.Equal([new GridSpan(0, 1, 1), new GridSpan(0, 1, 1), new GridSpan(1, 1, 1)], DashboardVisuals.StripSpans(3, 2));
    }

    [Fact]
    public void UpAndDownLandOnTheCardCoveringTheColumn()
    {
        // A wide gauge over two small ones, then a row of three KPIs.
        var grid = GridGeometry.ForLayout(6, Dashboard(3),
        [
            Gauge(0), Place(0, 0, 0, w: 2), Gauge(1), Place(1, 2, 0), Metric(2), Metric(3), Metric(4), Gauge(5),
            Place(5, 1, 1, w: 2),
        ]);
        Assert.Equal([0, 1, 5, 2, 3, 4], Shown(grid));
        Assert.Equal(5, grid.Move(1, GridMove.Down));
        // Nothing in the second band covers or starts before the first column, so Down takes its first card.
        Assert.Equal(5, grid.Move(0, GridMove.Down));
        Assert.Equal(3, grid.Move(5, GridMove.Down));
        Assert.Equal(0, grid.Move(5, GridMove.Up));
        Assert.Equal(5, grid.Move(4, GridMove.Up));
        Assert.Equal(1, grid.Move(0, GridMove.Right));
    }

    [Fact]
    public void ABlockStartsOnItsFirstGaugeElseOnTheFirstRowShown()
    {
        Assert.Equal(3, GridGeometry.ForLayout(4, Dashboard(3), [Hero(0), Compass(1), Gauge(3), Gauge(2), Place(3, 0, 0)]).StartRow);
        Assert.Equal(2, GridGeometry.ForLayout(4, Dashboard(3), [Hero(2), Compass(1)]).StartRow);
        Assert.Equal(1, GridGeometry.ForLayout(4, Dashboard(3), [Compass(1)]).StartRow);
        Assert.Equal(-1, GridGeometry.ForLayout(4, Dashboard(3), [Hero(2), Metric(1)]).StartRow);
    }

    [Fact]
    public void AHeroWithAGaugeIsWhereABlockStarts()
    {
        var grid = GridGeometry.ForLayout(3, Dashboard(3), [Hero(1), Gauge(1), Gauge(2), Metric(0)]);
        Assert.Equal([1, 2, 0], Shown(grid));
        Assert.Equal(1, grid.StartRow);
    }

    [Fact]
    public void UpFromAHeroUnderTheProgressBarStaysOnTheHero()
    {
        var grid = GridGeometry.ForLayout(3, Dashboard(3), [Progress(400), Hero(0), Gauge(0), Metric(1), Metric(2)]);
        Assert.Equal(GridLineKind.Progress, grid.Lines[0].Kind);
        Assert.True(grid.Lines[1].IsHero);
        Assert.Equal(0, grid.Move(0, GridMove.Up));
        Assert.Equal(1, grid.Move(0, GridMove.Down));
        Assert.Equal(0, grid.Move(2, GridMove.Up));
    }

    [Fact]
    public void UpAndDownCrossAStripWithMoreCellsThanColumns()
    {
        // Five compact metrics share two columns (the first three start in the left one), over two gauges.
        var grid = GridGeometry.ForLayout(7, Dashboard(2),
        [
            Metric(0), Place(0, 0, 0), Metric(1), Place(1, 1, 0), Metric(2), Place(2, 2, 0), Metric(3), Place(3, 3, 0),
            Metric(4), Place(4, 4, 0), Gauge(5), Place(5, 0, 1), Gauge(6), Place(6, 1, 1),
        ]);
        Assert.Equal([Line(GridLineKind.Telemetry, 0, 5), Line(GridLineKind.Band, 5, 2)], grid.Lines);
        Assert.Equal([0, 0, 0, 1, 1], Enumerable.Range(0, 5).Select(p => grid.SpanAt(p).Column));
        Assert.Equal(5, grid.Move(1, GridMove.Down));
        Assert.Equal(6, grid.Move(3, GridMove.Down));
        Assert.Equal(6, grid.Move(4, GridMove.Down));
        // Up lands on the first strip cell over the column.
        Assert.Equal(0, grid.Move(5, GridMove.Up));
        Assert.Equal(3, grid.Move(6, GridMove.Up));
        Assert.Equal(4, grid.Move(3, GridMove.Right));
    }

    [Fact]
    public void ADashboardWithoutVisualsAndAnyGridKeepTheSectionLayout()
    {
        IReadOnlyList<LayoutRecord> plain = [Hero(1), Section(0, 4, "A"), Metric(2)];
        var dashboard = GridGeometry.ForLayout(4, Dashboard(3), plain);
        Assert.False(dashboard.IsVisualDashboard);
        Assert.True(dashboard.HasSameShape(GridGeometry.Build(4, 3, plain)));
        IReadOnlyList<LayoutRecord> visual = [Gauge(0), Section(0, 4, "A")];
        var grid = GridGeometry.ForLayout(4, new BlockLayoutInfo(BlockLayoutKind.Grid, 3, 1, 1, false), visual);
        Assert.False(grid.IsVisualDashboard);
        Assert.True(grid.HasSameShape(GridGeometry.Build(4, 3, visual)));
    }

    [Fact]
    public void ABackdropAloneOrAVisualOutsideTheBlockDecides()
    {
        Assert.True(GridGeometry.ForLayout(2, Dashboard(3), [Backdrop(4)]).IsVisualDashboard);
        Assert.False(GridGeometry.ForLayout(2, Dashboard(3), [Gauge(5)]).IsVisualDashboard);
    }

    [Theory]
    [InlineData(0u, 3)]
    [InlineData(1u, 3)]
    [InlineData(2u, 2)]
    [InlineData(6u, 6)]
    [InlineData(7u, 3)]
    public void ColumnsOutsideTwoToSixFallBackToThree(uint raw, int columns)
    {
        Assert.Equal(columns, DashboardVisuals.Columns(raw));
        Assert.Equal(columns, GridGeometry.ForLayout(1, Dashboard(raw), [Gauge(0)]).Columns);
    }

    [Fact]
    public void NewValuesKeepTheShapeAndAMovedCardDoesNot()
    {
        var before = GridGeometry.ForLayout(2, Dashboard(3), [Gauge(0, 100), Place(0, 0, 0), Metric(1, "a")]);
        Assert.True(before.HasSameShape(GridGeometry.ForLayout(2, Dashboard(3), [Gauge(0, 900), Place(0, 0, 0), Metric(1, "b")])));
        Assert.False(before.HasSameShape(GridGeometry.ForLayout(2, Dashboard(3), [Gauge(0, 100), Place(0, 1, 0), Metric(1, "a")])));
        Assert.False(before.HasSameShape(GridGeometry.ForLayout(2, Dashboard(3), [Gauge(0, 100), Place(0, 0, 0)])));
    }

    [Fact]
    public void TheModelLaysOutWhatTheSessionNavigates()
    {
        IReadOnlyList<LayoutRecord> records = [Hero(0), Gauge(2), Place(2, 1, 0), Metric(1), Countdown(3, 0, 0)];
        var model = new PluginGridModel();
        model.Update("acme/demo", Rows(1, 4), Dashboard(3), records, 0);
        Assert.True(model.Geometry.HasSameShape(GridGeometry.ForLayout(4, Dashboard(3), records)));
        Assert.True(model.RichUi.Visuals.CountdownsByRow.ContainsKey(3));
    }

    [Fact]
    public void ASessionStartsOnTheGaugeAndWalksTheDrawnOrder()
    {
        var core = new FakeCore { Layout = (Dashboard(3), [Hero(0), Metric(1), Gauge(3), Place(3, 0, 0), Range(2)]) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("acme/demo", "x");
        session.OnResults(Rows(core.LastQueryNo, 4));
        Assert.Equal(3, session.Selection);
        Assert.True(session.Grid!.IsVisualDashboard);
        session.MoveDown();
        Assert.Equal(1, session.Selection);
        session.MoveDown();
        Assert.Equal(2, session.Selection);
        session.MoveUp();
        session.MoveUp();
        session.MoveUp();
        Assert.Equal(0, session.Selection);
        // A live refresh keeps the row the user moved to.
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, 4));
        Assert.Equal(0, session.Selection);
    }

    [Fact]
    public void ACountdownTicksFromTheHostClock()
    {
        var countdown = new PluginCountdown(TargetEpochMs: 100_000, TotalSecs: 100, "Tea", 2);
        Assert.Equal(new CountdownTick("01:15", false, 0.25), countdown.Tick(25_000));
        Assert.Equal(new CountdownTick("00:01", false, 0.9995), countdown.Tick(99_950));
        Assert.Equal(new CountdownTick("00:00", true, 1.0), countdown.Tick(200_000));
        Assert.Equal(new CountdownTick("1:00:00", false, null), new PluginCountdown(3_600_000, 0, "", 0).Tick(0));
        // A clock before the start still reads no time gone.
        Assert.Equal(0.0, new PluginCountdown(100_000, 10, "", 0).Tick(0).ElapsedRatio);
    }

    [Fact]
    public void ExtremeCountdownTargetsNeitherWrapNorDisagree()
    {
        const long Now = 1_700_000_000_000L;
        var past = new PluginCountdown(long.MinValue, 60, "", 0).Tick(Now);
        Assert.Equal(new CountdownTick("00:00", true, 1.0), past);
        var far = new PluginCountdown(long.MaxValue, 0, "", 0).Tick(Now);
        Assert.False(far.Finished);
        Assert.DoesNotContain("-", far.Remaining, StringComparison.Ordinal);
        Assert.Null(far.ElapsedRatio);
        Assert.Equal(long.MaxValue - 999L, new PluginCountdown(long.MaxValue, 0, "", 0).RemainingMs(long.MinValue));
        // A target already passed, with a total, reads done and fully gone.
        Assert.Equal(new CountdownTick("00:00", true, 1.0), new PluginCountdown(Now - 5_000, 30, "", 0).Tick(Now));
        // No total draws no bar, whatever the time left.
        Assert.Null(new PluginCountdown(Now + 5_000, 0, "", 0).Tick(Now).ElapsedRatio);
        Assert.Equal(0, new PluginCountdown(Now, 0, "", 0).RemainingMs(Now));
    }

    [Fact]
    public void DecodedCountdownTargetsAreHeldToCalendarDates()
    {
        var visuals = PluginVisualsState.From(
            [Countdown(0, long.MinValue, 10), Countdown(1, long.MaxValue, 10), Countdown(2, 1_700_000_000_000L, 10)]);
        Assert.Equal(0, visuals.CountdownsByRow[0].TargetEpochMs);
        Assert.Equal(PluginCountdown.MaxTargetEpochMs, visuals.CountdownsByRow[1].TargetEpochMs);
        Assert.Equal(1_700_000_000_000L, visuals.CountdownsByRow[2].TargetEpochMs);
        Assert.Equal(DateTimeOffset.MaxValue.ToUnixTimeMilliseconds(), PluginCountdown.MaxTargetEpochMs);
    }

    [Theory]
    [InlineData(4_001, 1)]
    [InlineData(4_000, 1_000)]
    [InlineData(4_500, 500)]
    [InlineData(1, 1)]
    [InlineData(0, 0)]
    public void TheClockWakesWhenTheSecondsChange(long remaining, long delay) =>
        Assert.Equal(delay, CountdownClock.NextChangeMs(remaining));

    [Fact]
    public void TheClockRunsOnlyWhileACountdownShownStillCounts()
    {
        const long Now = 1_000_000L;
        Assert.Null(CountdownClock.NextDelayMs([], Now));
        var done = new PluginCountdown(Now - 1, 10, "", 0);
        Assert.Null(CountdownClock.NextDelayMs([done], Now));
        var slow = new PluginCountdown(Now + 2_700, 10, "", 0);
        var soon = new PluginCountdown(Now + 5_200, 10, "", 0);
        // The soonest change wins: 5.2 s left changes at 5 s, in 200 ms.
        Assert.Equal(200, CountdownClock.NextDelayMs([done, slow, soon], Now));
        Assert.Equal(700, CountdownClock.NextDelayMs([slow], Now));
        // After that tick the text reads one second less.
        Assert.Equal("00:02", slow.Tick(Now + 700).Remaining);
        Assert.Equal("00:03", slow.Tick(Now + 699).Remaining);
    }

    [Fact]
    public void APreviewRebindWithTheSameSourceKeepsItsImage()
    {
        var preview = new PreviewSource();
        var first = preview.Bind("  <svg viewBox='0 0 1 1'/>  ");
        Assert.Equal(new PreviewBind(PreviewSourceKind.Markup, "<svg viewBox='0 0 1 1'/>", true, 1), first);
        // A live update or a theme change binds the same markup again: nothing reloads, the load stays current.
        var again = preview.Bind("<svg viewBox='0 0 1 1'/>");
        Assert.False(again.Reload);
        Assert.True(preview.IsCurrent(first.Generation));
        var other = preview.Bind("<SVG viewBox='0 0 2 2'/>");
        Assert.True(other.Reload);
        Assert.False(preview.IsCurrent(first.Generation));
        Assert.Equal(PreviewSourceKind.Reference, preview.Bind("https://example.com/a.png").Kind);
        Assert.Equal(PreviewSourceKind.None, preview.Bind(" ").Kind);
        // A card that leaves its row drops a decode still running and loads again on its next bind.
        var bound = preview.Bind("<svg/>");
        preview.Unbind();
        Assert.False(preview.IsCurrent(bound.Generation));
        Assert.True(preview.Bind("<svg/>").Reload);
    }

    [Fact]
    public void ScreenReaderNamesAndLettersArePlainText()
    {
        Assert.Equal("Image preview", VisualReadout.ImageName(""));
        Assert.Equal("Logo", VisualReadout.ImageName("Logo"));
        Assert.Equal("8° to 21°", VisualReadout.RangeName("8°", "21°"));
        Assert.Equal("40%", VisualReadout.ProgressName(new PluginProgress(400, "", 0)));
        Assert.Equal("Phase", VisualReadout.ProgressName(new PluginProgress(400, "Phase", 0)));
        Assert.Equal(["N", "E", "S", "W"], VisualReadout.CompassLetters);
    }

    [Fact]
    public void RampsRunThroughTheirTokenStopsInThePanelsTheme()
    {
        Assert.Equal(P.Blue.FillPressed.Dark, VisualPalette.Ramp(1, 0, dark: true));
        Assert.Equal(P.Blue.Fill.Light, VisualPalette.Ramp(1, 0.5, dark: false));
        Assert.Equal(P.Green.Fill.Dark, VisualPalette.Ramp(1, 1, dark: true));
        Assert.Equal(P.Pink.Fill.Light, VisualPalette.Ramp(5, 2, dark: false));
        Assert.Equal(P.Yellow.Fill.Dark, VisualPalette.Ramp(6, 0.5, dark: true));
        Assert.Equal(P.Orange.Fill.Dark, VisualPalette.Ramp(3, 1, dark: true));
        Assert.Equal(P.Green.Fill.Dark, VisualPalette.Spectrum(-1, dark: true));
        Assert.Equal(P.Red.Fill.Light, VisualPalette.Spectrum(0.75, dark: false));
        Assert.Equal(P.Purple.Fill.Dark, VisualPalette.Spectrum(1, dark: true));
    }

    [Fact]
    public void LerpMixesEachChannel()
    {
        Assert.Equal(0x804020u, VisualPalette.Lerp(0x000000, 0xFF8040, 0.5));
        Assert.Equal(0xFF8040u, VisualPalette.Lerp(0x000000, 0xFF8040, 3));
    }

    [Fact]
    public void BackdropTokensMapToAccentTokens()
    {
        Assert.Equal(P.Blue.Fill.Dark, VisualPalette.Backdrop(1, dark: true));
        Assert.Equal(P.Blue.FillPressed.Light, VisualPalette.Backdrop(4, dark: false));
        Assert.Equal(Flash.Design.FlashTokens.Color.Accent.Fill.Dark, VisualPalette.Backdrop(8, dark: true));
        Assert.Null(VisualPalette.Backdrop(0, dark: true));
        Assert.Null(VisualPalette.Backdrop(9, dark: true));
    }

    [Fact]
    public void PillsTakeTheRowBadgeTones()
    {
        Assert.Equal((Flash.Design.FlashTokens.Color.Badge.SuccessBg, Flash.Design.FlashTokens.Color.Badge.SuccessFg), VisualPalette.Badge(2));
        Assert.Equal((Flash.Design.FlashTokens.Color.Badge.NeutralBg, Flash.Design.FlashTokens.Color.Badge.NeutralFg), VisualPalette.Badge(42));
    }

    [Theory]
    [InlineData("#1E3A8A", 0x1E3A8Au)]
    [InlineData("ffffff", 0xFFFFFFu)]
    [InlineData("#12345", null)]
    [InlineData("#GGGGGG", null)]
    public void ContrastColoursAreSixHexDigits(string hex, uint? rgb) => Assert.Equal(rgb, VisualPalette.ParseHex(hex));

    [Fact]
    public void ReadoutsSplitAsTheMacAppSplitsThem()
    {
        Assert.Equal(("3", "Moderate"), VisualReadout.Arc("UV 3 · Moderate"));
        Assert.Equal(("UV 6", ""), VisualReadout.Arc("UV 6"));
        Assert.Equal(("12", "km/h · W"), VisualReadout.Compass("W", "12 km/h"));
        Assert.Equal(("NW", ""), VisualReadout.Compass("NW", ""));
        Assert.Equal(("12", "W"), VisualReadout.Compass("W", "12"));
        Assert.Equal("W 270 degrees 12 km/h", VisualReadout.CompassName(new PluginCompass(270, "W", "12 km/h", 0)));
        Assert.Equal("AAA", VisualReadout.Grade(new PluginContrast("#000000", "#FFFFFF", "Aa", 2100, 7)));
        Assert.Equal("AA Large", VisualReadout.Grade(new PluginContrast("#000000", "#FFFFFF", "Aa", 300, 2)));
        Assert.Equal("Fail", VisualReadout.Grade(new PluginContrast("#000000", "#FFFFFF", "Aa", 100, 0)));
    }

    [Fact]
    public void GaugeAndArcAnglesFollowTheirValues()
    {
        Assert.Equal(0, VisualGeometry.GaugeLit(0));
        Assert.Equal(24, VisualGeometry.GaugeLit(500));
        Assert.Equal(VisualGeometry.GaugeSegments, VisualGeometry.GaugeLit(1000));
        Assert.Equal(VisualGeometry.GaugeStartDegrees + VisualGeometry.GaugeSweepDegrees, VisualGeometry.GaugeSegmentStart(VisualGeometry.GaugeSegments));
        Assert.Equal(VisualGeometry.GaugeStartDegrees + 120, VisualGeometry.GaugeNeedle(1200));
        Assert.Equal(270, VisualGeometry.ArcValue(500));
        Assert.Equal(360, VisualGeometry.ArcSegmentStart(VisualGeometry.ArcSegments));
        // The Mac arc lights its first segment at zero too, so the start of the scale always shows.
        Assert.True(VisualGeometry.ArcLit(0, 0));
        Assert.False(VisualGeometry.ArcLit(1, 0));
        Assert.True(VisualGeometry.ArcLit(VisualGeometry.ArcSegments - 1, 1000));
    }

    [Fact]
    public void ArcsRunFromEndToEndOnTheCircle()
    {
        var arc = VisualGeometry.Arc(10, 10, 5, 180, 360);
        Assert.Equal((5.0, 10.0), Round(arc[0]));
        Assert.Equal((15.0, 10.0), Round(arc[^1]));
        Assert.All(arc, p => Assert.Equal(5.0, Math.Round(Math.Sqrt(((p.X - 10) * (p.X - 10)) + ((p.Y - 10) * (p.Y - 10))), 6)));
        // Up the screen is negative y: the middle of a left-to-right arc through 270 is the top.
        Assert.Equal((10.0, 5.0), Round(arc[arc.Count / 2]));
        var circle = VisualGeometry.Circle(0, 0, 2);
        Assert.Equal(Round(circle[0]), Round(circle[^1]));
    }

    [Fact]
    public void TheCompassPointerAimsAtItsBearing()
    {
        var north = VisualGeometry.Pointer(50, 50, 40, 8, 0);
        Assert.Equal((50.0, 10.0), Round(north[0]));
        Assert.Equal(north[0], north[^1]);
        Assert.Equal((54.0, 18.0), Round(north[1]));
        var east = VisualGeometry.Pointer(50, 50, 40, 8, 90);
        Assert.Equal((90.0, 50.0), Round(east[0]));
    }

    [Theory]
    [InlineData(200, 700, 200, 500, 300)]
    [InlineData(0, 1000, 0, 1000, 0)]
    [InlineData(700, 200, 700, 0, 300)]
    [InlineData(1200, 1500, 1000, 0, 0)]
    public void RangeBarsFillFromStartToEnd(int start, int end, int before, int fill, int after) =>
        Assert.Equal((before, fill, after), VisualGeometry.RangeWeights((ushort)start, (ushort)end));

    [Fact]
    public void RowTextsForTheCardsReadAsOnTheMac()
    {
        Assert.Equal("Ping", VisualGeometry.TelemetryLabel("Ping: 12 ms"));
        Assert.Equal(": 12", VisualGeometry.TelemetryLabel(": 12"));
        Assert.Equal("Jitter", VisualGeometry.TelemetryLabel("Jitter"));
        Assert.Equal(("New", 2u), VisualGeometry.Pill([new PluginRowBadge("New", 2, ""), new PluginRowBadge("Old", 4, "")], "3 min"));
        Assert.Equal(("3 min", 0u), VisualGeometry.Pill(null, "3 min"));
        Assert.Equal(("", 0u), VisualGeometry.Pill([], ""));
        Assert.Equal("Tea", VisualGeometry.CountdownTitle(new PluginCountdown(0, 0, "Tea", 0), "Row"));
        Assert.Equal("Row", VisualGeometry.CountdownTitle(new PluginCountdown(0, 0, "", 0), "Row"));
        Assert.Equal(("LIVE", "DONE"), (VisualGeometry.CountdownPill(false), VisualGeometry.CountdownPill(true)));
        Assert.Equal(MetricTone.Orange, PluginMetrics.ToneOf(6));
        Assert.Equal(MetricTone.Neutral, PluginMetrics.ToneOf(7));
    }

    private static (double, double) Round((double X, double Y) p) => (Math.Round(p.X, 6) + 0.0, Math.Round(p.Y, 6) + 0.0);
}
