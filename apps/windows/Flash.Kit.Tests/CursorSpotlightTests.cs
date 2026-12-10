using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class CursorSpotlightTests
{
    [Fact]
    public void ClampRadiusAndBounds_HandleNegativeMultiMonitorCoordinates()
    {
        Assert.Equal(24, CursorSpotlightModel.ClampRadius(4));
        Assert.Equal(120, CursorSpotlightModel.ClampRadius(300));
        Assert.Equal(44, CursorSpotlightModel.ClampRadius(44));

        var primary = CursorSpotlightModel.ComputeBounds(500, 300, 44);
        Assert.Equal(96, primary.Width);
        Assert.Equal(96, primary.Height);
        Assert.Equal(452, primary.X);
        Assert.Equal(252, primary.Y);

        var leftMonitor = CursorSpotlightModel.ComputeBounds(-1200, -400, 44);
        Assert.Equal(-1248, leftMonitor.X);
        Assert.Equal(-448, leftMonitor.Y);
        Assert.Equal(96, leftMonitor.Width);
        Assert.Equal(96, leftMonitor.Height);
    }

    [Fact]
    public void StyleCycle_CyclesThroughAllThreeStylesAndUpdatesColors()
    {
        var driver = new FakeDriver();
        var model = new CursorSpotlightModel();

        Assert.False(model.IsEnabled);
        Assert.Equal("Cursor Spotlight \u00B7 Off", model.FormatSummary());
        Assert.Equal(CursorSpotlightMetrics.ChampagneColorRef, CursorSpotlightModel.ColorRefOf(CursorSpotlightStyle.ChampagneRing));
        Assert.Equal(CursorSpotlightMetrics.AmberColorRef, CursorSpotlightModel.ColorRefOf(CursorSpotlightStyle.AmberHalo));
        Assert.Equal(CursorSpotlightMetrics.CrimsonColorRef, CursorSpotlightModel.ColorRefOf(CursorSpotlightStyle.CrimsonPointer));

        Assert.Equal(CursorSpotlightStyle.AmberHalo, model.CycleStyle(driver, 200, 150));
        Assert.True(model.IsEnabled);
        Assert.Equal("Cursor Spotlight \u00B7 44px \u00B7 Amber", model.FormatSummary());
        Assert.Equal(CursorSpotlightMetrics.AmberColorRef, driver.LastColorRef);

        Assert.Equal(CursorSpotlightStyle.CrimsonPointer, model.CycleStyle(driver, 200, 150));
        Assert.Equal("Cursor Spotlight \u00B7 44px \u00B7 Crimson", model.FormatSummary());
        Assert.Equal(CursorSpotlightMetrics.CrimsonColorRef, driver.LastColorRef);

        Assert.Equal(CursorSpotlightStyle.ChampagneRing, model.CycleStyle(driver, 200, 150));
        Assert.Equal("Cursor Spotlight \u00B7 44px \u00B7 Champagne", model.FormatSummary());
        Assert.Equal(CursorSpotlightMetrics.ChampagneColorRef, driver.LastColorRef);
    }

    [Fact]
    public void ToggleMoveResizeAndShutdown_ManageDriverLifecycleCleanly()
    {
        var driver = new FakeDriver();
        var model = new CursorSpotlightModel();

        Assert.False(model.UpdateCursorPosition(100, 100, driver));
        Assert.Equal(0, driver.MoveCalls);

        Assert.True(model.Toggle(driver, 100, 200));
        Assert.True(model.IsEnabled);
        Assert.Equal(1, driver.ShowCalls);

        Assert.True(model.UpdateCursorPosition(140, 260, driver));
        Assert.Equal(1, driver.MoveCalls);
        Assert.False(model.UpdateCursorPosition(140, 260, driver));
        Assert.Equal(1, driver.MoveCalls);

        Assert.Equal(56, model.StepRadius(CursorSpotlightMetrics.RadiusStepPx, driver, 140, 260));
        Assert.Equal(2, driver.ShowCalls);

        Assert.False(model.Toggle(driver, 140, 260));
        Assert.False(model.IsEnabled);
        Assert.Equal(1, driver.DestroyCalls);

        Assert.True(model.Enable(driver, -300, 50));
        model.Shutdown(driver);
        Assert.False(model.IsEnabled);
        Assert.Equal(2, driver.DestroyCalls);
    }

    [Fact]
    public void Actions_ExposeShortcutAndMatches()
    {
        var actions = CursorSpotlightAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(CursorSpotlightActionKind.Toggle, CursorSpotlightAction.Match(actions[0]));
        Assert.Equal('H', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(CursorSpotlightActionKind.CycleStyle, CursorSpotlightAction.Match(actions[1]));
        Assert.Equal(CursorSpotlightActionKind.IncreaseRadius, CursorSpotlightAction.Match(actions[2]));
        Assert.Equal(CursorSpotlightActionKind.DecreaseRadius, CursorSpotlightAction.Match(actions[3]));
    }

    private sealed class FakeDriver : ICursorSpotlightDriver
    {
        public int ShowCalls { get; private set; }

        public int MoveCalls { get; private set; }

        public int DestroyCalls { get; private set; }

        public uint LastColorRef { get; private set; }

        public bool ShowOrUpdate(CursorSpotlightBounds bounds, uint ringColorRef, int strokePx, byte alphaByte)
        {
            ShowCalls++;
            LastColorRef = ringColorRef;
            return true;
        }

        public bool MoveTo(int x, int y)
        {
            MoveCalls++;
            return true;
        }

        public void DestroyOverlay() => DestroyCalls++;
    }
}
