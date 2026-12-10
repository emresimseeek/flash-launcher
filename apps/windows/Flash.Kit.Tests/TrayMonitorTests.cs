using Flash.Kit.SystemMonitor;

namespace Flash.Kit.Tests;

public sealed class TrayMonitorTests
{
    private sealed class FakePresenter : ITrayMonitorPresenter
    {
        public bool IsVisible { get; private set; }
        public bool TimerRunning { get; private set; }
        public string LastText { get; private set; } = string.Empty;
        public bool LastHighLoad { get; private set; }
        public int UpdateCalls { get; private set; }

        public void Show(string text, bool isHighLoad)
        {
            IsVisible = true;
            LastText = text;
            LastHighLoad = isHighLoad;
        }

        public void Update(string text, bool isHighLoad)
        {
            UpdateCalls++;
            LastText = text;
            LastHighLoad = isHighLoad;
        }

        public void Hide() => IsVisible = false;

        public void StartTimer() => TimerRunning = true;

        public void StopTimer() => TimerRunning = false;
    }

    [Fact]
    public void Snapshot_FormatsAllFourModesWithInvariantCulture()
    {
        var used = (ulong)(19.8 * 1_073_741_824.0);
        var total = 32UL * 1_073_741_824UL;
        var down = (ulong)(1.2 * 1_048_576.0);
        var up = 120UL * 1024UL;
        var snap = new TrayMonitorSnapshot(14.2, 61.9, used, total, down, up);

        Assert.False(snap.IsHighLoad);
        Assert.Equal("CPU 14% \u00B7 RAM 62%", snap.Format(TrayMonitorMode.Compact));
        Assert.Equal("CPU 14%", snap.Format(TrayMonitorMode.CpuOnly));
        Assert.Equal("RAM 62% (19.8/32.0 GB)", snap.Format(TrayMonitorMode.MemoryOnly));
        Assert.Equal("CPU 14% \u00B7 RAM 62% \u00B7 \u21931.2 M/s \u2191120 K/s", snap.Format(TrayMonitorMode.Full));
    }

    [Fact]
    public void HighLoadThreshold_FlagsAtOrAbove85Percent()
    {
        Assert.False(new TrayMonitorSnapshot(84.9, 84.9, 0, 0).IsHighLoad);
        Assert.True(new TrayMonitorSnapshot(85.0, 10.0, 0, 0).IsHighLoad);
        Assert.True(new TrayMonitorSnapshot(10.0, 85.0, 0, 0).IsHighLoad);
        Assert.False(new TrayMonitorSnapshot(double.NaN, double.PositiveInfinity, 0, 0).IsHighLoad);
    }

    [Fact]
    public void ComputeCpuPercent_HandlesNormalZeroAndWrapDeltas()
    {
        // 75 idle, 100 kernel (includes idle), 200 user => total=300, busy=225 => 75%.
        Assert.Equal(75.0, TrayMonitorSnapshot.ComputeCpuPercent(100, 200, 300, 175, 300, 500), precision: 4);

        // Zero delta => 0%.
        Assert.Equal(0.0, TrayMonitorSnapshot.ComputeCpuPercent(100, 200, 300, 100, 200, 300));

        // 100% idle => 0%.
        Assert.Equal(0.0, TrayMonitorSnapshot.ComputeCpuPercent(100, 200, 300, 200, 300, 300));

        // Counter wrap / invalid ordering => 0% safely.
        Assert.Equal(0.0, TrayMonitorSnapshot.ComputeCpuPercent(200, 200, 300, 100, 250, 350));
    }

    [Fact]
    public void FormatRate_FormatsBytesToGigabytes()
    {
        Assert.Equal("512 B/s", TrayMonitorSnapshot.FormatRate(512UL));
        Assert.Equal("12.5 K/s", TrayMonitorSnapshot.FormatRate(12_800UL));
        Assert.Equal("250 K/s", TrayMonitorSnapshot.FormatRate(256_000UL));
        Assert.Equal("2.5 M/s", TrayMonitorSnapshot.FormatRate(2_621_440UL));
        Assert.Equal("1.5 G/s", TrayMonitorSnapshot.FormatRate(1_610_612_736UL));
    }

    [Fact]
    public void ModelLifecycle_RunsZeroTimersWhenDisabledAndUpdatesOnToggleAndCycle()
    {
        var presenter = new FakePresenter();
        var model = new TrayMonitorModel();
        var initial = new TrayMonitorSnapshot(20.0, 50.0, 16UL * 1_073_741_824UL, 32UL * 1_073_741_824UL);

        Assert.False(model.IsEnabled);
        Assert.False(presenter.TimerRunning);

        // Samples ingested while disabled never start timer or push UI updates.
        model.IngestSample(initial, presenter);
        Assert.Equal(0, presenter.UpdateCalls);
        Assert.False(presenter.TimerRunning);

        // Toggle on shows pill and starts timer.
        Assert.True(model.Toggle(presenter, initial));
        Assert.True(model.IsEnabled);
        Assert.True(presenter.IsVisible);
        Assert.True(presenter.TimerRunning);
        Assert.Equal("CPU 20% \u00B7 RAM 50%", presenter.LastText);

        // Mode cycle updates visible text.
        Assert.Equal(TrayMonitorMode.CpuOnly, model.CycleMode(presenter));
        Assert.Equal("CPU 20%", presenter.LastText);
        Assert.Equal(TrayMonitorMode.MemoryOnly, model.CycleMode(presenter));
        Assert.Equal("RAM 50% (16.0/32.0 GB)", presenter.LastText);
        Assert.Equal(TrayMonitorMode.Full, model.CycleMode(presenter));
        Assert.Equal(TrayMonitorMode.Compact, model.CycleMode(presenter));

        // High-load sample updates presenter flag.
        model.IngestSample(new TrayMonitorSnapshot(92.0, 60.0, 0, 0), presenter);
        Assert.True(presenter.LastHighLoad);

        // Toggle off stops timer and hides pill immediately.
        Assert.False(model.Toggle(presenter));
        Assert.False(model.IsEnabled);
        Assert.False(presenter.IsVisible);
        Assert.False(presenter.TimerRunning);

        var action = TrayMonitorAction.CreateRowAction();
        Assert.True(TrayMonitorAction.IsMatch(action));
        Assert.Equal("Mini System Monitor", action.Title);
    }
}
