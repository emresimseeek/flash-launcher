using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// Swatch and glyph grid cells and the throttled announcement of live dashboard values, without a window.
/// </summary>
public sealed class PluginCellStyleTests
{
    private sealed class Block(int count) : IRowBlock
    {
        public ulong QueryNo => 1;
        public ulong BlockNo => 1;
        public int Count => count;
        public ResultRecord Record(int index) => new(0, 1, 0, 1, $"Title {index}", $"Sub {index}", "", "", []);
        public void Dispose() { }
    }

    private static readonly BlockLayoutInfo _swatches = new(BlockLayoutKind.Grid, 4, 1, 1, false, CellSwatch: true);
    private static readonly BlockLayoutInfo _glyphs = new(BlockLayoutKind.Grid, 8, 1, 1, false, CellGlyph: true);

    private static LayoutRecord Item(uint row, uint flags, string text, string imageRef) =>
        new(LayoutRecordKind.Item, flags, row, 0, text, imageRef);

    [Theory]
    [InlineData("#1E3A8A", 0x1E3A8Au)]
    [InlineData("#1e3a8a", 0x1E3A8Au)]
    [InlineData("#FFFFFF", 0xFFFFFFu)]
    [InlineData("#000000", 0u)]
    public void ASwatchColourIsStrictHashAndSixHexDigits(string hex, uint rgb) => Assert.Equal(rgb, SwatchColor.Parse(hex));

    [Theory]
    [InlineData("")]
    [InlineData("#")]
    [InlineData("#123")]
    [InlineData("1E3A8A")]
    [InlineData("#1E3A8A00")]
    [InlineData("#GGGGGG")]
    [InlineData("#1E3A8")]
    [InlineData(" #1E3A8A")]
    [InlineData("#+1E3A8")]
    [InlineData("#1E 3A8")]
    public void AnythingElseIsNoSwatch(string hex) => Assert.Null(SwatchColor.Parse(hex));

    [Fact]
    public void SwatchCellsCarryTheirColourAndInkAndOpenNoImage()
    {
        var model = new PluginGridModel();
        model.Update("acme/colors", new Block(3), _swatches,
            [Item(0, NativeInk, "", "#1E3A8A"), Item(1, 0, "", "#fde68a"), Item(2, NativeInk, "", "not-a-colour")], 0);
        Assert.Equal(new GridCell(0, "Title 0", "Sub 0", "", Swatch: 0x1E3A8A, LightInk: true), model.Cells[0]);
        Assert.Equal(new GridCell(1, "Title 1", "Sub 1", "", Swatch: 0xFDE68A, LightInk: false), model.Cells[1]);
        // An invalid colour falls back to the plain cell: no swatch, no image to open.
        Assert.Equal(new GridCell(2, "Title 2", "Sub 2", ""), model.Cells[2]);
    }

    // The core's light-ink item flag.
    private const uint NativeInk = 8;

    [Fact]
    public void GlyphCellsDrawTheCoreGlyphAndOpenNoImage()
    {
        var model = new PluginGridModel();
        model.Update("acme/emoji", new Block(2), _glyphs, [Item(0, 0, "☃", "ignored.png")], 0);
        Assert.Equal(new GridCell(0, "Title 0", "Sub 0", "", GlyphText: "☃"), model.Cells[0]);
        Assert.Equal(new GridCell(1, "Title 1", "Sub 1", ""), model.Cells[1]);
    }

    [Fact]
    public void AnImageGridKeepsItsImagesAndNoStyle()
    {
        var model = new PluginGridModel();
        model.Update("acme/icons", new Block(1), new BlockLayoutInfo(BlockLayoutKind.Grid, 4, 1, 1, false), [Item(0, NativeInk, "x", "a.png")], 0);
        Assert.Equal(new GridCell(0, "Title 0", "Sub 0", "a.png"), model.Cells[0]);
    }

    [Theory]
    [InlineData(true, false, SwatchPaint.Card, SwatchInk.Light)]
    [InlineData(false, false, SwatchPaint.Card, SwatchInk.Dark)]
    [InlineData(true, true, SwatchPaint.Well, SwatchInk.Theme)]
    [InlineData(false, true, SwatchPaint.Well, SwatchInk.Theme)]
    public void InkFollowsTheCoreAndContrastThemesKeepSystemColours(bool lightInk, bool highContrast, SwatchPaint paint, SwatchInk ink)
    {
        var cell = new GridCell(0, "t", "s", "", Swatch: 0x123456, LightInk: lightInk);
        Assert.Equal((paint, ink), SwatchLook.For(cell, highContrast));
    }

    [Fact]
    public void ACellWithoutASwatchIsPaintedByItsStyle() =>
        Assert.Equal((SwatchPaint.None, SwatchInk.Theme), SwatchLook.For(new GridCell(0, "t", "s", ""), highContrast: false));

    private sealed class Clock
    {
        public long Ms { get; set; } = 10_000;
    }

    [Fact]
    public void TheFirstChangeIsAnnouncedAtOnce()
    {
        var (announcer, said, timers, _) = Announcer();
        announcer.Offer("Download, 10 Mbps");
        Assert.Equal(["Download, 10 Mbps"], said);
        Assert.Empty(timers.Live);
    }

    [Fact]
    public void ChangesInsideASecondAreCoalescedToTheLatest()
    {
        var (announcer, said, timers, clock) = Announcer();
        announcer.Offer("Download, 10 Mbps");
        clock.Ms += 200;
        announcer.Offer("Download, 20 Mbps");
        clock.Ms += 200;
        announcer.Offer("Download, 30 Mbps");
        Assert.Equal(["Download, 10 Mbps"], said);
        var pending = Assert.Single(timers.Live);
        Assert.Equal(TimeSpan.FromMilliseconds(800), pending.Delay);
        clock.Ms += 600;
        timers.FireAll();
        Assert.Equal(["Download, 10 Mbps", "Download, 30 Mbps"], said);
    }

    [Fact]
    public void AfterTheWindowTheNextChangeIsAnnouncedAtOnce()
    {
        var (announcer, said, timers, clock) = Announcer();
        announcer.Offer("a");
        clock.Ms += MetricAnnouncer.IntervalMs;
        announcer.Offer("b");
        Assert.Equal(["a", "b"], said);
        Assert.Empty(timers.Live);
    }

    [Fact]
    public void AnUnchangedTextIsNotAnnouncedAgain()
    {
        var (announcer, said, timers, clock) = Announcer();
        announcer.Offer("a");
        clock.Ms += 5_000;
        announcer.Offer("a");
        Assert.Equal(["a"], said);
        Assert.Empty(timers.Live);
    }

    [Fact]
    public void ResetDropsAPendingAnnouncement()
    {
        var (announcer, said, timers, clock) = Announcer();
        announcer.Offer("a");
        clock.Ms += 100;
        announcer.Offer("b");
        announcer.Reset();
        Assert.Empty(timers.Live);
        // After a reset the same text counts as new again.
        clock.Ms += MetricAnnouncer.IntervalMs;
        announcer.Offer("a");
        Assert.Equal(["a", "a"], said);
    }

    [Fact]
    public void TheSelectedRowChangeWinsOverOtherChanges()
    {
        var before = PluginMetrics.From([new(LayoutRecordKind.Metric, 0, 0, 0, "1", ""), new(LayoutRecordKind.Metric, 0, 1, 0, "1", "")], 2);
        var after = PluginMetrics.From([new(LayoutRecordKind.Metric, 0, 0, 0, "2", ""), new(LayoutRecordKind.Metric, 0, 1, 0, "3", "")], 2);
        string Title(int row) => $"T{row}";
        Assert.Equal("T1, 3", PluginMetrics.ChangedAnnouncement(before, after, Title, selection: 1, heroRow: 0));
        Assert.Equal("T0, 2", PluginMetrics.ChangedAnnouncement(before, after, Title, selection: 5, heroRow: 0));
        Assert.Equal("T0, 2", PluginMetrics.ChangedAnnouncement(before, after, Title, selection: 5, heroRow: -1));
        Assert.Null(PluginMetrics.ChangedAnnouncement(after, after, Title, selection: 1, heroRow: 0));
    }

    private static (MetricAnnouncer Announcer, List<string> Said, FakeTimers Timers, Clock Clock) Announcer()
    {
        var timers = new FakeTimers();
        var clock = new Clock();
        var announcer = new MetricAnnouncer(timers, () => clock.Ms);
        var said = new List<string>();
        announcer.Announce += said.Add;
        return (announcer, said, timers, clock);
    }
}
