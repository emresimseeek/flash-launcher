using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Device classification for the Bluetooth Audio Quick-Connect and Battery HUD.</summary>
public enum BluetoothDeviceKind
{
    /// <summary>Over-ear or on-ear headphones and headsets.</summary>
    Headphones,

    /// <summary>In-ear wireless earbuds.</summary>
    Earbuds,

    /// <summary>Bluetooth speaker or soundbar.</summary>
    Speaker,

    /// <summary>Bluetooth keyboard.</summary>
    Keyboard,

    /// <summary>Bluetooth mouse or trackpad.</summary>
    Mouse,

    /// <summary>Any other paired Bluetooth device.</summary>
    Other,
}

/// <summary>Device list filter mode for the Bluetooth HUD.</summary>
public enum BluetoothDeviceFilter
{
    /// <summary>Show all paired Bluetooth devices.</summary>
    All,

    /// <summary>Show audio devices only (headphones, earbuds, speakers).</summary>
    Audio,

    /// <summary>Show currently connected devices only.</summary>
    Connected,
}

/// <summary>Actions exposed in the launcher Actions panel for the Bluetooth HUD.</summary>
public enum BluetoothHudActionKind
{
    /// <summary>Toggle the Bluetooth HUD window.</summary>
    ToggleHud,

    /// <summary>Refresh paired Bluetooth devices immediately.</summary>
    RefreshDevices,

    /// <summary>Open the HUD filtered to audio devices only.</summary>
    FilterAudio,
}

/// <summary>Sizing, timing, and battery thresholds for the Bluetooth HUD.</summary>
public static class BluetoothHudMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 380;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 440;

    /// <summary>Battery percentage at or below which a device is marked low battery.</summary>
    public const int LowBatteryThresholdPercent = 20;

    /// <summary>Background polling interval while the HUD window is visible.</summary>
    public const int VisiblePollIntervalMs = 15_000;
}

/// <summary>Immutable snapshot of a paired Bluetooth device with clamped battery percentage.</summary>
public sealed record BluetoothDeviceInfo(
    string Id,
    string DisplayName,
    BluetoothDeviceKind Kind,
    bool IsConnected,
    bool IsPaired,
    int? BatteryPercent)
{
    /// <summary>Whether this device is an audio output/headset device.</summary>
    public bool IsAudio =>
        Kind is BluetoothDeviceKind.Headphones
            or BluetoothDeviceKind.Earbuds
            or BluetoothDeviceKind.Speaker;

    /// <summary>Whether battery is reported and at or below the low-battery threshold (20%).</summary>
    public bool IsLowBattery =>
        BatteryPercent is <= BluetoothHudMetrics.LowBatteryThresholdPercent;

    /// <summary>Formats the battery badge for HUD display ("85%", "Low 15%", or "--").</summary>
    public string FormatBatteryBadge()
    {
        if (BatteryPercent is not { } pct)
        {
            return "--";
        }
        return IsLowBattery
            ? string.Format(CultureInfo.InvariantCulture, "Low {0}%", pct)
            : string.Format(CultureInfo.InvariantCulture, "{0}%", pct);
    }

    /// <summary>Returns a short human-readable kind label for HUD rows.</summary>
    public string KindLabel => Kind switch
    {
        BluetoothDeviceKind.Headphones => "Headphones",
        BluetoothDeviceKind.Earbuds => "Earbuds",
        BluetoothDeviceKind.Speaker => "Speaker",
        BluetoothDeviceKind.Keyboard => "Keyboard",
        BluetoothDeviceKind.Mouse => "Mouse",
        _ => "Device",
    };

    /// <summary>Clamps raw battery readings into 0..100 when present.</summary>
    public static int? ClampBattery(int? raw) =>
        raw is { } v ? Math.Clamp(v, 0, 100) : null;
}

/// <summary>Result returned by <see cref="IBluetoothAudioDriver.RefreshAsync"/>.</summary>
public sealed record BluetoothScanResult(
    bool IsAvailable,
    IReadOnlyList<BluetoothDeviceInfo> Devices,
    string? StatusMessage = null);

/// <summary>Platform Bluetooth enumeration and connection driver.</summary>
public interface IBluetoothAudioDriver
{
    /// <summary>Enumerates paired Bluetooth devices and their connection/battery states.</summary>
    Task<BluetoothScanResult> RefreshAsync(CancellationToken ct = default);

    /// <summary>Requests connection to the device with <paramref name="deviceId"/>.</summary>
    Task<bool> ConnectAsync(string deviceId, CancellationToken ct = default);

    /// <summary>Requests disconnection from the device with <paramref name="deviceId"/>.</summary>
    Task<bool> DisconnectAsync(string deviceId, CancellationToken ct = default);
}

/// <summary>Host callbacks for HUD rendering and visibility-scoped polling.</summary>
public interface IBluetoothHudHost
{
    /// <summary>Starts or stops the periodic refresh timer (active strictly while the HUD is visible).</summary>
    void SetPollingActive(bool active);

    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Bluetooth HUD.</summary>
public static class BluetoothHudAction
{
    /// <summary>Icon key for toggling the Bluetooth HUD.</summary>
    public const string ToggleIcon = "bluetooth-hud-toggle";

    /// <summary>Icon key for refreshing paired Bluetooth devices.</summary>
    public const string RefreshIcon = "bluetooth-hud-refresh";

    /// <summary>Icon key for filtering to audio devices only.</summary>
    public const string FilterAudioIcon = "bluetooth-hud-audio";

    /// <summary>Global shortcut to toggle the Bluetooth Audio HUD (Ctrl+Alt+U, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('U', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Bluetooth HUD.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Bluetooth Audio & Battery HUD",
            Footer: "Bluetooth HUD",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Refresh Bluetooth Devices",
            Footer: "Refresh Bluetooth",
            NamesFrontApp: false,
            Icon: RefreshIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Bluetooth Audio Devices Only",
            Footer: "Audio Only",
            NamesFrontApp: false,
            Icon: FilterAudioIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="BluetoothHudActionKind"/>.</summary>
    public static BluetoothHudActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => BluetoothHudActionKind.ToggleHud,
        RefreshIcon => BluetoothHudActionKind.RefreshDevices,
        FilterAudioIcon => BluetoothHudActionKind.FilterAudio,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Bluetooth Audio Quick-Connect and Battery HUD.
/// Performs deterministic device classification, sorting, filtering, and privacy-safe logging
/// (counts only; never logs device names, IDs, or MAC addresses).
/// </summary>
public sealed class BluetoothHudModel
{
    private static readonly string[] _earbudsTokens =
    [
        "airpods pro",
        "airpods",
        "earbud",
        "earphone",
        "galaxy buds",
        "pixel buds",
        "freebuds",
        "powerbeats",
        "beats fit",
        "studio buds",
        "wf-1000",
        "wf-",
        "nothing ear",
        "jabra elite",
        "buds",
    ];

    private static readonly string[] _headphonesTokens =
    [
        "airpods max",
        "headphone",
        "headset",
        "wh-1000",
        "wh-",
        "quietcomfort",
        "qc35",
        "qc45",
        "qc ultra",
        "momentum",
        "beats studio",
        "beats solo",
        "hd 4",
        "hd 5",
        "hd 6",
        "jbl tune",
        "jbl live",
        "bose nc",
        "sennheiser",
    ];

    private static readonly string[] _speakerTokens =
    [
        "speaker",
        "soundbar",
        "soundlink",
        "homepod",
        "sonos",
        "marshall",
        "megaboom",
        "wonderboom",
        "jbl flip",
        "jbl charge",
        "jbl go",
        "jbl clip",
        "jbl pulse",
        "echo dot",
        "boombox",
    ];

    private static readonly string[] _keyboardTokens =
    [
        "keyboard",
        "keychron",
        "mx keys",
        "hhkb",
        "nuphy",
        "k380",
        "k780",
    ];

    private static readonly string[] _mouseTokens =
    [
        "mouse",
        "trackpad",
        "mx master",
        "mx anywhere",
        "mx vertical",
        "deathadder",
        "g pro",
        "arc touch",
    ];

    private List<BluetoothDeviceInfo> _devices = [];

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether Bluetooth radio/enumeration is available on this machine.</summary>
    public bool IsAvailable { get; private set; } = true;

    /// <summary>Whether a scan or connect/disconnect request is currently in flight.</summary>
    public bool IsBusy { get; private set; }

    /// <summary>Active device list filter.</summary>
    public BluetoothDeviceFilter Filter { get; private set; } = BluetoothDeviceFilter.All;

    /// <summary>Optional non-PII status banner message (for example "Bluetooth unavailable").</summary>
    public string? StatusBanner { get; private set; }

    /// <summary>All known paired devices in canonical sorted order.</summary>
    public IReadOnlyList<BluetoothDeviceInfo> AllDevices => _devices;

    /// <summary>Devices matching the active <see cref="Filter"/>.</summary>
    public IReadOnlyList<BluetoothDeviceInfo> VisibleDevices => FilterDevices(_devices, Filter);

    /// <summary>Number of connected devices across all paired devices.</summary>
    public int ConnectedCount => _devices.Count(d => d.IsConnected);

    /// <summary>Number of devices currently reporting low battery (&lt;= 20%).</summary>
    public int LowBatteryCount => _devices.Count(d => d.IsLowBattery);

    /// <summary>Deterministically classifies a Bluetooth device from its display name and optional class hint.</summary>
    public static BluetoothDeviceKind ClassifyDevice(string? displayName, string? classHint = null)
    {
        var combined = string.IsNullOrWhiteSpace(classHint)
            ? (displayName ?? string.Empty)
            : string.Concat(displayName ?? string.Empty, " ", classHint);
        if (string.IsNullOrWhiteSpace(combined))
        {
            return BluetoothDeviceKind.Other;
        }

        // Check AirPods Max before generic AirPods so over-ear headphones classify accurately.
        if (ContainsAny(combined, _headphonesTokens))
        {
            return BluetoothDeviceKind.Headphones;
        }
        if (ContainsAny(combined, _earbudsTokens))
        {
            return BluetoothDeviceKind.Earbuds;
        }
        if (ContainsAny(combined, _speakerTokens))
        {
            return BluetoothDeviceKind.Speaker;
        }
        if (ContainsAny(combined, _keyboardTokens))
        {
            return BluetoothDeviceKind.Keyboard;
        }
        if (ContainsAny(combined, _mouseTokens))
        {
            return BluetoothDeviceKind.Mouse;
        }
        return BluetoothDeviceKind.Other;
    }

    /// <summary>Normalizes battery clamping and sorts devices: connected first, audio prioritized, then name.</summary>
    public static IReadOnlyList<BluetoothDeviceInfo> SortDevices(IEnumerable<BluetoothDeviceInfo> devices) =>
        devices
            .Select(d => d with { BatteryPercent = BluetoothDeviceInfo.ClampBattery(d.BatteryPercent) })
            .OrderByDescending(d => d.IsConnected)
            .ThenByDescending(d => d.IsAudio)
            .ThenBy(d => KindRank(d.Kind))
            .ThenByDescending(d => d.BatteryPercent.HasValue)
            .ThenBy(d => d.DisplayName, StringComparer.OrdinalIgnoreCase)
            .ThenBy(d => d.Id, StringComparer.Ordinal)
            .ToList();

    /// <summary>Filters a sorted device list by <paramref name="filter"/>.</summary>
    public static IReadOnlyList<BluetoothDeviceInfo> FilterDevices(
        IReadOnlyList<BluetoothDeviceInfo> devices,
        BluetoothDeviceFilter filter) => filter switch
        {
            BluetoothDeviceFilter.Audio => devices.Where(d => d.IsAudio).ToList(),
            BluetoothDeviceFilter.Connected => devices.Where(d => d.IsConnected).ToList(),
            _ => devices,
        };

    /// <summary>Marks the HUD visible and enables visibility-scoped polling.</summary>
    public void Show(IBluetoothHudHost host)
    {
        IsVisible = true;
        host.SetPollingActive(true);
        host.RenderHud();
    }

    /// <summary>Hides the HUD and immediately stops background polling (0 timers, 0 scans).</summary>
    public void Hide(IBluetoothHudHost host)
    {
        IsVisible = false;
        host.SetPollingActive(false);
        host.RenderHud();
    }

    /// <summary>Updates the active filter and refreshes the HUD view.</summary>
    public void SetFilter(BluetoothDeviceFilter filter, IBluetoothHudHost? host = null)
    {
        Filter = filter;
        host?.RenderHud();
    }

    /// <summary>Runs a refresh against <paramref name="driver"/> and updates device snapshots.</summary>
    public async Task RefreshAsync(
        IBluetoothAudioDriver driver,
        IBluetoothHudHost? host = null,
        CancellationToken ct = default)
    {
        IsBusy = true;
        host?.RenderHud();
        try
        {
            var result = await driver.RefreshAsync(ct).ConfigureAwait(false);
            IsAvailable = result.IsAvailable;
            _devices = SortDevices(result.Devices).ToList();
            StatusBanner = !result.IsAvailable
                ? (string.IsNullOrWhiteSpace(result.StatusMessage) ? "Bluetooth unavailable" : result.StatusMessage)
                : result.StatusMessage;
        }
        catch (OperationCanceledException)
        {
            // Keep existing state on cancellation.
        }
        catch
        {
            IsAvailable = false;
            _devices = [];
            StatusBanner = "Bluetooth unavailable";
        }
        finally
        {
            IsBusy = false;
            host?.RenderHud();
        }
    }

    /// <summary>Toggles connection state for the specified <paramref name="deviceId"/> and re-scans on success.</summary>
    public async Task<bool> ToggleConnectionAsync(
        string deviceId,
        IBluetoothAudioDriver driver,
        IBluetoothHudHost? host = null,
        CancellationToken ct = default)
    {
        var existing = _devices.FirstOrDefault(d => string.Equals(d.Id, deviceId, StringComparison.Ordinal));
        if (existing is null)
        {
            return false;
        }

        IsBusy = true;
        host?.RenderHud();
        try
        {
            var ok = existing.IsConnected
                ? await driver.DisconnectAsync(deviceId, ct).ConfigureAwait(false)
                : await driver.ConnectAsync(deviceId, ct).ConfigureAwait(false);
            if (!ok)
            {
                return false;
            }

            // Optimistically update before re-reading authoritative state from the driver.
            var nextConnected = !existing.IsConnected;
            _devices = SortDevices(_devices.Select(d =>
                string.Equals(d.Id, deviceId, StringComparison.Ordinal)
                    ? d with { IsConnected = nextConnected }
                    : d)).ToList();
            return true;
        }
        catch (OperationCanceledException)
        {
            return false;
        }
        catch
        {
            return false;
        }
        finally
        {
            IsBusy = false;
            host?.RenderHud();
        }
    }

    /// <summary>Shuts down the HUD cleanly, ensuring polling is disabled.</summary>
    public void Shutdown(IBluetoothHudHost? host)
    {
        IsVisible = false;
        IsBusy = false;
        host?.SetPollingActive(false);
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts only, zero device names or MACs).</summary>
    public string FormatSummary()
    {
        if (!IsAvailable)
        {
            return "Bluetooth unavailable";
        }
        if (_devices.Count == 0)
        {
            return "Bluetooth HUD: 0 paired";
        }
        return string.Format(
            CultureInfo.InvariantCulture,
            "Bluetooth HUD: {0} connected / {1} paired",
            ConnectedCount,
            _devices.Count);
    }

    /// <summary>Formats a privacy-safe log line containing counts and state flags only (never names/IDs/MACs).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "bt_hud shown={0} available={1} total={2} connected={3} lowBattery={4} filter={5}",
        IsVisible,
        IsAvailable,
        _devices.Count,
        ConnectedCount,
        LowBatteryCount,
        Filter);

    private static bool ContainsAny(string text, string[] tokens)
    {
        for (var i = 0; i < tokens.Length; i++)
        {
            if (text.Contains(tokens[i], StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }

    private static int KindRank(BluetoothDeviceKind kind) => kind switch
    {
        BluetoothDeviceKind.Headphones => 0,
        BluetoothDeviceKind.Earbuds => 1,
        BluetoothDeviceKind.Speaker => 2,
        BluetoothDeviceKind.Keyboard => 3,
        BluetoothDeviceKind.Mouse => 4,
        _ => 5,
    };
}
