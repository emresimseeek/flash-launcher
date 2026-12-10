using System.Globalization;
using System.Text.Json;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Battery health classification based on full-charge vs design capacity.</summary>
public enum BatteryHealthCondition
{
    /// <summary>Healthy battery (max capacity >= 80%).</summary>
    Normal,

    /// <summary>Moderately aged battery (max capacity 60%..79%).</summary>
    Fair,

    /// <summary>Degraded battery (max capacity &lt; 60%).</summary>
    ServiceRecommended,

    /// <summary>Desktop PC or system without an internal battery.</summary>
    DesktopNoBattery,
}

/// <summary>Configurable charge-target alert threshold.</summary>
public enum BatteryChargeTarget
{
    /// <summary>Charge-target alert disabled (0 background polling when HUD is hidden).</summary>
    Off = 0,

    /// <summary>Alert when charging reaches 75%.</summary>
    Pct75 = 75,

    /// <summary>Alert when charging reaches 80%.</summary>
    Pct80 = 80,

    /// <summary>Alert when charging reaches 85%.</summary>
    Pct85 = 85,

    /// <summary>Alert when charging reaches 90%.</summary>
    Pct90 = 90,
}

/// <summary>Actions exposed in the launcher Actions panel for Battery Health.</summary>
public enum BatteryHealthActionKind
{
    /// <summary>Toggle the Battery Health HUD window.</summary>
    ToggleHud,

    /// <summary>Refresh the battery reading immediately.</summary>
    RefreshNow,

    /// <summary>Enable the 80% charge-target alert.</summary>
    SetTarget80,

    /// <summary>Disable the charge-target alert.</summary>
    DisableTarget,
}

/// <summary>Sizing, timing, and health thresholds for the Battery Health HUD.</summary>
public static class BatteryHealthMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 400;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 460;

    /// <summary>Low-frequency polling interval when HUD is visible or a charge target is active.</summary>
    public const int PollIntervalMs = 60_000;

    /// <summary>Hysteresis drop (percentage points below target) required to re-arm the one-shot alert.</summary>
    public const int HysteresisDropPercent = 3;

    /// <summary>Minimum max-capacity percentage for <see cref="BatteryHealthCondition.Normal"/>.</summary>
    public const int NormalHealthMinPercent = 80;

    /// <summary>Minimum max-capacity percentage for <see cref="BatteryHealthCondition.Fair"/>.</summary>
    public const int FairHealthMinPercent = 60;
}

/// <summary>Immutable snapshot of battery charge, health, power draw, and remaining time.</summary>
public sealed record BatteryReading(
    bool HasBattery,
    int CurrentPercent,
    bool IsCharging,
    bool IsPluggedIn,
    int? MaxCapacityPercent,
    int? DesignCapacityMwh,
    int? FullChargeCapacityMwh,
    double? Watts,
    int? MinutesRemaining)
{
    /// <summary>Deterministic health classification for this reading.</summary>
    public BatteryHealthCondition Condition => ClassifyCondition(HasBattery, MaxCapacityPercent);

    /// <summary>Human-readable health label for HUD display.</summary>
    public string ConditionLabel => Condition switch
    {
        BatteryHealthCondition.Normal => "Normal",
        BatteryHealthCondition.Fair => "Fair",
        BatteryHealthCondition.ServiceRecommended => "Service Recommended",
        _ => "AC Power - No Internal Battery",
    };

    /// <summary>Computes health classification from battery presence and max-capacity percentage.</summary>
    public static BatteryHealthCondition ClassifyCondition(bool hasBattery, int? maxCapacityPercent)
    {
        if (!hasBattery)
        {
            return BatteryHealthCondition.DesktopNoBattery;
        }
        if (maxCapacityPercent is not { } pct)
        {
            return BatteryHealthCondition.Normal;
        }
        var clamped = Math.Clamp(pct, 0, 100);
        if (clamped >= BatteryHealthMetrics.NormalHealthMinPercent)
        {
            return BatteryHealthCondition.Normal;
        }
        return clamped >= BatteryHealthMetrics.FairHealthMinPercent
            ? BatteryHealthCondition.Fair
            : BatteryHealthCondition.ServiceRecommended;
    }

    /// <summary>Returns a canonical reading for a desktop PC on AC power with no internal battery.</summary>
    public static BatteryReading DesktopAcPower() => new(
        HasBattery: false,
        CurrentPercent: 0,
        IsCharging: false,
        IsPluggedIn: true,
        MaxCapacityPercent: null,
        DesignCapacityMwh: null,
        FullChargeCapacityMwh: null,
        Watts: null,
        MinutesRemaining: null);
}

/// <summary>Persisted configuration for the Battery Health HUD.</summary>
public sealed record BatteryHealthConfig(
    BatteryChargeTarget ChargeTarget = BatteryChargeTarget.Off);

/// <summary>Persistence interface for <see cref="BatteryHealthConfig"/>.</summary>
public interface IBatteryHealthStore
{
    /// <summary>Loads persisted configuration, falling back to defaults on missing or corrupt files.</summary>
    BatteryHealthConfig Load();

    /// <summary>Persists configuration atomically.</summary>
    void Save(BatteryHealthConfig config);
}

/// <summary>In-memory <see cref="IBatteryHealthStore"/> for headless tests and memory-store mode.</summary>
public sealed class InMemoryBatteryHealthStore : IBatteryHealthStore
{
    private BatteryHealthConfig _config;

    /// <summary>Creates an in-memory store with an optional initial configuration.</summary>
    public InMemoryBatteryHealthStore(BatteryHealthConfig? initial = null) =>
        _config = initial ?? new BatteryHealthConfig();

    /// <inheritdoc />
    public BatteryHealthConfig Load() => _config;

    /// <inheritdoc />
    public void Save(BatteryHealthConfig config) => _config = config;
}

/// <summary>
/// NativeAOT reflection-free atomic JSON store for <see cref="BatteryHealthConfig"/>.
/// Writes via temp file + atomic move and preserves malformed files with a <c>.corrupt</c> suffix.
/// </summary>
public sealed class FileBatteryHealthStore : IBatteryHealthStore
{
    private readonly string _path;

    /// <summary>Creates a file-backed store at <paramref name="path"/>.</summary>
    public FileBatteryHealthStore(string path) => _path = path;

    /// <inheritdoc />
    public BatteryHealthConfig Load()
    {
        if (!File.Exists(_path))
        {
            return new BatteryHealthConfig();
        }
        try
        {
            var bytes = File.ReadAllBytes(_path);
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                PreserveCorruptFile();
                return new BatteryHealthConfig();
            }
            var target = BatteryChargeTarget.Off;
            if (doc.RootElement.TryGetProperty("chargeTarget", out var prop) && prop.TryGetInt32(out var raw))
            {
                target = ParseTarget(raw);
            }
            return new BatteryHealthConfig(target);
        }
        catch
        {
            PreserveCorruptFile();
            return new BatteryHealthConfig();
        }
    }

    /// <inheritdoc />
    public void Save(BatteryHealthConfig config)
    {
        try
        {
            var dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var tempPath = string.Concat(_path, ".", Guid.NewGuid().ToString("N")[..8], ".tmp");
            using (var stream = new FileStream(tempPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartObject();
                writer.WriteNumber("chargeTarget", (int)config.ChargeTarget);
                writer.WriteEndObject();
            }
            File.Move(tempPath, _path, overwrite: true);
        }
        catch
        {
            // Ignore transient I/O errors to keep HUD responsive.
        }
    }

    private static BatteryChargeTarget ParseTarget(int raw) => raw switch
    {
        75 => BatteryChargeTarget.Pct75,
        80 => BatteryChargeTarget.Pct80,
        85 => BatteryChargeTarget.Pct85,
        90 => BatteryChargeTarget.Pct90,
        _ => BatteryChargeTarget.Off,
    };

    private void PreserveCorruptFile()
    {
        try
        {
            if (File.Exists(_path))
            {
                File.Move(_path, string.Concat(_path, ".corrupt"), overwrite: true);
            }
        }
        catch
        {
            // Ignore backup failures.
        }
    }
}

/// <summary>Platform battery telemetry reader (pure WinRT Battery + CsWin32 fallback on Windows).</summary>
public interface IBatteryHealthDriver
{
    /// <summary>Reads the current battery status, capacity, and power metrics.</summary>
    BatteryReading ReadBattery();
}

/// <summary>Host callbacks for HUD rendering, polling timer control, and one-shot target alerts.</summary>
public interface IBatteryHealthHost
{
    /// <summary>Starts or stops the 60-second polling timer (0 timers when hidden and target is Off).</summary>
    void SetPollingActive(bool active);

    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();

    /// <summary>Invoked once when battery charge crosses the configured target threshold.</summary>
    void NotifyTargetReached(int currentPercent, int targetPercent);
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Battery Health HUD.</summary>
public static class BatteryHealthAction
{
    /// <summary>Icon key for toggling the Battery Health HUD.</summary>
    public const string ToggleIcon = "battery-health-toggle";

    /// <summary>Icon key for refreshing battery telemetry immediately.</summary>
    public const string RefreshIcon = "battery-health-refresh";

    /// <summary>Icon key for setting the 80% charge-target alert.</summary>
    public const string Target80Icon = "battery-health-target80";

    /// <summary>Icon key for disabling the charge-target alert.</summary>
    public const string TargetOffIcon = "battery-health-target-off";

    /// <summary>Global shortcut to toggle the Battery Health HUD (Ctrl+Alt+E, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('E', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Battery Health HUD.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Battery Health & Charge Target HUD",
            Footer: "Battery Health",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Refresh Battery Health",
            Footer: "Refresh Battery",
            NamesFrontApp: false,
            Icon: RefreshIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Battery Charge Alert: 80%",
            Footer: "Alert 80%",
            NamesFrontApp: false,
            Icon: Target80Icon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Battery Charge Alert: Off",
            Footer: "Alert Off",
            NamesFrontApp: false,
            Icon: TargetOffIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="BatteryHealthActionKind"/>.</summary>
    public static BatteryHealthActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => BatteryHealthActionKind.ToggleHud,
        RefreshIcon => BatteryHealthActionKind.RefreshNow,
        Target80Icon => BatteryHealthActionKind.SetTarget80,
        TargetOffIcon => BatteryHealthActionKind.DisableTarget,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Battery Health, Capacity, and Charge-Target Alert HUD.
/// Evaluates health condition, enforces one-shot hysteresis target alerts, disables polling when
/// hidden and Off, and formats strictly privacy-safe logs (zero serial numbers or device IDs).
/// </summary>
public sealed class BatteryHealthModel
{
    private readonly IBatteryHealthStore _store;
    private bool _alertArmed = true;

    /// <summary>Creates a new model backed by <paramref name="store"/>.</summary>
    public BatteryHealthModel(IBatteryHealthStore store)
    {
        _store = store;
        Config = _store.Load();
    }

    /// <summary>Current persisted configuration.</summary>
    public BatteryHealthConfig Config { get; private set; }

    /// <summary>Most recent battery telemetry snapshot.</summary>
    public BatteryReading Reading { get; private set; } = BatteryReading.DesktopAcPower();

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether the charge target has been reached while plugged in / charging.</summary>
    public bool TargetReachedAlertActive { get; private set; }

    /// <summary>Whether background polling should be active (strictly false when hidden and target is Off).</summary>
    public bool ShouldPoll => IsVisible || Config.ChargeTarget != BatteryChargeTarget.Off;

    /// <summary>Marks the HUD visible and updates polling state.</summary>
    public void Show(IBatteryHealthHost host)
    {
        IsVisible = true;
        host.SetPollingActive(ShouldPoll);
        host.RenderHud();
    }

    /// <summary>Marks the HUD hidden and stops polling if the charge target is Off.</summary>
    public void Hide(IBatteryHealthHost host)
    {
        IsVisible = false;
        host.SetPollingActive(ShouldPoll);
        host.RenderHud();
    }

    /// <summary>Updates the charge-target threshold, persists it, re-arms hysteresis, and updates polling.</summary>
    public void SetChargeTarget(BatteryChargeTarget target, IBatteryHealthHost? host = null)
    {
        Config = Config with { ChargeTarget = target };
        _store.Save(Config);
        _alertArmed = true;
        TargetReachedAlertActive = false;
        EvaluateTargetAlert(host);
        host?.SetPollingActive(ShouldPoll);
        host?.RenderHud();
    }

    /// <summary>Reads battery telemetry from <paramref name="driver"/> and evaluates one-shot target alerts.</summary>
    public void Refresh(IBatteryHealthDriver driver, IBatteryHealthHost? host = null)
    {
        try
        {
            var raw = driver.ReadBattery();
            Reading = raw with
            {
                CurrentPercent = Math.Clamp(raw.CurrentPercent, 0, 100),
                MaxCapacityPercent = raw.MaxCapacityPercent is { } m ? Math.Clamp(m, 0, 100) : null,
            };
        }
        catch
        {
            Reading = BatteryReading.DesktopAcPower();
        }

        EvaluateTargetAlert(host);
        host?.SetPollingActive(ShouldPoll);
        host?.RenderHud();
    }

    /// <summary>Shuts down the model cleanly, ensuring polling is stopped.</summary>
    public void Shutdown(IBatteryHealthHost? host)
    {
        IsVisible = false;
        host?.SetPollingActive(false);
    }

    /// <summary>Formats a concise non-PII status summary for the launcher bar and HUD header.</summary>
    public string FormatSummary()
    {
        if (!Reading.HasBattery)
        {
            return "AC Power - No Internal Battery";
        }
        if (TargetReachedAlertActive && Config.ChargeTarget != BatteryChargeTarget.Off)
        {
            return string.Format(
                CultureInfo.InvariantCulture,
                "Battery {0}% - Target {1}% Reached",
                Reading.CurrentPercent,
                (int)Config.ChargeTarget);
        }
        var powerState = Reading.IsCharging
            ? "Charging"
            : (Reading.IsPluggedIn ? "Plugged In" : "On Battery");
        return string.Format(
            CultureInfo.InvariantCulture,
            "Battery {0}% ({1})",
            Reading.CurrentPercent,
            powerState);
    }

    /// <summary>Formats a strictly privacy-safe log line (counts/flags only; never serial numbers or IDs).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "battery_health shown={0} hasBattery={1} pct={2} charging={3} target={4} reached={5}",
        IsVisible,
        Reading.HasBattery,
        Reading.CurrentPercent,
        Reading.IsCharging,
        (int)Config.ChargeTarget,
        TargetReachedAlertActive);

    private void EvaluateTargetAlert(IBatteryHealthHost? host)
    {
        var targetPct = (int)Config.ChargeTarget;
        if (!Reading.HasBattery || targetPct <= 0)
        {
            TargetReachedAlertActive = false;
            _alertArmed = true;
            return;
        }

        var onAc = Reading.IsPluggedIn || Reading.IsCharging;
        if (!onAc || Reading.CurrentPercent <= targetPct - BatteryHealthMetrics.HysteresisDropPercent)
        {
            TargetReachedAlertActive = false;
            _alertArmed = true;
            return;
        }

        if (Reading.CurrentPercent >= targetPct)
        {
            TargetReachedAlertActive = true;
            if (_alertArmed)
            {
                _alertArmed = false;
                host?.NotifyTargetReached(Reading.CurrentPercent, targetPct);
            }
        }
    }
}
