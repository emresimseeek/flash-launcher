using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class MonitorTests
{
    [Fact]
    public void MonitorIpBluetoothAndWifiFeedsRoundTrip()
    {
        using var scratch = new Scratch("cs-monitor");
        var blocks = new System.Collections.Concurrent.BlockingCollection<ResultBlock>();
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = scratch.Path,
            OnEvent = ev =>
            {
                if (ev is ResultsEvent re)
                {
                    blocks.Add(re.Block);
                }
            },
            Features = CoreFeatures.Monitor | CoreFeatures.IpAddresses | CoreFeatures.Bluetooth | CoreFeatures.Wifi
        });

        core.SetMonitorSample(new MonitorSample(
            TakenAtNs: 1_000_000_000,
            CpuBusyTicks: 100,
            CpuTotalTicks: 1000,
            MemoryTotalBytes: 16UL * 1024 * 1024 * 1024,
            MemoryUsedBytes: 8UL * 1024 * 1024 * 1024,
            Flags: MonitorFlags.HasDisk | MonitorFlags.HasBattery,
            DiskTotalBytes: 500_000_000_000,
            DiskAvailableBytes: 200_000_000_000,
            CpuCount: 8,
            BatteryPercent: 80,
            BatteryMinutes: 120,
            DiskName: "System"));

        var ct = TestContext.Current.CancellationToken;
        core.Search("", SearchScope.Monitor);
        using (var block = blocks.Take(ct))
        {
            Assert.Equal(5, block.Count);
        }

        core.ClearMonitor();
        core.Search("", SearchScope.Monitor);
        using (var block = blocks.Take(ct))
        {
            Assert.Equal(0, block.Count);
        }

        core.SetIpAddresses([
            new IpAddressRecord([192, 168, 1, 23], 4, IpAddressFlags.Primary, "Wi-Fi", "en0"),
        ]);
        core.Search("", SearchScope.IpAddresses);
        using (var block = blocks.Take(ct))
        {
            Assert.Equal(1, block.Count);
            Assert.Equal("192.168.1.23", block.Record(0).Title);
        }

        var radioOn = new RadioStatus(RadioPower.On, RadioAccess.Allowed);
        core.SetBluetoothDevices(radioOn, [
            new BluetoothDeviceRecord("aa-bb-cc-dd-ee-ff", "AirPods Pro", 1000, 0x04, 0x06, BluetoothDeviceFlags.Connected),
        ]);
        core.Search("", SearchScope.Bluetooth);
        using (var block = blocks.Take(ct))
        {
            Assert.Equal(1, block.Count);
            Assert.Equal("AirPods Pro", block.Record(0).Title);
        }

        core.SetWifiNetworks(radioOn, [
            new WifiNetworkRecord("Home", -55, WifiBands.Band5GHz, WifiNetworkFlags.Current, 866),
        ]);
        core.Search("", SearchScope.Wifi);
        using (var block = blocks.Take(ct))
        {
            Assert.Equal(2, block.Count);
        }
    }
}
