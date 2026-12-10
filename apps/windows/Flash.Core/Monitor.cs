using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Flags describing optional fields and power state in <see cref="MonitorSample"/>.</summary>
[Flags]
public enum MonitorFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Startup volume fields are populated.</summary>
    HasDisk = NativeMethods.FLASH_MONITOR_FLAG_HAS_DISK,
    /// <summary>Internal battery is present.</summary>
    HasBattery = NativeMethods.FLASH_MONITOR_FLAG_HAS_BATTERY,
    /// <summary>Running on external AC power.</summary>
    OnPower = NativeMethods.FLASH_MONITOR_FLAG_ON_POWER,
    /// <summary>Battery is charging.</summary>
    Charging = NativeMethods.FLASH_MONITOR_FLAG_CHARGING,
    /// <summary>Battery is fully charged.</summary>
    Charged = NativeMethods.FLASH_MONITOR_FLAG_CHARGED,
}

/// <summary>One raw System Monitor sample passed to <see cref="Core.SetMonitorSample"/>.</summary>
public sealed record MonitorSample(
    ulong TakenAtNs,
    ulong CpuBusyTicks,
    ulong CpuTotalTicks,
    ulong MemoryTotalBytes,
    ulong MemoryUsedBytes,
    MonitorFlags Flags = MonitorFlags.None,
    ulong DiskTotalBytes = 0,
    ulong DiskAvailableBytes = 0,
    ulong NetReceivedBytes = 0,
    ulong NetSentBytes = 0,
    uint CpuCount = 1,
    uint BatteryPercent = 0,
    int BatteryMinutes = -1,
    string DiskName = "");

/// <summary>Flags on an <see cref="IpAddressRecord"/>.</summary>
[Flags]
public enum IpAddressFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Address belongs to the primary default-route interface.</summary>
    Primary = NativeMethods.FLASH_IP_ADDRESS_FLAG_PRIMARY,
    /// <summary>Record is the default router rather than a local interface address.</summary>
    Router = NativeMethods.FLASH_IP_ADDRESS_FLAG_ROUTER,
}

/// <summary>One IP address or default router record passed to <see cref="Core.SetIpAddresses"/>.</summary>
public sealed record IpAddressRecord(
    byte[] Address,
    uint Family,
    IpAddressFlags Flags = IpAddressFlags.None,
    string Label = "",
    string InterfaceId = "");

/// <summary>Radio power state (<c>FlashRadioPower</c>).</summary>
public enum RadioPower : uint
{
    /// <summary>Unknown or clearing the scope.</summary>
    Unknown = 0,
    /// <summary>Radio is powered on.</summary>
    On = 1,
    /// <summary>Radio is powered off.</summary>
    Off = 2,
    /// <summary>No such radio is present.</summary>
    Unavailable = 3,
}

/// <summary>OS permission state (<c>FlashRadioAccess</c>).</summary>
public enum RadioAccess : uint
{
    /// <summary>Unknown permission state.</summary>
    Unknown = 0,
    /// <summary>Allowed.</summary>
    Allowed = 1,
    /// <summary>Not yet requested.</summary>
    NotDetermined = 2,
    /// <summary>Denied or restricted.</summary>
    Denied = 3,
    /// <summary>System-wide Location Services are off.</summary>
    ServicesOff = 4,
}

/// <summary>Combined radio power and permission state.</summary>
public readonly record struct RadioStatus(
    RadioPower Power = RadioPower.Unknown,
    RadioAccess Access = RadioAccess.Unknown);

/// <summary>Flags on a <see cref="BluetoothDeviceRecord"/>.</summary>
[Flags]
public enum BluetoothDeviceFlags : uint
{
    /// <summary>Not connected.</summary>
    None = 0,
    /// <summary>Baseband connection is active.</summary>
    Connected = NativeMethods.FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTED,
    /// <summary>Connect in progress.</summary>
    Connecting = NativeMethods.FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTING,
    /// <summary>Disconnect in progress.</summary>
    Disconnecting = NativeMethods.FLASH_BLUETOOTH_DEVICE_FLAG_DISCONNECTING,
}

/// <summary>One paired Bluetooth device passed to <see cref="Core.SetBluetoothDevices"/>.</summary>
public sealed record BluetoothDeviceRecord(
    string Address,
    string Name = "",
    long LastUsedSeconds = 0,
    uint ClassMajor = 0,
    uint ClassMinor = 0,
    BluetoothDeviceFlags Flags = BluetoothDeviceFlags.None);

/// <summary>Wi-Fi frequency band bits.</summary>
[Flags]
public enum WifiBands : uint
{
    /// <summary>Unknown band.</summary>
    None = 0,
    /// <summary>2.4 GHz.</summary>
    Band2GHz = NativeMethods.FLASH_WIFI_BAND_2GHZ,
    /// <summary>5 GHz.</summary>
    Band5GHz = NativeMethods.FLASH_WIFI_BAND_5GHZ,
    /// <summary>6 GHz.</summary>
    Band6GHz = NativeMethods.FLASH_WIFI_BAND_6GHZ,
}

/// <summary>Flags on a <see cref="WifiNetworkRecord"/>.</summary>
[Flags]
public enum WifiNetworkFlags : uint
{
    /// <summary>Open nearby network.</summary>
    None = 0,
    /// <summary>Currently joined network.</summary>
    Current = NativeMethods.FLASH_WIFI_NETWORK_FLAG_CURRENT,
    /// <summary>Remembered network.</summary>
    Known = NativeMethods.FLASH_WIFI_NETWORK_FLAG_KNOWN,
    /// <summary>Secured network.</summary>
    Secured = NativeMethods.FLASH_WIFI_NETWORK_FLAG_SECURED,
    /// <summary>Join in progress.</summary>
    Joining = NativeMethods.FLASH_WIFI_NETWORK_FLAG_JOINING,
}

/// <summary>One Wi-Fi network record passed to <see cref="Core.SetWifiNetworks"/>.</summary>
public sealed record WifiNetworkRecord(
    string Ssid,
    int RssiDbm = 0,
    WifiBands Bands = WifiBands.None,
    WifiNetworkFlags Flags = WifiNetworkFlags.None,
    uint TransmitRateMbps = 0);

public sealed partial class Core
{
    /// <summary>Feeds one raw System Monitor sample into the core.</summary>
    public unsafe void SetMonitorSample(MonitorSample sample)
    {
        ArgumentNullException.ThrowIfNull(sample);
        var nameBytes = Encoding.UTF8.GetBytes(sample.DiskName ?? string.Empty);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* namePtr = nameBytes)
        {
            var raw = new FlashMonitorSample
            {
                struct_size = (uint)sizeof(FlashMonitorSample),
                flags = (uint)sample.Flags,
                taken_at_ns = sample.TakenAtNs,
                cpu_busy_ticks = sample.CpuBusyTicks,
                cpu_total_ticks = sample.CpuTotalTicks,
                memory_total_bytes = sample.MemoryTotalBytes,
                memory_used_bytes = sample.MemoryUsedBytes,
                disk_total_bytes = sample.DiskTotalBytes,
                disk_available_bytes = sample.DiskAvailableBytes,
                net_received_bytes = sample.NetReceivedBytes,
                net_sent_bytes = sample.NetSentBytes,
                cpu_count = sample.CpuCount,
                battery_percent = sample.BatteryPercent,
                battery_minutes = sample.BatteryMinutes,
                reserved_zero = 0,
                disk_name = new FlashStr { ptr = nameBytes.Length > 0 ? namePtr : null, len = (nuint)nameBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_monitor_sample_set(lease.Raw, &raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Drops kept System Monitor samples without posting any event.</summary>
    public unsafe void ClearMonitor()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_monitor_clear(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Replaces the held IP Address snapshot.</summary>
    public unsafe void SetIpAddresses(IReadOnlyList<IpAddressRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        FlashError* error = null;
        FlashStatus status;
        if (records.Count == 0)
        {
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_ip_addresses_set(lease.Raw, null, 0, (nuint)sizeof(FlashIpAddressRecord), &error);
            }
            FlashException.Check(status, error);
            return;
        }
        var pool = new List<byte>();
        var spans = new (int LabelOff, int LabelLen, int IdOff, int IdLen)[records.Count];
        for (int i = 0; i < records.Count; i++)
        {
            var r = records[i];
            int lOff = pool.Count;
            var lb = Encoding.UTF8.GetBytes(r.Label ?? string.Empty);
            pool.AddRange(lb);
            int idOff = pool.Count;
            var idb = Encoding.UTF8.GetBytes(r.InterfaceId ?? string.Empty);
            pool.AddRange(idb);
            spans[i] = (lOff, lb.Length, idOff, idb.Length);
        }
        var poolArr = pool.Count > 0 ? pool.ToArray() : new byte[1];
        var raw = new FlashIpAddressRecord[records.Count];
        fixed (byte* basePtr = poolArr)
        {
            for (int i = 0; i < records.Count; i++)
            {
                var r = records[i];
                var rec = new FlashIpAddressRecord
                {
                    family = r.Family,
                    flags = (uint)r.Flags,
                    label = new FlashStr { ptr = spans[i].LabelLen > 0 ? basePtr + spans[i].LabelOff : null, len = (nuint)spans[i].LabelLen },
                    interface_id = new FlashStr { ptr = spans[i].IdLen > 0 ? basePtr + spans[i].IdOff : null, len = (nuint)spans[i].IdLen },
                };
                int n = Math.Min(16, r.Address?.Length ?? 0);
                for (int b = 0; b < n; b++)
                {
                    rec.address[b] = r.Address![b];
                }
                raw[i] = rec;
            }
            fixed (FlashIpAddressRecord* rawPtr = raw)
            {
                using var lease = Acquire();
                status = NativeMethods.flash_ip_addresses_set(
                    lease.Raw, rawPtr, (nuint)raw.Length, (nuint)sizeof(FlashIpAddressRecord), &error);
            }
        }
        FlashException.Check(status, error);
    }

    /// <summary>Replaces the held Bluetooth Devices snapshot and radio status.</summary>
    public unsafe void SetBluetoothDevices(RadioStatus radioStatus, IReadOnlyList<BluetoothDeviceRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var rawStatus = new FlashRadioStatus
        {
            struct_size = (uint)sizeof(FlashRadioStatus),
            power = (uint)radioStatus.Power,
            access = (uint)radioStatus.Access,
        };
        FlashError* error = null;
        FlashStatus status;
        if (records.Count == 0)
        {
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_bluetooth_devices_set(
                    lease.Raw, &rawStatus, null, 0, (nuint)sizeof(FlashBluetoothDeviceRecord), &error);
            }
            FlashException.Check(status, error);
            return;
        }
        var pool = new List<byte>();
        var spans = new (int AddrOff, int AddrLen, int NameOff, int NameLen)[records.Count];
        for (int i = 0; i < records.Count; i++)
        {
            var r = records[i];
            int aOff = pool.Count;
            var ab = Encoding.UTF8.GetBytes(r.Address ?? string.Empty);
            pool.AddRange(ab);
            int nOff = pool.Count;
            var nb = Encoding.UTF8.GetBytes(r.Name ?? string.Empty);
            pool.AddRange(nb);
            spans[i] = (aOff, ab.Length, nOff, nb.Length);
        }
        var poolArr = pool.Count > 0 ? pool.ToArray() : new byte[1];
        var raw = new FlashBluetoothDeviceRecord[records.Count];
        fixed (byte* basePtr = poolArr)
        {
            for (int i = 0; i < records.Count; i++)
            {
                var r = records[i];
                raw[i] = new FlashBluetoothDeviceRecord
                {
                    address = new FlashStr { ptr = spans[i].AddrLen > 0 ? basePtr + spans[i].AddrOff : null, len = (nuint)spans[i].AddrLen },
                    name = new FlashStr { ptr = spans[i].NameLen > 0 ? basePtr + spans[i].NameOff : null, len = (nuint)spans[i].NameLen },
                    last_used_s = r.LastUsedSeconds,
                    class_major = r.ClassMajor,
                    class_minor = r.ClassMinor,
                    flags = (uint)r.Flags,
                    reserved_zero = 0,
                };
            }
            fixed (FlashBluetoothDeviceRecord* rawPtr = raw)
            {
                using var lease = Acquire();
                status = NativeMethods.flash_bluetooth_devices_set(
                    lease.Raw, &rawStatus, rawPtr, (nuint)raw.Length, (nuint)sizeof(FlashBluetoothDeviceRecord), &error);
            }
        }
        FlashException.Check(status, error);
    }

    /// <summary>Replaces the held Wi-Fi networks snapshot and radio status.</summary>
    public unsafe void SetWifiNetworks(RadioStatus radioStatus, IReadOnlyList<WifiNetworkRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var rawStatus = new FlashRadioStatus
        {
            struct_size = (uint)sizeof(FlashRadioStatus),
            power = (uint)radioStatus.Power,
            access = (uint)radioStatus.Access,
        };
        FlashError* error = null;
        FlashStatus status;
        if (records.Count == 0)
        {
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_wifi_networks_set(
                    lease.Raw, &rawStatus, null, 0, (nuint)sizeof(FlashWifiNetworkRecord), &error);
            }
            FlashException.Check(status, error);
            return;
        }
        var pool = new List<byte>();
        var spans = new (int Off, int Len)[records.Count];
        for (int i = 0; i < records.Count; i++)
        {
            int off = pool.Count;
            var sb = Encoding.UTF8.GetBytes(records[i].Ssid ?? string.Empty);
            pool.AddRange(sb);
            spans[i] = (off, sb.Length);
        }
        var poolArr = pool.Count > 0 ? pool.ToArray() : new byte[1];
        var raw = new FlashWifiNetworkRecord[records.Count];
        fixed (byte* basePtr = poolArr)
        {
            for (int i = 0; i < records.Count; i++)
            {
                var r = records[i];
                raw[i] = new FlashWifiNetworkRecord
                {
                    ssid = new FlashStr { ptr = spans[i].Len > 0 ? basePtr + spans[i].Off : null, len = (nuint)spans[i].Len },
                    rssi_dbm = r.RssiDbm,
                    bands = (uint)r.Bands,
                    flags = (uint)r.Flags,
                    transmit_rate_mbps = r.TransmitRateMbps,
                };
            }
            fixed (FlashWifiNetworkRecord* rawPtr = raw)
            {
                using var lease = Acquire();
                status = NativeMethods.flash_wifi_networks_set(
                    lease.Raw, &rawStatus, rawPtr, (nuint)raw.Length, (nuint)sizeof(FlashWifiNetworkRecord), &error);
            }
        }
        FlashException.Check(status, error);
    }
}
