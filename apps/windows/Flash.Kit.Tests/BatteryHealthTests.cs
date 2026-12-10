using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class BatteryHealthTests
{
    private sealed class FakeBatteryDriver : IBatteryHealthDriver
    {
        public BatteryReading NextReading { get; set; } = BatteryReading.DesktopAcPower();
        public bool ThrowOnRead { get; set; }

        public BatteryReading ReadBattery()
        {
            if (ThrowOnRead)
            {
                throw new InvalidOperationException("Battery driver unavailable");
            }
            return NextReading;
        }
    }

    private sealed class FakeBatteryHost : IBatteryHealthHost
    {
        public bool PollingActive { get; private set; }
        public int RenderCount { get; private set; }
        public List<(int Current, int Target)> Alerts { get; } = [];

        public void SetPollingActive(bool active) => PollingActive = active;
        public void RenderHud() => RenderCount++;
        public void NotifyTargetReached(int currentPercent, int targetPercent) => Alerts.Add((currentPercent, targetPercent));
    }

    [Fact]
    public void Classifies_battery_health_thresholds_and_desktop_no_battery()
    {
        Assert.Equal(BatteryHealthCondition.Normal, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 100));
        Assert.Equal(BatteryHealthCondition.Normal, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 80));
        Assert.Equal(BatteryHealthCondition.Fair, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 79));
        Assert.Equal(BatteryHealthCondition.Fair, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 60));
        Assert.Equal(BatteryHealthCondition.ServiceRecommended, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 59));
        Assert.Equal(BatteryHealthCondition.ServiceRecommended, BatteryReading.ClassifyCondition(hasBattery: true, maxCapacityPercent: 30));
        Assert.Equal(BatteryHealthCondition.DesktopNoBattery, BatteryReading.ClassifyCondition(hasBattery: false, maxCapacityPercent: 95));

        var desktop = BatteryReading.DesktopAcPower();
        Assert.False(desktop.HasBattery);
        Assert.Equal(BatteryHealthCondition.DesktopNoBattery, desktop.Condition);
        Assert.Equal("AC Power - No Internal Battery", desktop.ConditionLabel);
    }

    [Fact]
    public void Charge_target_triggers_once_respects_hysteresis_and_resets_on_unplug()
    {
        var store = new InMemoryBatteryHealthStore();
        var model = new BatteryHealthModel(store);
        var host = new FakeBatteryHost();
        var driver = new FakeBatteryDriver();

        model.SetChargeTarget(BatteryChargeTarget.Pct80, host);
        Assert.True(model.ShouldPoll);
        Assert.True(host.PollingActive);

        // Below target: no alert
        driver.NextReading = MakeLaptopReading(pct: 75, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.False(model.TargetReachedAlertActive);
        Assert.Empty(host.Alerts);

        // Crosses 80%: fires ONCE
        driver.NextReading = MakeLaptopReading(pct: 80, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.True(model.TargetReachedAlertActive);
        Assert.Single(host.Alerts);
        Assert.Equal((80, 80), host.Alerts[0]);

        // Subsequent polls at 81% and 78% (within hysteresis band > 77%): NO spam
        driver.NextReading = MakeLaptopReading(pct: 81, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        driver.NextReading = MakeLaptopReading(pct: 78, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.Single(host.Alerts);

        // Drops to 77% (<= 80 - 3): re-arms hysteresis
        driver.NextReading = MakeLaptopReading(pct: 77, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.False(model.TargetReachedAlertActive);

        // Crosses 80% again: fires a second time
        driver.NextReading = MakeLaptopReading(pct: 82, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.Equal(2, host.Alerts.Count);

        // Unplugging resets alert and re-arms immediately
        driver.NextReading = MakeLaptopReading(pct: 82, charging: false, pluggedIn: false);
        model.Refresh(driver, host);
        Assert.False(model.TargetReachedAlertActive);

        // Plugging back in at 82% fires again
        driver.NextReading = MakeLaptopReading(pct: 82, charging: true, pluggedIn: true);
        model.Refresh(driver, host);
        Assert.Equal(3, host.Alerts.Count);
    }

    [Fact]
    public void Atomic_json_store_roundtrips_and_preserves_corrupt_files()
    {
        var dir = Path.Combine(Path.GetTempPath(), "flash-battery-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "battery-health.json");
            var store = new FileBatteryHealthStore(path);

            Assert.Equal(BatteryChargeTarget.Off, store.Load().ChargeTarget);

            store.Save(new BatteryHealthConfig(BatteryChargeTarget.Pct85));
            Assert.Equal(BatteryChargeTarget.Pct85, store.Load().ChargeTarget);

            // Corrupt file is preserved with .corrupt suffix and falls back to Off
            File.WriteAllText(path, "{ broken json !!!");
            Assert.Equal(BatteryChargeTarget.Off, store.Load().ChargeTarget);
            Assert.True(File.Exists(path + ".corrupt"));
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch
            {
                // Ignore temp cleanup errors.
            }
        }
    }

    [Fact]
    public void Hidden_and_off_has_zero_polling_desktop_degrades_privacy_logs_clean_and_shortcut_conflict_free()
    {
        var model = new BatteryHealthModel(new InMemoryBatteryHealthStore());
        var host = new FakeBatteryHost();
        var driver = new FakeBatteryDriver { ThrowOnRead = true };

        // Hidden + Target Off => 0 polling
        Assert.False(model.IsVisible);
        Assert.Equal(BatteryChargeTarget.Off, model.Config.ChargeTarget);
        Assert.False(model.ShouldPoll);
        Assert.False(host.PollingActive);

        // Driver exception degrades cleanly to Desktop AC Power
        model.Refresh(driver, host);
        Assert.False(model.Reading.HasBattery);
        Assert.Equal("AC Power - No Internal Battery", model.FormatSummary());
        Assert.False(host.PollingActive);

        // Show turns polling on; Hide with Off turns polling off
        model.Show(host);
        Assert.True(host.PollingActive);
        model.Hide(host);
        Assert.False(host.PollingActive);

        // Privacy-safe log line: counts & flags only, never serial numbers or hardware IDs
        var logLine = model.FormatLogLine();
        Assert.Contains("battery_health", logLine, StringComparison.Ordinal);
        Assert.Contains("hasBattery=False", logLine, StringComparison.Ordinal);
        Assert.Contains("target=0", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("serial", logLine, StringComparison.OrdinalIgnoreCase);

        // Shutdown stops polling
        model.SetChargeTarget(BatteryChargeTarget.Pct80, host);
        Assert.True(host.PollingActive);
        model.Shutdown(host);
        Assert.False(model.IsVisible);
        Assert.False(host.PollingActive);

        // Actions & conflict-free Ctrl+Alt+E shortcut
        var actions = BatteryHealthAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(BatteryHealthActionKind.ToggleHud, BatteryHealthAction.Match(actions[0]));
        Assert.Equal(BatteryHealthActionKind.RefreshNow, BatteryHealthAction.Match(actions[1]));
        Assert.Equal(BatteryHealthActionKind.SetTarget80, BatteryHealthAction.Match(actions[2]));
        Assert.Equal(BatteryHealthActionKind.DisableTarget, BatteryHealthAction.Match(actions[3]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('E', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            VideoToolsAction.ToggleShortcut,
            BluetoothHudAction.ToggleShortcut,
            AutoThemeAction.CreateRowActions()[0].Shortcut,
            AmbientNoiseAction.CreateRowActions()[0].Shortcut,
            QuickChecklistAction.CreateRowActions()[0].Shortcut,
            WorldClockAction.CreateRowActions()[0].Shortcut,
            ScreenDrawAction.CreateRowActions()[0].Shortcut,
            TeleprompterAction.CreateRowActions()[0].Shortcut,
            BreakCurtainAction.CreateRowActions()[0].Shortcut,
            CleanKeyboardAction.CreateRowActions()[0].Shortcut,
        };
        Assert.DoesNotContain(toggleShortcut, otherShortcuts);
    }

    private static BatteryReading MakeLaptopReading(int pct, bool charging, bool pluggedIn) => new(
        HasBattery: true,
        CurrentPercent: pct,
        IsCharging: charging,
        IsPluggedIn: pluggedIn,
        MaxCapacityPercent: 92,
        DesignCapacityMwh: 70_000,
        FullChargeCapacityMwh: 64_400,
        Watts: charging ? 42.5 : -12.0,
        MinutesRemaining: 120);
}
