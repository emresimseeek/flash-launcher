using Flash.Kit.Display;

namespace Flash.Kit.Tests;

/// <summary>Monitor Brightness over DDC/CI: VCP 0x10 scaling, the quick percent presets and steps, Sync All, and
/// one failing monitor never stopping the others.</summary>
public sealed class MonitorBrightnessDdcTests
{
    private sealed class FakeMonitors(params MonitorDisplayInfo[] displays) : IMonitorBrightnessDriver
    {
        public Dictionary<string, int> Applied { get; } = new(StringComparer.Ordinal);
        public HashSet<string> Refuse { get; } = new(StringComparer.Ordinal);
        public HashSet<string> Throw { get; } = new(StringComparer.Ordinal);
        public List<string> Calls { get; } = [];
        public int Clears { get; private set; }

        public IReadOnlyList<MonitorDisplayInfo> EnumerateDisplays() => displays;

        public bool ApplyBrightness(MonitorDisplayInfo display, int brightnessPercent)
        {
            Calls.Add(display.DisplayKey);
            if (Throw.Contains(display.DisplayKey))
            {
                throw new InvalidOperationException("monitor stopped answering");
            }
            if (Refuse.Contains(display.DisplayKey))
            {
                return false;
            }
            Applied[display.DisplayKey] = brightnessPercent;
            return true;
        }

        public void ClearAllDimmers() => Clears++;
    }

    private static MonitorDisplayInfo Display(int n, bool primary = false, MonitorBrightnessBackend backend = MonitorBrightnessBackend.HardwareDdc, int percent = 80) =>
        new($"display-{n}", n, primary, backend, percent, (n - 1) * 1920, 0, 1920, 1080);

    private static (MonitorBrightnessModel Model, FakeMonitors Driver) Opened(bool syncAll, params MonitorDisplayInfo[] displays)
    {
        var store = new InMemoryMonitorBrightnessStore(MonitorBrightnessConfig.Default() with { SyncAll = syncAll });
        var model = new MonitorBrightnessModel(store);
        var driver = new FakeMonitors(displays);
        model.Open(driver);
        driver.Calls.Clear();
        return (model, driver);
    }

    [Theory]
    [InlineData(0u, 100u, 0)]
    [InlineData(50u, 100u, 50)]
    [InlineData(100u, 100u, 100)]
    [InlineData(150u, 100u, 100)]
    [InlineData(32u, 64u, 50)]
    [InlineData(1u, 255u, 0)]
    [InlineData(128u, 255u, 50)]
    [InlineData(255u, 255u, 100)]
    public void VcpRepliesScaleToPercentAgainstTheMonitorsMaximum(uint current, uint maximum, int percent) =>
        Assert.Equal(percent, DdcVcp.ToPercent(current, maximum));

    [Fact]
    public void AMonitorWithoutARangeHasNoPercent() => Assert.Null(DdcVcp.ToPercent(10, 0));

    [Theory]
    [InlineData(25, 100u, 25u)]
    [InlineData(50, 255u, 128u)]
    [InlineData(75, 64u, 48u)]
    [InlineData(100, 255u, 255u)]
    [InlineData(-10, 100u, 0u)]
    [InlineData(140, 100u, 100u)]
    [InlineData(50, 0u, 0u)]
    public void PercentsScaleToRawVcpValuesAndClamp(int percent, uint maximum, uint raw) =>
        Assert.Equal(raw, DdcVcp.ToRaw(percent, maximum));

    [Fact]
    public void TheVcpCodeIsLuminance() => Assert.Equal(0x10, DdcVcp.BrightnessCode);

    [Fact]
    public void QuickPresetsAreTheFourQuarters() => Assert.Equal([25, 50, 75, 100], MonitorBrightnessMetrics.QuickPercents);

    [Fact]
    public void APresetSetsOnlyTheSelectedDisplayWithoutSync()
    {
        var (model, driver) = Opened(false, Display(1, primary: true), Display(2));
        model.MoveSelection(1);
        Assert.True(model.ApplyPercent(50, driver));
        Assert.Equal(["display-2"], driver.Calls);
        Assert.Equal(50, model.Displays[1].BrightnessPercent);
        Assert.Equal(80, model.Displays[0].BrightnessPercent);
        Assert.Equal("percent_50", model.LastAction);
    }

    [Fact]
    public void APresetReachesEveryDisplayWithSyncAll()
    {
        var (model, driver) = Opened(true, Display(1, primary: true), Display(2), Display(3, backend: MonitorBrightnessBackend.Dimmer, percent: 100));
        Assert.True(model.ApplyPercent(75, driver));
        Assert.Equal(3, driver.Calls.Count);
        Assert.All(model.Displays, d => Assert.Equal(75, d.BrightnessPercent));
    }

    [Theory]
    [InlineData(0, 25)]
    [InlineData(10, 25)]
    [InlineData(100, 100)]
    [InlineData(250, 100)]
    public void PresetsClampToTheBlackoutSafeRange(int asked, int applied)
    {
        var (model, driver) = Opened(false, Display(1, primary: true));
        Assert.True(model.ApplyPercent(asked, driver));
        Assert.Equal(applied, driver.Applied["display-1"]);
    }

    [Fact]
    public void StepsMoveByTheDefaultStepAndStopAtTheBounds()
    {
        var (model, driver) = Opened(false, Display(1, primary: true, percent: 97));
        Assert.True(model.Step(1, driver));
        Assert.Equal(100, model.Displays[0].BrightnessPercent);
        Assert.Equal("step_up", model.LastAction);
        Assert.True(model.Step(-3, driver));
        Assert.Equal(95, model.Displays[0].BrightnessPercent);
        Assert.Equal("step_down", model.LastAction);
        Assert.False(model.Step(0, driver));

        var (low, lowDriver) = Opened(false, Display(1, primary: true, percent: 27));
        Assert.True(low.Step(-1, lowDriver));
        Assert.Equal(25, low.Displays[0].BrightnessPercent);
    }

    [Fact]
    public void StepsFollowSyncAll()
    {
        var (model, driver) = Opened(true, Display(1, primary: true, percent: 60), Display(2, percent: 40));
        Assert.True(model.Step(1, driver));
        // Sync All takes the selected display's level to every display.
        Assert.All(model.Displays, d => Assert.Equal(65, d.BrightnessPercent));
    }

    [Fact]
    public void OneFailingMonitorNeverStopsTheOthers()
    {
        var (model, driver) = Opened(true, Display(1, primary: true), Display(2), Display(3));
        driver.Throw.Add("display-1");
        driver.Refuse.Add("display-2");

        Assert.True(model.ApplyPercent(50, driver));
        Assert.Equal(["display-1", "display-2", "display-3"], driver.Calls);
        Assert.Equal(80, model.Displays[0].BrightnessPercent);
        Assert.Equal(80, model.Displays[1].BrightnessPercent);
        Assert.Equal(50, model.Displays[2].BrightnessPercent);
    }

    [Fact]
    public void EveryMonitorFailingReportsFailureAndKeepsTheLevels()
    {
        var (model, driver) = Opened(true, Display(1, primary: true), Display(2));
        driver.Throw.Add("display-1");
        driver.Throw.Add("display-2");
        Assert.False(model.ApplyPercent(25, driver));
        Assert.All(model.Displays, d => Assert.Equal(80, d.BrightnessPercent));
    }

    [Fact]
    public void ResetGoesOnPastAThrowingMonitor()
    {
        var (model, driver) = Opened(false, Display(1, primary: true, percent: 40), Display(2, percent: 40));
        driver.Throw.Add("display-1");
        Assert.True(model.ResetAll(driver));
        Assert.Equal(100, driver.Applied["display-2"]);
        Assert.Equal(1, driver.Clears);
    }

    [Fact]
    public void NoDisplaysMeansNothingToApply()
    {
        var (model, driver) = Opened(true);
        Assert.False(model.ApplyPercent(50, driver));
        Assert.False(model.Step(1, driver));
    }
}
