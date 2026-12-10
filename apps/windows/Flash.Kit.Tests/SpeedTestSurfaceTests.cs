using System.Globalization;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// The speed-test surface without a window: when a dashboard becomes it, which row each part shows, where
/// the arrows go, the selection across a refresh, what the dial and the readings read, the needle's swing,
/// and what is announced.
/// </summary>
public sealed class SpeedTestSurfaceTests
{
    private const uint Accent = 1;
    private const uint Purple = 5;

    private static LayoutRecord SpeedGauge(uint row, uint permille = 500, uint angle = 1200, string display = "94 Mbps", string label = "Downloading", uint tone = Accent) =>
        new(LayoutRecordKind.Gauge, tone | (1u << 8), row, (angle << 16) | permille, display, label);

    private static LayoutRecord PlainGauge(uint row) => new(LayoutRecordKind.Gauge, Accent, row, 500, "50", "Load");

    private static LayoutRecord Metric(uint row, string value, uint tone = 0) => new(LayoutRecordKind.Metric, tone, row, 0, value, "");

    private static LayoutRecord Progress(uint permille, string label, uint tone = Accent) => new(LayoutRecordKind.Progress, tone, 0, permille, label, "");

    private static BlockLayoutInfo Dashboard => new(BlockLayoutKind.Dashboard, 6, 0, 0, false);

    private static FakeBlock Rows(ulong queryNo, params string[] titles) =>
        new(queryNo, 1, [.. titles.Select(t => (t, (ushort)0))]);

    // The plugin's finished test: four readings, then the dial on "Run Again".
    private static readonly string[] _resultTitles = ["Download: 94 Mbps", "Upload: 20.5 Mbps", "Latency: 12 ms", "Jitter: 3 ms", "Run Again"];

    private static readonly LayoutRecord[] _results =
    [
        Metric(0, "94 Mbps", Accent), Metric(1, "20.5 Mbps", Purple), Metric(2, "12 ms"), Metric(3, "3 ms"),
        SpeedGauge(4, label: "Measured just now · Press Enter to re-test"),
    ];

    // The plugin while it measures download: the dial on the phase row, then latency and download so far.
    private static readonly string[] _runningTitles = ["Measuring download speed...", "Latency: 12 ms", "Download: 80 Mbps"];

    private static readonly LayoutRecord[] _running =
    [
        SpeedGauge(0, 450, 1080, "80 Mbps", "Downloading · speed.example"), Metric(0, "80 Mbps", Accent), Metric(1, "12 ms"),
        Metric(2, "80 Mbps", Accent), Progress(550, "Measuring download speed..."),
    ];

    private static SpeedTestRows? Find(string[] titles, IReadOnlyList<LayoutRecord> records, BlockLayoutInfo? info = null) =>
        SpeedTestRows.Find(titles.Length, info ?? Dashboard, records, i => titles[i]);

    private static int[] Shown(GridGeometry grid) => [.. Enumerable.Range(0, grid.RowCount).Select(grid.RowAt)];

    [Fact]
    public void AFinishedTestMapsEachRowToItsPart()
    {
        Assert.Equal(new SpeedTestRows(4, 0, 1, 2, 3), Find(_resultTitles, _results));
        Assert.Equal(new SpeedTestRows(0, 2, -1, 1, -1), Find(_runningTitles, _running));
        // The ready state is the dial alone.
        Assert.Equal(new SpeedTestRows(0, -1, -1, -1, -1), Find(["Run Speed Test"], [SpeedGauge(0, 0, 0, "0 Mbps"), Metric(0, "Ready")]));
    }

    [Fact]
    public void OnlyASpeedGaugeOnADashboardWithKnownReadingsBecomesTheSurface()
    {
        // Another layout, a gauge on another scale, or a gauge outside the block keep the plain dashboard.
        Assert.Null(Find(_resultTitles, _results, new BlockLayoutInfo(BlockLayoutKind.Grid, 6, 0, 0, false)));
        Assert.Null(Find(["Load"], [PlainGauge(0), Metric(0, "1")]));
        Assert.Null(Find(["Download: 1 Mbps"], [Metric(0, "1 Mbps"), SpeedGauge(3)]));
        // A row the surface cannot draw, a reading twice, or a reading without a value keep it too.
        Assert.Null(Find(["Run", "Weather: 20"], [SpeedGauge(0), Metric(1, "20")]));
        Assert.Null(Find(["Run", "Download: 1", "Download: 2"], [SpeedGauge(0), Metric(1, "1"), Metric(2, "2")]));
        Assert.Null(Find(["Run", "Download: 1"], [SpeedGauge(0)]));
        Assert.Null(SpeedTestRows.Find(0, Dashboard, [SpeedGauge(0)], _ => ""));
    }

    [Fact]
    public void TheLowestSpeedGaugeIsTheDial()
    {
        var rows = Find(["Run", "Download: 1"], [SpeedGauge(1), Metric(1, "1"), SpeedGauge(0)]);
        Assert.Equal(0, rows!.Dial);
        // The other speed gauge's row still has to be a reading of its own.
        Assert.Null(Find(["Run", "Run again"], [SpeedGauge(1), SpeedGauge(0), Metric(1, "1")]));
    }

    [Fact]
    public void TitlesNameTheirReadingWhateverTheirCase()
    {
        Assert.Equal(SpeedTestPart.Download, SpeedTestRows.PartOfTitle("download: 1 Mbps"));
        Assert.Equal(SpeedTestPart.Upload, SpeedTestRows.PartOfTitle("  UPLOAD 2 Mbps"));
        Assert.Equal(SpeedTestPart.Ping, SpeedTestRows.PartOfTitle("Latency: 12 ms"));
        Assert.Equal(SpeedTestPart.Ping, SpeedTestRows.PartOfTitle("Ping 12 ms"));
        Assert.Equal(SpeedTestPart.Jitter, SpeedTestRows.PartOfTitle("Jitter: 3 ms"));
        Assert.Null(SpeedTestRows.PartOfTitle("Run Again"));
        Assert.Null(SpeedTestRows.PartOfTitle("My download"));
    }

    [Fact]
    public void TheGeometryIsTheDialBesideTheReadings()
    {
        var grid = GridGeometry.ForLayout(5, Dashboard, _results, i => _resultTitles[i]);
        Assert.Equal(new SpeedTestRows(4, 0, 1, 2, 3), grid.SpeedTest);
        Assert.False(grid.IsVisualDashboard);
        Assert.Equal(4, grid.StartRow);
        Assert.Equal(3, grid.Columns);
        Assert.Equal([4, 0, 1, 2, 3], Shown(grid));
        Assert.Equal([GridLine.Cells(0, 3), GridLine.Cells(3, 2)], grid.Lines);
        Assert.Equal(new GridSpan(0, 1, 2), grid.SpanAt(0));
        // Without titles the same block keeps the visual dashboard it was before.
        var plain = GridGeometry.ForLayout(5, Dashboard, _results);
        Assert.Null(plain.SpeedTest);
        Assert.True(plain.IsVisualDashboard);
    }

    [Fact]
    public void ArrowsWalkTheDrawnSurface()
    {
        var grid = GridGeometry.ForLayout(5, Dashboard, _results, i => _resultTitles[i]);
        // Dial 4 | Download 0, Upload 1 / Latency 2, Jitter 3.
        Assert.Equal(0, grid.Move(4, GridMove.Right));
        Assert.Equal(1, grid.Move(0, GridMove.Right));
        Assert.Equal(4, grid.Move(0, GridMove.Left));
        Assert.Equal(2, grid.Move(0, GridMove.Down));
        Assert.Equal(3, grid.Move(1, GridMove.Down));
        Assert.Equal(0, grid.Move(2, GridMove.Up));
        Assert.Equal(1, grid.Move(3, GridMove.Up));
        Assert.Equal(4, grid.Move(4, GridMove.Up));
        // Left from latency is the dial drawn beside it, not upload before it in block order.
        Assert.Equal(4, grid.Move(2, GridMove.Left));
        Assert.Equal(2, grid.Move(3, GridMove.Left));
        Assert.Equal(3, grid.Move(2, GridMove.Right));
        // The dial covers both lines, so Up and Down keep it; every edge holds.
        Assert.Equal(4, grid.Move(4, GridMove.Down));
        Assert.Equal(4, grid.Move(4, GridMove.Left));
        Assert.Equal(1, grid.Move(1, GridMove.Right));
        Assert.Equal(2, grid.Move(2, GridMove.Down));
        Assert.Equal(3, grid.Move(3, GridMove.Down));
        Assert.Equal(0, grid.Move(0, GridMove.Up));
    }

    [Fact]
    public void MissingReadingsLeaveNoCellAndNoEmptyLine()
    {
        var running = GridGeometry.ForLayout(3, Dashboard, _running, i => _runningTitles[i]);
        Assert.Equal([0, 2, 1], Shown(running));
        Assert.Equal([GridLine.Cells(0, 2), GridLine.Cells(2, 1)], running.Lines);
        // Dial 0 | Download 2 / Latency 1: a missing upload or jitter is skipped or held at.
        Assert.Equal(2, running.Move(0, GridMove.Right));
        Assert.Equal(2, running.Move(2, GridMove.Right));
        Assert.Equal(1, running.Move(2, GridMove.Down));
        Assert.Equal(2, running.Move(1, GridMove.Up));
        Assert.Equal(1, running.Move(1, GridMove.Right));
        Assert.Equal(0, running.Move(1, GridMove.Left));
        // Without download, Right from the dial reaches upload, and jitter climbs to it.
        var partial = GridGeometry.ForLayout(3, Dashboard, [SpeedGauge(0), Metric(1, "1"), Metric(2, "2")], i => new[] { "Run", "Upload: 1", "Jitter: 2" }[i]);
        Assert.Equal(1, partial.Move(0, GridMove.Right));
        Assert.Equal(1, partial.Move(2, GridMove.Up));
        Assert.Equal(0, partial.Move(1, GridMove.Left));
        Assert.Equal(0, partial.Move(2, GridMove.Left));
        var ready = GridGeometry.ForLayout(1, Dashboard, [SpeedGauge(0, 0, 0, "0 Mbps"), Metric(0, "Ready")], _ => "Run Speed Test");
        Assert.Equal([GridLine.Cells(0, 1)], ready.Lines);
        foreach (var move in Enum.GetValues<GridMove>())
        {
            Assert.Equal(0, ready.Move(0, move));
        }
    }

    [Fact]
    public void ASurfaceOfAnotherShapeIsNotTheSameShape()
    {
        var results = GridGeometry.ForLayout(5, Dashboard, _results, i => _resultTitles[i]);
        Assert.True(results.HasSameShape(GridGeometry.ForLayout(5, Dashboard, _results, i => _resultTitles[i])));
        Assert.False(results.HasSameShape(GridGeometry.ForLayout(5, Dashboard, _results)));
        string[] swapped = ["Upload: 1", "Download: 2", "Latency: 12 ms", "Jitter: 3 ms", "Run Again"];
        Assert.False(results.HasSameShape(GridGeometry.ForLayout(5, Dashboard, _results, i => swapped[i])));
    }

    [Fact]
    public void TheSelectedPartIsCarriedAcrossARefresh()
    {
        var running = new SpeedTestRows(0, 2, -1, 1, -1);
        var results = new SpeedTestRows(4, 0, 1, 2, 3);
        Assert.Equal(4, SpeedTestRows.CarrySelection(running, 0, results));
        Assert.Equal(0, SpeedTestRows.CarrySelection(running, 2, results));
        Assert.Equal(2, SpeedTestRows.CarrySelection(running, 1, results));
        // A part the new block lacks falls back to the dial; no surface before keeps the row.
        Assert.Equal(0, SpeedTestRows.CarrySelection(results, 1, running));
        Assert.Equal(3, SpeedTestRows.CarrySelection(null, 3, results));
    }

    [Fact]
    public void ASessionStartsOnTheDialAndKeepsItWhenTheTestFinishes()
    {
        var core = new FakeCore { Layout = (Dashboard, _running) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("flash/speed-test", "");
        session.OnResults(Rows(core.LastQueryNo, _runningTitles));
        Assert.Equal(0, session.Selection);
        Assert.NotNull(session.Grid!.SpeedTest);
        // The finished block moves the dial to row 4; a kept index would sit on Download.
        core.Layout = (Dashboard, _results);
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.Equal(4, session.Selection);
        session.MoveRight();
        Assert.Equal(0, session.Selection);
        session.MoveDown();
        Assert.Equal(2, session.Selection);
        // A live refresh keeps the reading the user moved to.
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.Equal(2, session.Selection);
    }

    [Fact]
    public void TheGridModelSeesTheSurfaceAndRefreshesWhenItsShapeChanges()
    {
        var model = new PluginGridModel();
        Assert.Equal(GridUpdate.Rebind, model.Update("flash/speed-test", Rows(1, _runningTitles), Dashboard, _running, 0));
        Assert.NotNull(model.Geometry.SpeedTest);
        Assert.Equal(GridUpdate.Values, model.Update("flash/speed-test", Rows(2, _runningTitles), Dashboard, _running, 0, live: true));
        Assert.Equal(GridUpdate.Refresh, model.Update("flash/speed-test", Rows(3, _resultTitles), Dashboard, _results, 4, live: true));
    }

    [Fact]
    public void AFinishedTestReadsItsNumbersAndUnitsApart()
    {
        var reading = Read(_resultTitles, _results);
        Assert.Equal(new SpeedStat("Download", "94", "Mbps", 0, MetricTone.Accent), reading.Download);
        Assert.Equal(new SpeedStat("Upload", "20.5", "Mbps", 1, MetricTone.Purple), reading.Upload);
        Assert.Equal(new SpeedStat("Latency", "12", "ms", 2), reading.Ping);
        Assert.Equal(new SpeedStat("Jitter", "3", "ms", 3), reading.Jitter);
        Assert.Equal("94", reading.Readout);
        Assert.Equal("Mbps", reading.ReadoutUnit);
        Assert.False(reading.IsUpload);
        Assert.False(reading.Running);
        Assert.Equal("Measured just now · Press Enter to re-test", reading.Caption);
        Assert.Equal(SpeedDial.Degrees(500), reading.NeedleDegrees);
        Assert.Equal(500, reading.Permille);
    }

    [Fact]
    public void ARunningTestReadsItsPhaseAndTheJitterUnderTheLatency()
    {
        string[] titles = ["Measuring upload speed...", "Latency: 12 ms", "Download: 1.2 Gbps", "Upload: 30 Mbps"];
        LayoutRecord[] records =
        [
            SpeedGauge(0, 300, 720, "30 Mbps", "Uploading · speed.example", Purple), Metric(0, "30 Mbps", Purple), Metric(1, "12 ms"),
            Metric(2, "1.2 Gbps", Accent), Metric(3, "30 Mbps", Purple), Progress(880, "Measuring upload speed...", Purple),
        ];
        var reading = Read(titles, records, _ => "Jitter 3 ms");
        Assert.True(reading.IsUpload);
        Assert.True(reading.Running);
        Assert.Equal("Measuring upload speed...", reading.Caption);
        // A gigabit reading keeps its own unit rather than being read as megabits.
        Assert.Equal(new SpeedStat("Download", "1.2", "Gbps", 2, MetricTone.Accent), reading.Download);
        Assert.Equal(new SpeedStat("Jitter", "3", "ms", -1), reading.Jitter);
    }

    [Fact]
    public void ReadingsTheBlockLacksShowADash()
    {
        var reading = Read(["Run Speed Test"], [SpeedGauge(0, 0, 0, "0 Mbps", "Ready · Press Enter to GO"), Metric(0, "Ready")]);
        Assert.Equal(new SpeedStat("Download", SpeedTestReading.Missing, "", -1, MetricTone.Accent), reading.Download);
        Assert.Equal(new SpeedStat("Latency", SpeedTestReading.Missing, "", -1), reading.Ping);
        Assert.Equal("0", reading.Readout);
        Assert.Equal("", reading.Summary());
    }

    [Fact]
    public void TheDialReadsTheFigureItsCardShows()
    {
        // The core writes small speeds with two decimals; the card's own string wins over it.
        string[] titles = ["Measuring upload speed...", "Download: 182.6 Mbps", "Upload: 31.4 Mbps"];
        LayoutRecord[] records =
        [
            SpeedGauge(0, 317, 761, "31.40 Mbps", "Uploading", Purple), Metric(1, "182.6 Mbps", Accent), Metric(2, "31.4 Mbps", Purple),
        ];
        var reading = Read(titles, records);
        Assert.Equal("31.4", reading.Readout);
        Assert.Equal("Mbps", reading.ReadoutUnit);
        // With no card to repeat, the dial shows the core's format.
        var ready = Read(["Run Speed Test"], [SpeedGauge(0, 0, 0, "0.00 Mbps", "Ready"), Metric(0, "Ready")]);
        Assert.Equal("0.00", ready.Readout);
        Assert.Equal("Mbps", ready.ReadoutUnit);
    }

    [Fact]
    public void TheDialTakesTheToneOfTheCardItMeasures()
    {
        string[] titles = ["Measuring download speed...", "Download: 80 Mbps", "Upload: 30 Mbps"];
        // The plugin's tone for the row wins, whatever the gauge carries.
        LayoutRecord[] download = [SpeedGauge(0, display: "80 Mbps"), Metric(1, "80 Mbps", Accent), Metric(2, "30 Mbps", Purple)];
        Assert.Equal(MetricTone.Accent, Read(titles, download).Tone);
        LayoutRecord[] upload = [SpeedGauge(0, display: "30 Mbps", tone: Purple), Metric(1, "80 Mbps", 2), Metric(2, "30 Mbps", 6)];
        Assert.Equal(MetricTone.Orange, Read(titles, upload).Tone);
        // A card without a figure leaves the dial its gauge's tone.
        Assert.Equal(MetricTone.Purple, Read(["Run Speed Test"], [SpeedGauge(0, tone: Purple), Metric(0, "Ready")]).Tone);
    }

    // Each speed with the permille the core's scale gives it: equal steps between the ticks 0, 5, 10, 50,
    // 100, 250, 500, 750 and 1000, rounded, and capped at the top.
    [Theory]
    [InlineData(0, 0)]
    [InlineData(5, 125)]
    [InlineData(31.4, 317)]
    [InlineData(182.6, 569)]
    [InlineData(1000, 1000)]
    [InlineData(5000, 1000)]
    public void TheLitArcEndsWhereTheNeedlePoints(double mbps, ushort permille)
    {
        var reading = Read(["Run"], [SpeedGauge(0, permille, 0, $"{mbps} Mbps"), Metric(0, "Ready")]);
        Assert.Equal(reading.NeedleDegrees, SpeedDial.LitEnd(permille), 9);
        Assert.Equal(VisualGeometry.GaugeStartDegrees + (VisualGeometry.GaugeSweepDegrees * permille / 1000.0), reading.NeedleDegrees, 9);
    }

    [Fact]
    public void AReadingPastTheTopStopsAtTheEndOfTheBand()
    {
        // The core caps the scale at 1000; a larger permille still draws no further than the band's end.
        var end = VisualGeometry.GaugeStartDegrees + VisualGeometry.GaugeSweepDegrees;
        Assert.Equal(end, SpeedDial.Degrees(1001));
        Assert.Equal(end, SpeedDial.LitEnd(1001), 9);
    }

    [Fact]
    public void OnlyTheSegmentTheReadingEndsInIsCutShort()
    {
        // 569 lands three tenths into segment 27 of 48: those before it are whole, it ends at the needle, and
        // none after it lights.
        Assert.Equal((VisualGeometry.GaugeSegmentStart(26), VisualGeometry.GaugeSegmentStart(27)), SpeedDial.LitSpan(26, 569));
        Assert.Equal((VisualGeometry.GaugeSegmentStart(27), SpeedDial.Degrees(569)), SpeedDial.LitSpan(27, 569));
        Assert.Null(SpeedDial.LitSpan(28, 569));
        Assert.Null(SpeedDial.LitSpan(0, 0));
    }

    [Fact]
    public void ValuesSplitOnlyWhereANumberMeetsAUnit()
    {
        Assert.Equal(("94", "Mbps"), SpeedTestReading.SplitUnit("94 Mbps"));
        Assert.Equal(("1.2", "Gbps"), SpeedTestReading.SplitUnit(" 1.2 Gbps "));
        Assert.Equal(("Ready", ""), SpeedTestReading.SplitUnit("Ready"));
        Assert.Equal(("Measuring...", ""), SpeedTestReading.SplitUnit("Measuring..."));
        Assert.Equal(("Run Again", ""), SpeedTestReading.SplitUnit("Run Again"));
        Assert.Equal(("12 34", ""), SpeedTestReading.SplitUnit("12 34"));
        Assert.Equal(("", ""), SpeedTestReading.SplitUnit(""));
        Assert.Equal("3 ms", SpeedTestReading.JitterOf("jitter 3 ms"));
        Assert.Equal("3 ms", SpeedTestReading.JitterOf("Jitter: 3 ms"));
        Assert.Equal("3 ms", SpeedTestReading.JitterOf("Jitter : 3 ms"));
        Assert.Null(SpeedTestReading.JitterOf("Jitters 3 ms"));
        Assert.Null(SpeedTestReading.JitterOf("Idle ping"));
        Assert.Null(SpeedTestReading.JitterOf("Jitter "));
    }

    [Fact]
    public void TicksSpreadEvenlyAndLightAsTheArcPassesThem()
    {
        Assert.Equal(9, SpeedTestReading.TickLabels.Count);
        Assert.Equal(VisualGeometry.GaugeStartDegrees, SpeedTestReading.TickDegrees(0));
        Assert.Equal(VisualGeometry.GaugeStartDegrees + VisualGeometry.GaugeSweepDegrees, SpeedTestReading.TickDegrees(8));
        Assert.Equal(VisualGeometry.GaugeStartDegrees + 30, SpeedTestReading.TickDegrees(1));
        Assert.True(SpeedTestReading.TickReached(0, 0));
        Assert.False(SpeedTestReading.TickReached(1, 124));
        Assert.True(SpeedTestReading.TickReached(1, 125));
        Assert.True(SpeedTestReading.TickReached(8, 1000));
        Assert.False(SpeedTestReading.TickReached(8, 999));
    }

    [Fact]
    public void NamesReadTheLabelThenTheValue()
    {
        Assert.Equal("Download, 94 Mbps", SpeedTestReading.StatName(new SpeedStat("Download", "94", "Mbps", 0)));
        Assert.Equal("Jitter, —", SpeedTestReading.StatName(new SpeedStat("Jitter", SpeedTestReading.Missing, "", -1)));
        var reading = Read(_resultTitles, _results);
        Assert.Equal("Measured just now · Press Enter to re-test, 94 Mbps", reading.DialName());
        Assert.Equal("94 Mbps", (reading with { Caption = "" }).DialName());
    }

    [Fact]
    public void ThePhaseIsAnnouncedWhileRunningAndEveryReadingOnceItEnds()
    {
        var running = Read(_runningTitles, _running);
        var results = Read(_resultTitles, _results);
        // Entering a running test reads its phase; entering finished results reads nothing.
        Assert.Equal("Measuring download speed...", SpeedTestReading.Announcement(null, running, live: false));
        Assert.Null(SpeedTestReading.Announcement(null, results, live: false));
        var latency = running with { Progress = new PluginProgress(180, "Measuring latency...", Accent) };
        Assert.Equal("Measuring download speed...", SpeedTestReading.Announcement(latency, running, live: true));
        Assert.Null(SpeedTestReading.Announcement(running, running, live: true));
        const string Summary = "Download 94 Mbps, Upload 20.5 Mbps, Latency 12 ms, Jitter 3 ms";
        Assert.Equal(Summary, results.Summary());
        Assert.Equal(Summary, SpeedTestReading.Announcement(running, results, live: true));
        // Results that only show again, or that a query brought back while the test ran, are not news.
        Assert.Null(SpeedTestReading.Announcement(running, results, live: false));
        Assert.Null(SpeedTestReading.Announcement(results, results, live: true));
        var newer = results with { Download = results.Download with { Value = "95" } };
        Assert.Null(SpeedTestReading.Announcement(results, newer, live: true));
    }

    [Fact]
    public void TypingAFilterOverCachedResultsAnnouncesNothing()
    {
        var core = new FakeCore { Layout = (Dashboard, _results) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        var host = new NarratedHost();
        session.EnterPluginScope("flash/speed-test", "");
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.Null(host.Show(session));
        // "sp" still matches three readings and the dial: the surface stays, with a summary of its own.
        string[] filtered = ["Download: 94 Mbps", "Upload: 20.5 Mbps", "Latency: 12 ms", "Run Again"];
        core.Layout = (Dashboard, [Metric(0, "94 Mbps", Accent), Metric(1, "20.5 Mbps", Purple), Metric(2, "12 ms"), SpeedGauge(3)]);
        session.SetQuery("s");
        session.OnResults(Rows(core.LastQueryNo, filtered));
        Assert.NotNull(host.Model.Geometry.SpeedTest);
        Assert.Null(host.Show(session));
        session.SetQuery("sp");
        session.OnResults(Rows(core.LastQueryNo, filtered));
        Assert.Null(host.Show(session));
        // A query answered while a test runs may bring back the last results without progress.
        core.Layout = (Dashboard, _running);
        session.SetQuery("");
        session.OnResults(Rows(core.LastQueryNo, _runningTitles));
        Assert.Equal("Measuring download speed...", host.Show(session));
        core.Layout = (Dashboard, _results);
        session.SetQuery("s");
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.Null(host.Show(session));
        Assert.Equal(["Measuring download speed..."], host.Said);
    }

    [Fact]
    public void ATestThatEndsLiveIsAnnouncedOnce()
    {
        var core = new FakeCore { Layout = (Dashboard, _running) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        var host = new NarratedHost();
        session.EnterPluginScope("flash/speed-test", "");
        session.OnResults(Rows(core.LastQueryNo, _runningTitles));
        _ = host.Show(session);
        core.Layout = (Dashboard, _results);
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.True(session.LiveRefresh);
        Assert.Equal("Download 94 Mbps, Upload 20.5 Mbps, Latency 12 ms, Jitter 3 ms", host.Show(session));
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, _resultTitles));
        Assert.Null(host.Show(session));
    }

    [Fact]
    public void ARunAfterAnErrorReadsItsFirstPhase()
    {
        var core = new FakeCore { Layout = (Dashboard, _running) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        var host = new NarratedHost();
        session.EnterPluginScope("flash/speed-test", "");
        session.OnResults(Rows(core.LastQueryNo, _runningTitles));
        Assert.Equal("Measuring download speed...", host.Show(session));
        // The test fails: plain rows replace the surface while a phase may still wait in the announcer.
        core.Layout = (new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false), []);
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, "Speed test failed", "Run Again"));
        Assert.Null(host.Show(session));
        Assert.Null(host.Model.Geometry.SpeedTest);
        // Run Again: the same first phase is read again, though it was the last thing read.
        core.Layout = (Dashboard, _running);
        session.ResultsStale(visible: true);
        session.OnResults(Rows(core.LastQueryNo, _runningTitles));
        Assert.Equal("Measuring download speed...", host.Show(session));
        Assert.Equal(["Measuring download speed...", "Measuring download speed..."], host.Said);
    }

    [Fact]
    public void TheTickLabelsAreTheCoresSpeedScale()
    {
        var source = File.ReadAllText(Path.Combine(RepoRoot(), "core", "flash-plugin-protocol", "src", "visuals.rs"));
        var table = Regex.Match(source, @"SPEED_MBPS_TICKS:\s*\[f64;\s*\d+\]\s*=\s*\[([^\]]*)\]");
        Assert.True(table.Success, "the core no longer declares SPEED_MBPS_TICKS");
        var ticks = table.Groups[1].Value.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Select(t => double.Parse(t, CultureInfo.InvariantCulture).ToString(CultureInfo.InvariantCulture));
        Assert.Equal(ticks, SpeedTestReading.TickLabels);
    }

    private static string RepoRoot([CallerFilePath] string self = "") =>
        Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, "..", "..", ".."));

    // What the grid host does with each answer while it shows the surface: the same model, narrator and
    // announcer, left when the block is no longer a speed test and started over on a new block.
    private sealed class NarratedHost
    {
        private readonly SpeedTestNarrator _narrator = new();
        private readonly MetricAnnouncer _announcer;
        private long _now;

        public NarratedHost()
        {
            _announcer = new MetricAnnouncer(new FakeTimers(), () => _now);
            _announcer.Announce += Said.Add;
        }

        public PluginGridModel Model { get; } = new();

        public List<string> Said { get; } = [];

        public string? Show(SearchSession session)
        {
            // Far enough apart that the announcer never holds one back for pacing.
            _now += MetricAnnouncer.IntervalMs;
            if (session.LayoutInfo.Kind is not (BlockLayoutKind.Grid or BlockLayoutKind.Dashboard))
            {
                Leave();
                Model.Reset();
                return null;
            }
            var update = Model.Update(session.PluginId, session.Block!, session.LayoutInfo, session.LayoutRecords, session.Selection, session.LiveRefresh);
            if (Model.Geometry.SpeedTest is not { } speed)
            {
                Leave();
                return null;
            }
            if (update == GridUpdate.Rebind)
            {
                _announcer.Reset();
                _narrator.Forget();
            }
            var cells = Model.Cells;
            var reading = SpeedTestReading.Read(speed, Model.RichUi.Visuals, Model.Metrics, r => cells[r].Title, r => cells[r].Subtitle);
            var text = _narrator.Show(reading, session.LiveRefresh);
            if (text is not null)
            {
                _announcer.Offer(text);
            }
            return text;
        }

        private void Leave()
        {
            _narrator.Forget();
            _announcer.Reset();
        }
    }

    [Fact]
    public void TheDialFillsItsBoxAndStaysCentred()
    {
        // A wide box: the height limits the radius, and the arc's ends reach half a radius below the centre.
        var (cx, cy, r) = SpeedDial.Fit(400, 160, 10);
        Assert.Equal(200, cx);
        Assert.Equal(100, r, 6);
        Assert.Equal(5 + 100, cy, 6);
        // A tall box: the width limits it, and the arc is centred top to bottom.
        (cx, cy, r) = SpeedDial.Fit(110, 400, 10);
        Assert.Equal(50, r, 6);
        Assert.Equal(55, cx);
        Assert.Equal(5 + ((390 - 75) / 2.0) + 50, cy, 6);
        Assert.Equal(0, SpeedDial.Fit(0, 0, 10).Radius);
    }

    [Fact]
    public void TheEaseLeavesFastAndSettles()
    {
        Assert.Equal(0, SpeedDial.EaseOut(0));
        Assert.Equal(1, SpeedDial.EaseOut(1));
        Assert.Equal(0.875, SpeedDial.EaseOut(0.5), 9);
        Assert.Equal(1, SpeedDial.EaseOut(2));
        Assert.Equal(0, SpeedDial.EaseOut(-1));
    }

    [Fact]
    public void ANewReadingMidSwingStartsWhereTheNeedleIs()
    {
        var tween = new NeedleTween();
        Assert.False(tween.Placed);
        // The first reading places the needle without a swing.
        Assert.Equal(150, tween.Retarget(150, 1_000));
        Assert.Equal(150, tween.Sample(1_000));
        Assert.Equal(150, tween.Retarget(270, 1_000));
        var half = 1_000 + (SpeedDial.SweepMs / 2);
        Assert.Equal(150 + (120 * 0.875), tween.Sample(half), 9);
        var from = tween.Retarget(390, half);
        Assert.Equal(150 + (120 * 0.875), from, 9);
        Assert.Equal(390, tween.Sample(half + SpeedDial.SweepMs));
        tween.Snap(200);
        Assert.Equal(200, tween.Sample(0));
        Assert.Equal(200, tween.Sample(long.MaxValue / 2));
        tween.Clear();
        Assert.False(tween.Placed);
    }

    private static SpeedTestReading Read(string[] titles, IReadOnlyList<LayoutRecord> records, Func<int, string>? subtitleOf = null)
    {
        var rows = Find(titles, records)!;
        return SpeedTestReading.Read(
            rows,
            PluginVisualsState.From(records),
            PluginMetrics.From(records, titles.Length),
            i => titles[i],
            subtitleOf ?? (_ => ""));
    }
}
