using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class FloatingTimerTests
{
    [Fact]
    public void CountdownTickPauseExtendAndSingleCompletion_AreDriftFree()
    {
        var driver = new FakeDriver();
        var model = new FloatingTimerModel();

        model.ConfigureCountdown(60, "Focus 1m", nowMs: 1_000, autoStart: true, driver);
        Assert.Equal(FloatingTimerState.Running, model.State);
        Assert.True(driver.Ticking);
        Assert.Equal("01:00 \u00B7 Focus 1m", model.FormatStatus());

        model.Tick(11_000, driver);
        Assert.Equal(50_000, model.RemainingMs);
        Assert.Equal("00:50", model.FormatReadout());
        Assert.False(model.JustCompleted);

        model.Pause(16_000, driver);
        Assert.Equal(FloatingTimerState.Paused, model.State);
        Assert.False(driver.Ticking);
        Assert.Equal(45_000, model.RemainingMs);

        // Ticking while paused does not drift or advance time.
        model.Tick(99_000, driver);
        Assert.Equal(45_000, model.RemainingMs);

        // Extend by +1m (+60s) and +5m (+300s).
        model.Extend(60, driver);
        Assert.Equal(105_000, model.RemainingMs);
        model.Extend(300, driver);
        Assert.Equal(405_000, model.RemainingMs);
        Assert.Equal("06:45", model.FormatReadout());

        // Resume and complete: JustCompleted fires exactly once.
        model.Start(100_000, driver);
        Assert.True(driver.Ticking);
        model.Tick(505_000, driver);
        Assert.Equal(0, model.RemainingMs);
        Assert.Equal(FloatingTimerState.Completed, model.State);
        Assert.True(model.JustCompleted);
        Assert.False(driver.Ticking);
        Assert.Equal("00:00 \u00B7 Done", model.FormatStatus());

        model.Tick(506_000, driver);
        Assert.False(model.JustCompleted);
    }

    [Fact]
    public void StopwatchMode_TracksElapsedRecordsUpTo20LapsAndResets()
    {
        var driver = new FakeDriver();
        var model = new FloatingTimerModel();

        model.SwitchMode(FloatingTimerMode.Stopwatch, nowMs: 0, driver);
        Assert.Equal(FloatingTimerMode.Stopwatch, model.Mode);
        Assert.Equal(FloatingTimerState.Idle, model.State);

        model.Start(1_000, driver);
        model.Tick(73_400, driver);
        Assert.Equal("01:12.4", model.FormatReadout());

        for (var i = 0; i < 25; i++)
        {
            _ = model.RecordLap(driver);
        }
        Assert.Equal(FloatingTimerMetrics.MaxLaps, model.Laps.Count);
        Assert.Equal("01:12.4 \u00B7 20 laps", model.FormatStatus());

        model.Reset(driver);
        Assert.Equal(0, model.ElapsedMs);
        Assert.Empty(model.Laps);
        Assert.False(driver.Ticking);
    }

    [Fact]
    public void FormattingClampBoundsAndActions_MatchExpectedRules()
    {
        Assert.Equal(10, FloatingTimerModel.ClampCountdownSeconds(1));
        Assert.Equal(28_800, FloatingTimerModel.ClampCountdownSeconds(99_999));

        Assert.Equal("00:00", FloatingTimerModel.FormatClock(0));
        Assert.Equal("24:59", FloatingTimerModel.FormatClock(1_499_000));
        Assert.Equal("1:05:00", FloatingTimerModel.FormatClock(3_900_000));
        Assert.Equal("1:05:00.5", FloatingTimerModel.FormatClock(3_900_500, includeTenths: true));

        var bounds = FloatingTimerModel.TopRightBounds(new FloatingTimerBounds(0, 0, 1920, 1080), 1.0);
        Assert.Equal(1460, bounds.X);
        Assert.Equal(20, bounds.Y);
        Assert.Equal(440, bounds.Width);
        Assert.Equal(56, bounds.Height);

        var actions = FloatingTimerAction.CreateRowActions();
        Assert.Equal(6, actions.Count);
        Assert.Equal(FloatingTimerActionKind.ToggleHud, FloatingTimerAction.Match(actions[0]));
        Assert.Equal('T', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(FloatingTimerActionKind.Focus25, FloatingTimerAction.Match(actions[1]));
        Assert.Equal(FloatingTimerActionKind.Stopwatch, FloatingTimerAction.Match(actions[5]));
    }

    private sealed class FakeDriver : IFloatingTimerDriver
    {
        public bool Visible { get; private set; }

        public bool Ticking { get; private set; }

        public int Updates { get; private set; }

        public void ShowHud() => Visible = true;

        public void UpdateHud() => Updates++;

        public void HideHud() => Visible = false;

        public void SetTicking(bool active) => Ticking = active;
    }
}
