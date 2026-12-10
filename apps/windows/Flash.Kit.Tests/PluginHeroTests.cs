using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// An agenda drawn under its hero banner, and the banner's live value announcements, without a window.
/// </summary>
public sealed class PluginHeroTests
{
    private static LayoutRecord Section(uint firstRow, uint count, string title, string note = "") =>
        new(LayoutRecordKind.Section, 0, firstRow, count, title, note);

    private static LayoutRecord Item(uint row) => new(LayoutRecordKind.Item, 0, row, 0, "", "");

    private static AgendaLine Day(string title) => new(true, title, -1);

    private static AgendaLine Row(int row) => new(false, "", row);

    // As the core sends an agenda: every day first, each with its item count, then every item, sorted by
    // time within its day. Row 1 (Monday 09:00) is drawn before row 0 (Tuesday 10:00).
    private static readonly LayoutRecord[] _week =
    [
        Section(1, 2, "Monday"),
        Section(0, 0, "Wednesday", "No events"),
        Section(0, 1, "Tuesday"),
        Item(1),
        Item(2),
        Item(0),
    ];

    [Fact]
    public void AnAgendaUnderAHeroKeepsEveryDayAndDealsTheItemsToTheirDays()
    {
        Assert.Equal(
            [Day("Monday"), Row(1), Day("Wednesday"), Day("Tuesday"), Row(0)],
            AgendaLines.Of(_week, rowCount: 3, heroRow: 2));
    }

    [Fact]
    public void AnAgendaWithoutAHeroDealsEveryItem()
    {
        Assert.Equal(
            [Day("Monday"), Row(1), Row(2), Day("Wednesday"), Day("Tuesday"), Row(0)],
            AgendaLines.Of(_week, rowCount: 3, heroRow: -1));
    }

    [Fact]
    public void AnAgendaWithoutDaysIsItsItemsOrItsRows()
    {
        Assert.Equal([Row(2), Row(0)], AgendaLines.Of([Item(2), Item(1), Item(0)], rowCount: 3, heroRow: 1));
        Assert.Equal([Row(0), Row(2)], AgendaLines.Of([], rowCount: 3, heroRow: 1));
    }

    [Fact]
    public void ItemsPastTheBlockOrPastTheDayCountsAreKeptInRange()
    {
        // A row the block does not have is skipped; an item the counts leave over goes under the last day.
        Assert.Equal(
            [Day("Monday"), Row(0), Row(1)],
            AgendaLines.Of([Section(0, 1, "Monday"), Item(0), Item(7), Item(1)], rowCount: 2, heroRow: -1));
    }

    [Fact]
    public void AChangedHeroValueOfALiveRefreshIsAnnounced()
    {
        var (watch, said, _, _) = Watch();
        watch.Show("speed", 0, "Download", Value("10 Mbps"), live: false);
        watch.Show("speed", 0, "Download", Value("20 Mbps"), live: true);
        Assert.Equal(["Download, 20 Mbps"], said);
    }

    [Fact]
    public void ANewQueryOfTheSameHeroIsNotALiveUpdate()
    {
        var (watch, said, _, _) = Watch();
        watch.Show("speed", 0, "Download", Value("10 Mbps"), live: false);
        watch.Show("speed", 0, "Download", Value("20 Mbps"), live: false);
        Assert.Empty(said);
    }

    [Fact]
    public void ClearingTheBannerDropsAQueuedAnnouncement()
    {
        var (watch, said, timers, clock) = Watch();
        watch.Show("speed", 0, "Download", Value("10 Mbps"), live: false);
        watch.Show("speed", 0, "Download", Value("20 Mbps"), live: true);
        clock.Ms += 100;
        watch.Show("speed", 0, "Download", Value("30 Mbps"), live: true);
        Assert.Single(timers.Live);
        // The panel hides (Esc) inside the pacing window: the queued value must not be spoken afterwards.
        watch.Clear();
        timers.FireAll();
        Assert.Equal(["Download, 20 Mbps"], said);
    }

    [Fact]
    public void ClearingWithNoHeroLeavesOtherAnnouncementsQueued()
    {
        var (watch, said, timers, clock) = Watch();
        var announcer = watch.Announcer;
        announcer.Offer("Upload, 5 Mbps");
        clock.Ms += 100;
        announcer.Offer("Upload, 6 Mbps");
        // A dashboard render clears the list's banner each time; that must not cancel the dashboard's value.
        watch.Clear();
        timers.FireAll();
        Assert.Equal(["Upload, 5 Mbps", "Upload, 6 Mbps"], said);
    }

    private static PluginMetric Value(string value) => new(value, MetricTone.Neutral, null, []);

    private sealed class Clock
    {
        public long Ms { get; set; } = 10_000;
    }

    private static (HeroValueWatch Watch, List<string> Said, FakeTimers Timers, Clock Clock) Watch()
    {
        var timers = new FakeTimers();
        var clock = new Clock();
        var announcer = new MetricAnnouncer(timers, () => clock.Ms);
        var said = new List<string>();
        announcer.Announce += said.Add;
        return (new HeroValueWatch(announcer), said, timers, clock);
    }
}
