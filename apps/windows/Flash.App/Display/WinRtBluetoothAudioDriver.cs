using System.Collections.Concurrent;
using Flash.Kit.Display;
using Windows.Devices.Bluetooth;
using Windows.Devices.Enumeration;
using Windows.Media.Audio;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT Bluetooth device enumeration, battery property reader, and audio connection driver.
/// All calls execute off the UI thread and degrade gracefully when no Bluetooth radio is present.
/// Zero hand-written P/Invoke and zero reflection.
/// </summary>
internal sealed partial class WinRtBluetoothAudioDriver : IBluetoothAudioDriver, IDisposable
{
    private const string PropIsConnected = "System.Devices.Aep.IsConnected";
    private const string PropIsPaired = "System.Devices.Aep.IsPaired";
    private const string PropLeConnectable = "System.Devices.Aep.Bluetooth.Le.IsConnectable";
    private const string PropCategory = "System.Devices.Aep.Category";
    private const string PropAepBattery = "System.Devices.Aep.BatteryPercentage";
    private const string PropPnpBattery = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

    private static readonly string[] _requestedProperties =
    [
        PropIsConnected,
        PropIsPaired,
        PropLeConnectable,
        PropCategory,
        PropAepBattery,
        PropPnpBattery,
    ];

    private readonly ConcurrentDictionary<string, AudioPlaybackConnection> _connections = new(StringComparer.Ordinal);
    private bool _disposed;

    /// <inheritdoc />
    public Task<BluetoothScanResult> RefreshAsync(CancellationToken ct = default) =>
        Task.Run(() => ScanPairedDevicesAsync(ct), ct);

    /// <inheritdoc />
    public Task<bool> ConnectAsync(string deviceId, CancellationToken ct = default) =>
        Task.Run(() => ConnectInternalAsync(deviceId, ct), ct);

    /// <inheritdoc />
    public Task<bool> DisconnectAsync(string deviceId, CancellationToken ct = default) =>
        Task.Run(() => DisconnectInternalAsync(deviceId, ct), ct);

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        foreach (var entry in _connections)
        {
            try
            {
                entry.Value.Dispose();
            }
            catch
            {
                // Ignore disposal races on shutdown.
            }
        }
        _connections.Clear();
    }

    private async Task<BluetoothScanResult> ScanPairedDevicesAsync(CancellationToken ct)
    {
        if (_disposed || ct.IsCancellationRequested)
        {
            return new BluetoothScanResult(IsAvailable: false, Devices: [], StatusMessage: "Bluetooth unavailable");
        }

        try
        {
            var adapter = await BluetoothAdapter.GetDefaultAsync().AsTask(ct).ConfigureAwait(false);
            if (adapter is null)
            {
                return new BluetoothScanResult(IsAvailable: false, Devices: [], StatusMessage: "Bluetooth unavailable");
            }

            var merged = new Dictionary<string, BluetoothDeviceInfo>(StringComparer.Ordinal);
            await CollectBySelectorAsync(
                BluetoothDevice.GetDeviceSelectorFromPairingState(true),
                merged,
                ct).ConfigureAwait(false);
            await CollectBySelectorAsync(
                BluetoothLEDevice.GetDeviceSelectorFromPairingState(true),
                merged,
                ct).ConfigureAwait(false);

            return new BluetoothScanResult(
                IsAvailable: true,
                Devices: merged.Values.ToList(),
                StatusMessage: null);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return new BluetoothScanResult(IsAvailable: false, Devices: [], StatusMessage: "Bluetooth unavailable");
        }
    }

    private static async Task CollectBySelectorAsync(
        string selector,
        Dictionary<string, BluetoothDeviceInfo> merged,
        CancellationToken ct)
    {
        try
        {
            var found = await DeviceInformation
                .FindAllAsync(selector, _requestedProperties, DeviceInformationKind.AssociationEndpoint)
                .AsTask(ct)
                .ConfigureAwait(false);

            for (var i = 0; i < found.Count; i++)
            {
                ct.ThrowIfCancellationRequested();
                var item = found[i];
                if (string.IsNullOrWhiteSpace(item.Id))
                {
                    continue;
                }
                var name = string.IsNullOrWhiteSpace(item.Name) ? "Bluetooth Device" : item.Name.Trim();
                var isConnected = ReadBoolProperty(item.Properties, PropIsConnected);
                var isPaired = ReadBoolProperty(item.Properties, PropIsPaired, fallback: true);
                var categoryHint = ReadStringProperty(item.Properties, PropCategory);
                var battery = ReadBatteryPercent(item.Properties);
                var kind = BluetoothHudModel.ClassifyDevice(name, categoryHint);

                var info = new BluetoothDeviceInfo(
                    Id: item.Id,
                    DisplayName: name,
                    Kind: kind,
                    IsConnected: isConnected,
                    IsPaired: isPaired,
                    BatteryPercent: BluetoothDeviceInfo.ClampBattery(battery));

                if (merged.TryGetValue(item.Id, out var existing))
                {
                    merged[item.Id] = existing with
                    {
                        IsConnected = existing.IsConnected || info.IsConnected,
                        BatteryPercent = existing.BatteryPercent ?? info.BatteryPercent,
                        Kind = existing.Kind == BluetoothDeviceKind.Other ? info.Kind : existing.Kind,
                    };
                }
                else
                {
                    merged[item.Id] = info;
                }
            }
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            // Individual selector failure should not block the other selector.
        }
    }

    private async Task<bool> ConnectInternalAsync(string deviceId, CancellationToken ct)
    {
        if (_disposed || string.IsNullOrWhiteSpace(deviceId))
        {
            return false;
        }

        try
        {
            var selector = AudioPlaybackConnection.GetDeviceSelector();
            var audioEndpoints = await DeviceInformation.FindAllAsync(selector).AsTask(ct).ConfigureAwait(false);
            var targetId = audioEndpoints
                .Select(e => e.Id)
                .FirstOrDefault(id => id.Contains(deviceId, StringComparison.OrdinalIgnoreCase))
                ?? deviceId;

            if (AudioPlaybackConnection.TryCreateFromId(targetId) is { } conn)
            {
                await conn.StartAsync().AsTask(ct).ConfigureAwait(false);
                var openResult = await conn.OpenAsync().AsTask(ct).ConfigureAwait(false);
                if (openResult.Status == AudioPlaybackConnectionOpenResultStatus.Success)
                {
                    if (_connections.TryRemove(deviceId, out var previous))
                    {
                        previous.Dispose();
                    }
                    _connections[deviceId] = conn;
                    return true;
                }
                conn.Dispose();
            }
        }
        catch (OperationCanceledException)
        {
            return false;
        }
        catch
        {
            // Fall through to Bluetooth Settings fallback below.
        }

        return await OpenBluetoothSettingsFallbackAsync(ct).ConfigureAwait(false);
    }

    private async Task<bool> DisconnectInternalAsync(string deviceId, CancellationToken ct)
    {
        if (_disposed || string.IsNullOrWhiteSpace(deviceId))
        {
            return false;
        }

        if (_connections.TryRemove(deviceId, out var existing))
        {
            try
            {
                existing.Dispose();
                return true;
            }
            catch
            {
                // Fall through to settings fallback if disposal failed.
            }
        }

        return await OpenBluetoothSettingsFallbackAsync(ct).ConfigureAwait(false);
    }

    private static async Task<bool> OpenBluetoothSettingsFallbackAsync(CancellationToken ct)
    {
        try
        {
            return await Windows.System.Launcher
                .LaunchUriAsync(new Uri("ms-settings:bluetooth"))
                .AsTask(ct)
                .ConfigureAwait(false);
        }
        catch
        {
            return false;
        }
    }

    private static bool ReadBoolProperty(IReadOnlyDictionary<string, object> props, string key, bool fallback = false)
    {
        if (props.TryGetValue(key, out var raw) && raw is bool b)
        {
            return b;
        }
        return fallback;
    }

    private static string? ReadStringProperty(IReadOnlyDictionary<string, object> props, string key)
    {
        if (!props.TryGetValue(key, out var raw) || raw is null)
        {
            return null;
        }
        if (raw is string s)
        {
            return s;
        }
        if (raw is string[] arr && arr.Length > 0)
        {
            return string.Join(' ', arr);
        }
        return null;
    }

    private static int? ReadBatteryPercent(IReadOnlyDictionary<string, object> props) =>
        TryExtractInt(props, PropPnpBattery) ?? TryExtractInt(props, PropAepBattery);

    private static int? TryExtractInt(IReadOnlyDictionary<string, object> props, string key)
    {
        if (!props.TryGetValue(key, out var raw) || raw is null)
        {
            return null;
        }
        return raw switch
        {
            byte b => b,
            sbyte sb => sb,
            short s => s,
            ushort us => us,
            int i => i,
            uint ui => (int)Math.Min(ui, 100u),
            long l => (int)Math.Clamp(l, 0L, 100L),
            ulong ul => (int)Math.Min(ul, 100ul),
            double d => (int)Math.Round(d),
            float f => (int)Math.Round(f),
            _ => null,
        };
    }
}
