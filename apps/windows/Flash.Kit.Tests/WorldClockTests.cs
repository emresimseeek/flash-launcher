using Flash.Core;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class WorldClockTests
{
    private sealed class FakeDriver : IWorldClockDriver
    {
        public int Shows { get; private set; }
        public int Updates { get; private set; }
        public int Hides { get; private set; }
        public bool Refreshing { get; private set; }

        public void ShowHud() => Shows++;

        public void UpdateHud() => Updates++;

        public void HideHud() => Hides++;

        public void SetRefreshing(bool active) => Refreshing = active;
    }

    [Fact]
    public void Evaluate_ComputesRealDstOffsetsDayDeltasAndWorkingHoursOverlap()
    {
        var model = new WorldClockModel();
        model.ApplyPreset(WorldClockPreset.EuropeUS);

        // 2026-07-15 13:00 UTC (summer DST):
        // IST (UTC+3) = 16:00, BER (UTC+2) = 15:00, LON (UTC+1) = 14:00, NYC (UTC-4) = 09:00 -> ALL in 09:00..18:00!
        var summerUtc = new DateTimeOffset(2026, 7, 15, 13, 0, 0, TimeSpan.Zero);
        var summerSnap = model.Evaluate(summerUtc);

        Assert.Equal(4, summerSnap.Cities.Count);
        Assert.Equal("16:00", summerSnap.Cities[0].FormattedTime); // IST
        Assert.Equal("15:00", summerSnap.Cities[1].FormattedTime); // BER
        Assert.Equal("14:00", summerSnap.Cities[2].FormattedTime); // LON
        Assert.Equal("09:00", summerSnap.Cities[3].FormattedTime); // NYC
        Assert.True(summerSnap.AllInWorkingHours);

        // 2026-01-15 02:00 UTC (winter standard time):
        // IST (UTC+3) = 05:00 (Jan 15), NYC (UTC-5) = 21:00 (Jan 14 -> -1d).
        var winterUtc = new DateTimeOffset(2026, 1, 15, 2, 0, 0, TimeSpan.Zero);
        var winterSnap = model.Evaluate(winterUtc);

        Assert.Equal("05:00", winterSnap.Cities[0].FormattedTime);
        Assert.Equal("", winterSnap.Cities[0].DayDeltaBadge);
        Assert.Equal("21:00", winterSnap.Cities[3].FormattedTime);
        Assert.Equal("-1d", winterSnap.Cities[3].DayDeltaBadge);
        Assert.False(winterSnap.AllInWorkingHours);

        // Istanbul + APAC at 2026-01-15 18:00 UTC:
        // IST (UTC+3) = 21:00 (Jan 15), TYO (UTC+9) = 03:00 (Jan 16 -> +1d).
        model.ApplyPreset(WorldClockPreset.IstanbulAPAC);
        var apacSnap = model.Evaluate(new DateTimeOffset(2026, 1, 15, 18, 0, 0, TimeSpan.Zero));
        Assert.Equal("+1d", apacSnap.Cities[2].DayDeltaBadge);
    }

    [Fact]
    public void Scrubber_ClampsSnapsResetsAndFormats12h24h()
    {
        var model = new WorldClockModel();
        var driver = new FakeDriver();

        Assert.Equal(-720, WorldClockModel.ClampScrubMinutes(-1_000));
        Assert.Equal(720, WorldClockModel.ClampScrubMinutes(1_000));

        Assert.Equal(90, model.SetScrubOffsetMinutes(92, driver));
        Assert.Equal("+1h 30m", model.FormatScrubBadge());

        var baseUtc = new DateTimeOffset(2026, 1, 15, 10, 0, 0, TimeSpan.Zero);
        var scrubbed = model.Evaluate(baseUtc);
        Assert.Equal("14:30", scrubbed.Cities[0].FormattedTime); // IST 13:00 + 1h30m = 14:30

        Assert.False(model.Toggle24Hour(driver));
        var snap12h = model.Evaluate(baseUtc);
        Assert.Equal("2:30 PM", snap12h.Cities[0].FormattedTime);

        model.ResetScrub(driver);
        Assert.Equal(0, model.ScrubOffsetMinutes);
        Assert.Equal("Now", model.FormatScrubBadge());
    }

    [Fact]
    public void PresetsClipboardSummaryActionsAndShutdown_WorkEndToEnd()
    {
        var model = new WorldClockModel();
        var driver = new FakeDriver();

        Assert.Equal(WorldClockPreset.EuropeUS, model.CyclePreset(driver));
        Assert.Equal(WorldClockPreset.IstanbulAPAC, model.CyclePreset(driver));
        Assert.Equal(WorldClockPreset.GlobalRemote, model.CyclePreset(driver));

        var utc = new DateTimeOffset(2026, 7, 15, 15, 0, 0, TimeSpan.Zero);
        var clip = model.FormatClipboardSummary(utc);
        Assert.Contains("World Clock (Global Remote)", clip);
        Assert.Contains("IST (Istanbul):", clip);
        Assert.Contains("NYC (New York):", clip);

        var actions = WorldClockAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(new Shortcut('G', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(WorldClockActionKind.ToggleStrip, WorldClockAction.Match(actions[0]));
        Assert.Equal(WorldClockActionKind.CopyTimes, WorldClockAction.Match(actions[1]));

        Assert.True(model.Toggle(driver));
        Assert.True(driver.Refreshing);
        model.Shutdown(driver);
        Assert.False(model.IsVisible);
        Assert.False(driver.Refreshing);
        Assert.Equal(1, driver.Hides);
    }
}
