using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class BluetoothHudTests
{
    private sealed class FakeBluetoothDriver : IBluetoothAudioDriver
    {
        public bool IsAvailable { get; set; } = true;
        public bool ThrowOnRefresh { get; set; }
        public string? StatusMessage { get; set; }
        public List<BluetoothDeviceInfo> Devices { get; } = [];
        public List<string> ConnectedCalls { get; } = [];
        public List<string> DisconnectedCalls { get; } = [];
        public int RefreshCount { get; private set; }

        public Task<BluetoothScanResult> RefreshAsync(CancellationToken ct = default)
        {
            RefreshCount++;
            if (ThrowOnRefresh)
            {
                throw new InvalidOperationException("No Bluetooth adapter");
            }
            return Task.FromResult(new BluetoothScanResult(IsAvailable, Devices.ToList(), StatusMessage));
        }

        public Task<bool> ConnectAsync(string deviceId, CancellationToken ct = default)
        {
            ConnectedCalls.Add(deviceId);
            return Task.FromResult(true);
        }

        public Task<bool> DisconnectAsync(string deviceId, CancellationToken ct = default)
        {
            DisconnectedCalls.Add(deviceId);
            return Task.FromResult(true);
        }
    }

    private sealed class FakeBluetoothHost : IBluetoothHudHost
    {
        public bool PollingActive { get; private set; }
        public int RenderCount { get; private set; }

        public void SetPollingActive(bool active) => PollingActive = active;
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public void Classifies_audio_and_peripheral_devices_deterministically()
    {
        Assert.Equal(BluetoothDeviceKind.Headphones, BluetoothHudModel.ClassifyDevice("Sony WH-1000XM5"));
        Assert.Equal(BluetoothDeviceKind.Headphones, BluetoothHudModel.ClassifyDevice("Alex's AirPods Max"));
        Assert.Equal(BluetoothDeviceKind.Earbuds, BluetoothHudModel.ClassifyDevice("AirPods Pro (2nd Gen)"));
        Assert.Equal(BluetoothDeviceKind.Earbuds, BluetoothHudModel.ClassifyDevice("Galaxy Buds2 Pro"));
        Assert.Equal(BluetoothDeviceKind.Speaker, BluetoothHudModel.ClassifyDevice("JBL Flip 6"));
        Assert.Equal(BluetoothDeviceKind.Keyboard, BluetoothHudModel.ClassifyDevice("Keychron K3 Pro"));
        Assert.Equal(BluetoothDeviceKind.Mouse, BluetoothHudModel.ClassifyDevice("Logitech MX Master 3S"));
        Assert.Equal(BluetoothDeviceKind.Other, BluetoothHudModel.ClassifyDevice("Custom BLE Sensor"));
    }

    [Fact]
    public void Sorts_connected_audio_first_clamps_battery_and_filters()
    {
        var raw = new[]
        {
            new BluetoothDeviceInfo("id-mouse", "MX Master 3S", BluetoothDeviceKind.Mouse, IsConnected: true, IsPaired: true, BatteryPercent: 140),
            new BluetoothDeviceInfo("id-off-hp", "Sony WH-1000XM5", BluetoothDeviceKind.Headphones, IsConnected: false, IsPaired: true, BatteryPercent: -5),
            new BluetoothDeviceInfo("id-on-eb", "AirPods Pro", BluetoothDeviceKind.Earbuds, IsConnected: true, IsPaired: true, BatteryPercent: 18),
            new BluetoothDeviceInfo("id-on-hp", "Bose QC45", BluetoothDeviceKind.Headphones, IsConnected: true, IsPaired: true, BatteryPercent: 85),
            new BluetoothDeviceInfo("id-other", "BLE Tag", BluetoothDeviceKind.Other, IsConnected: false, IsPaired: true, BatteryPercent: null),
        };

        var sorted = BluetoothHudModel.SortDevices(raw);
        Assert.Equal(["id-on-hp", "id-on-eb", "id-mouse", "id-off-hp", "id-other"], sorted.Select(d => d.Id).ToArray());

        // Battery clamping & badge formatting
        Assert.Equal(85, sorted[0].BatteryPercent);
        Assert.False(sorted[0].IsLowBattery);
        Assert.Equal("85%", sorted[0].FormatBatteryBadge());

        Assert.Equal(18, sorted[1].BatteryPercent);
        Assert.True(sorted[1].IsLowBattery);
        Assert.Equal("Low 18%", sorted[1].FormatBatteryBadge());

        Assert.Equal(100, sorted[2].BatteryPercent);
        Assert.False(sorted[2].IsLowBattery);

        Assert.Equal(0, sorted[3].BatteryPercent);
        Assert.True(sorted[3].IsLowBattery);
        Assert.Equal("Low 0%", sorted[3].FormatBatteryBadge());

        Assert.Null(sorted[4].BatteryPercent);
        Assert.False(sorted[4].IsLowBattery);
        Assert.Equal("--", sorted[4].FormatBatteryBadge());

        // Filtering
        Assert.Equal(5, BluetoothHudModel.FilterDevices(sorted, BluetoothDeviceFilter.All).Count);
        Assert.Equal(["id-on-hp", "id-on-eb", "id-off-hp"], BluetoothHudModel.FilterDevices(sorted, BluetoothDeviceFilter.Audio).Select(d => d.Id).ToArray());
        Assert.Equal(["id-on-hp", "id-on-eb", "id-mouse"], BluetoothHudModel.FilterDevices(sorted, BluetoothDeviceFilter.Connected).Select(d => d.Id).ToArray());
    }

    [Fact]
    public async Task Connect_disconnect_and_privacy_safe_logging_never_leak_names_or_macs()
    {
        var model = new BluetoothHudModel();
        var host = new FakeBluetoothHost();
        var driver = new FakeBluetoothDriver();
        driver.Devices.Add(new BluetoothDeviceInfo(
            Id: "Bluetooth#BluetoothAA:BB:CC:DD:EE:FF-11:22:33:44:55:66",
            DisplayName: "Secret Executive AirPods Pro",
            Kind: BluetoothDeviceKind.Earbuds,
            IsConnected: false,
            IsPaired: true,
            BatteryPercent: 15));

        model.Show(host);
        Assert.True(host.PollingActive);

        var ct = TestContext.Current.CancellationToken;
        await model.RefreshAsync(driver, host, ct);
        Assert.True(model.IsAvailable);
        Assert.Single(model.AllDevices);
        Assert.Equal(0, model.ConnectedCount);
        Assert.Equal(1, model.LowBatteryCount);

        var connected = await model.ToggleConnectionAsync(driver.Devices[0].Id, driver, host, ct);
        Assert.True(connected);
        Assert.Single(driver.ConnectedCalls);
        Assert.Equal(1, model.ConnectedCount);

        var disconnected = await model.ToggleConnectionAsync(driver.Devices[0].Id, driver, host, ct);
        Assert.True(disconnected);
        Assert.Single(driver.DisconnectedCalls);
        Assert.Equal(0, model.ConnectedCount);

        // Negative privacy check: logs and summaries must never contain device names, IDs, or MACs.
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("bt_hud", logLine, StringComparison.Ordinal);
        Assert.Contains("total=1", logLine, StringComparison.Ordinal);
        Assert.Contains("lowBattery=1", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("Secret Executive", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("AirPods", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("AA:BB:CC", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("11:22:33", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("Secret Executive", summary, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("AA:BB:CC", summary, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task Hidden_has_zero_polling_unavailable_degrades_gracefully_and_shortcut_is_conflict_free()
    {
        var model = new BluetoothHudModel();
        var host = new FakeBluetoothHost();
        var driver = new FakeBluetoothDriver { ThrowOnRefresh = true };

        // Initially hidden: 0 polling, 0 scans.
        Assert.False(model.IsVisible);
        Assert.False(host.PollingActive);
        Assert.Equal(0, driver.RefreshCount);

        // Unavailable Bluetooth radio degrades cleanly without throwing.
        await model.RefreshAsync(driver, host, TestContext.Current.CancellationToken);
        Assert.False(model.IsAvailable);
        Assert.Empty(model.AllDevices);
        Assert.Equal("Bluetooth unavailable", model.FormatSummary());

        // Show -> Hide -> Shutdown stops polling cleanly.
        model.Show(host);
        Assert.True(host.PollingActive);
        model.Hide(host);
        Assert.False(host.PollingActive);
        model.Shutdown(host);
        Assert.False(model.IsVisible);
        Assert.False(host.PollingActive);

        // Action mapping & conflict-free Ctrl+Alt+U shortcut.
        var actions = BluetoothHudAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(BluetoothHudActionKind.ToggleHud, BluetoothHudAction.Match(actions[0]));
        Assert.Equal(BluetoothHudActionKind.RefreshDevices, BluetoothHudAction.Match(actions[1]));
        Assert.Equal(BluetoothHudActionKind.FilterAudio, BluetoothHudAction.Match(actions[2]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('U', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            new Shortcut('B', Primary: true, Shift: false, Alt: true),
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
