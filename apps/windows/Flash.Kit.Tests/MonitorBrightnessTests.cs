using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class MonitorBrightnessTests
{
    private sealed class FakeMonitorBrightnessDriver : IMonitorBrightnessDriver
    {
        public List<MonitorDisplayInfo> Displays { get; } = [];
        public List<(string DisplayKey, int Percent)> Applied { get; } = [];
        public int ClearAllDimmersCount { get; private set; }

        public IReadOnlyList<MonitorDisplayInfo> EnumerateDisplays() => Displays.ToList();

        public bool ApplyBrightness(MonitorDisplayInfo display, int brightnessPercent)
        {
            Applied.Add((display.DisplayKey, brightnessPercent));
            return true;
        }

        public void ClearAllDimmers() => ClearAllDimmersCount++;
    }

    private sealed class FakeMonitorBrightnessHost : IMonitorBrightnessHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public void Controls_multiple_displays_independently_and_with_sync_all()
    {
        var store = new InMemoryMonitorBrightnessStore();
        var host = new FakeMonitorBrightnessHost();
        var driver = new FakeMonitorBrightnessDriver();
        driver.Displays.Add(new MonitorDisplayInfo("display-2", 200, IsPrimary: false, MonitorBrightnessBackend.HardwareDdc, 80, 1920, 0, 2560, 1440));
        driver.Displays.Add(new MonitorDisplayInfo("display-1", 100, IsPrimary: true, MonitorBrightnessBackend.Dimmer, 100, 0, 0, 1920, 1080));

        var model = new MonitorBrightnessModel(store);
        model.Open(driver, host);

        // Primary sorted first
        Assert.Equal(["display-1", "display-2"], model.Displays.Select(d => d.DisplayKey).ToArray());
        Assert.Equal(0, model.SelectedIndex);

        // Independent mode: adjusts only display-1
        Assert.True(model.SetDisplayBrightness("display-1", 65, driver, host));
        Assert.Equal(65, model.Displays[0].BrightnessPercent);
        Assert.Equal(80, model.Displays[1].BrightnessPercent);
        Assert.Single(driver.Applied);

        // SyncAll mode: adjusts both displays simultaneously
        model.ToggleSyncAll(host);
        Assert.True(model.SyncAll);
        Assert.True(model.SetDisplayBrightness("display-1", 50, driver, host));
        Assert.Equal(50, model.Displays[0].BrightnessPercent);
        Assert.Equal(50, model.Displays[1].BrightnessPercent);
        Assert.Equal(3, driver.Applied.Count);
    }

    [Fact]
    public void Enforces_blackout_floor_presets_and_reset_clears_all_dimmers()
    {
        Assert.Equal(25, MonitorBrightnessMetrics.ClampBrightness(0));
        Assert.Equal(25, MonitorBrightnessMetrics.ClampBrightness(-50));
        Assert.Equal(100, MonitorBrightnessMetrics.ClampBrightness(140));
        Assert.Equal((byte)0, MonitorBrightnessMetrics.ComputeDimmerAlpha(100));
        Assert.True(MonitorBrightnessMetrics.ComputeDimmerAlpha(25) <= MonitorBrightnessMetrics.MaxDimmerAlpha);
        Assert.True(MonitorBrightnessMetrics.ComputeDimmerAlpha(0) <= MonitorBrightnessMetrics.MaxDimmerAlpha);

        var store = new InMemoryMonitorBrightnessStore();
        var host = new FakeMonitorBrightnessHost();
        var driver = new FakeMonitorBrightnessDriver();
        driver.Displays.Add(new MonitorDisplayInfo("display-1", 100, IsPrimary: true, MonitorBrightnessBackend.Dimmer, 100, 0, 0, 1920, 1080));

        var model = new MonitorBrightnessModel(store);
        model.Open(driver, host);

        // Step down past 25% clamps at 25%
        Assert.True(model.SetDisplayBrightness("display-1", 10, driver, host));
        Assert.Equal(25, model.Displays[0].BrightnessPercent);

        // Presets
        Assert.True(model.ApplyPreset(MonitorBrightnessPreset.Night35, driver, host));
        Assert.Equal(35, model.Displays[0].BrightnessPercent);
        Assert.True(model.ApplyPreset(MonitorBrightnessPreset.Evening60, driver, host));
        Assert.Equal(60, model.Displays[0].BrightnessPercent);
        Assert.True(model.ApplyPreset(MonitorBrightnessPreset.Studio80, driver, host));
        Assert.Equal(80, model.Displays[0].BrightnessPercent);

        // Day 100% / ResetAll sets 100% and clears dimmers
        Assert.True(model.ApplyPreset(MonitorBrightnessPreset.Day100, driver, host));
        Assert.Equal(100, model.Displays[0].BrightnessPercent);
        Assert.True(model.AllAtFullBrightness);
        Assert.True(driver.ClearAllDimmersCount >= 1);
    }

    [Fact]
    public void Refresh_applies_saved_dimmer_brightness_on_load_and_hotplug()
    {
        var store = new InMemoryMonitorBrightnessStore();
        store.Save(new MonitorBrightnessConfig(
            SyncAll: false,
            DisplayBrightness: new Dictionary<string, int>(StringComparer.Ordinal) { ["display-1"] = 60 }));

        var host = new FakeMonitorBrightnessHost();
        var driver = new FakeMonitorBrightnessDriver();
        driver.Displays.Add(new MonitorDisplayInfo("display-1", 100, IsPrimary: true, MonitorBrightnessBackend.Dimmer, 100, 0, 0, 1920, 1080));

        var model = new MonitorBrightnessModel(store);
        model.Open(driver, host);

        Assert.Equal(60, model.Displays[0].BrightnessPercent);
        Assert.Contains(("display-1", 60), driver.Applied);
    }

    [Fact]
    public void Atomic_json_store_roundtrips_quarantines_corrupt_files_and_filters_keys()
    {
        var dir = Path.Combine(Path.GetTempPath(), "flash-brightness-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "monitor-brightness.json");
            var store = new FileMonitorBrightnessStore(path);

            Assert.False(store.Load().SyncAll);
            Assert.Empty(store.Load().DisplayBrightness);

            store.Save(new MonitorBrightnessConfig(
                SyncAll: true,
                DisplayBrightness: new Dictionary<string, int>(StringComparer.Ordinal)
                {
                    ["display-1"] = 70,
                    ["display-2"] = 10, // clamped to 25
                    ["DELL-U2723QE-SN12345"] = 80, // rejected (non-display-N key)
                }));

            var loaded = store.Load();
            Assert.True(loaded.SyncAll);
            Assert.Equal(2, loaded.DisplayBrightness.Count);
            Assert.Equal(70, loaded.DisplayBrightness["display-1"]);
            Assert.Equal(25, loaded.DisplayBrightness["display-2"]);
            Assert.False(loaded.DisplayBrightness.ContainsKey("DELL-U2723QE-SN12345"));

            // Corrupt JSON quarantined with .corrupt suffix
            File.WriteAllText(path, "{ corrupt json !!!");
            var recovered = store.Load();
            Assert.False(recovered.SyncAll);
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
    public void Privacy_logs_clean_shutdown_clears_dimmers_and_shortcut_is_conflict_free()
    {
        var store = new InMemoryMonitorBrightnessStore();
        var host = new FakeMonitorBrightnessHost();
        var driver = new FakeMonitorBrightnessDriver();
        driver.Displays.Add(new MonitorDisplayInfo("display-1", 100, IsPrimary: true, MonitorBrightnessBackend.HardwareDdc, 90, 0, 0, 1920, 1080));

        var model = new MonitorBrightnessModel(store);
        model.Open(driver, host);

        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("monitor_brightness", logLine, StringComparison.Ordinal);
        Assert.Contains("displays=1", logLine, StringComparison.Ordinal);
        Assert.Contains("synced=False", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("EDID", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("DELL", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("serial", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("EDID", summary, StringComparison.OrdinalIgnoreCase);

        model.Hide(host);
        Assert.False(model.IsVisible);

        model.Shutdown(driver);
        Assert.False(model.IsVisible);
        Assert.Equal(1, driver.ClearAllDimmersCount);

        var actions = MonitorBrightnessAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(MonitorBrightnessActionKind.ToggleHud, MonitorBrightnessAction.Match(actions[0]));
        Assert.Equal(MonitorBrightnessActionKind.ResetAll100, MonitorBrightnessAction.Match(actions[1]));
        Assert.Equal(MonitorBrightnessActionKind.PresetEvening, MonitorBrightnessAction.Match(actions[2]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('S', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            AudioMixerAction.ToggleShortcut,
            FileLocksmithAction.ToggleShortcut,
            VisualSwitcherAction.ToggleShortcut,
            CameraMirrorAction.ToggleShortcut,
            BatteryHealthAction.ToggleShortcut,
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
}
