using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Brightness control backend for a display.</summary>
public enum MonitorBrightnessBackend
{
    /// <summary>Hardware DDC/CI monitor brightness via physical monitor API.</summary>
    HardwareDdc,

    /// <summary>Per-display click-through layered software dimmer fallback.</summary>
    Dimmer,
}

/// <summary>Quick brightness profile presets.</summary>
public enum MonitorBrightnessPreset
{
    /// <summary>Day profile (100% brightness, 0 dimmer).</summary>
    Day100 = 100,

    /// <summary>Studio profile (80% brightness).</summary>
    Studio80 = 80,

    /// <summary>Evening profile (60% brightness).</summary>
    Evening60 = 60,

    /// <summary>Night profile (35% brightness).</summary>
    Night35 = 35,
}

/// <summary>Actions exposed in the launcher Actions panel for Monitor Brightness.</summary>
public enum MonitorBrightnessActionKind
{
    /// <summary>Toggle the Monitor Brightness HUD window.</summary>
    ToggleHud,

    /// <summary>Reset all displays to 100% brightness and close any dimmer overlays.</summary>
    ResetAll100,

    /// <summary>Apply Evening (60%) brightness profile.</summary>
    PresetEvening,
}

/// <summary>Sizing, step, and blackout-protection bounds for Monitor Brightness.</summary>
public static class MonitorBrightnessMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 460;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 480;

    /// <summary>Minimum allowed brightness percentage (25% floor prevents total blackout).</summary>
    public const int MinBrightnessPercent = 25;

    /// <summary>Maximum allowed brightness percentage (100% = zero dimming).</summary>
    public const int MaxBrightnessPercent = 100;

    /// <summary>Maximum allowed layered dimmer alpha byte (191 = 75% max dimming).</summary>
    public const byte MaxDimmerAlpha = 191;

    /// <summary>Standard keyboard brightness step (Left/Right arrows).</summary>
    public const int DefaultStep = 5;

    /// <summary>Fine keyboard brightness step (Shift+Left/Right arrows).</summary>
    public const int FineStep = 1;

    /// <summary>The quick percent presets the HUD offers, lowest first.</summary>
    public static IReadOnlyList<int> QuickPercents { get; } = [25, 50, 75, 100];

    /// <summary>Clamps any raw brightness percentage into 25..100.</summary>
    public static int ClampBrightness(int rawPercent) =>
        Math.Clamp(rawPercent, MinBrightnessPercent, MaxBrightnessPercent);

    /// <summary>Computes the blackout-safe layered dimmer alpha byte (0 at 100%, at most 191 at 25%).</summary>
    public static byte ComputeDimmerAlpha(int brightnessPercent)
    {
        var clamped = ClampBrightness(brightnessPercent);
        if (clamped >= MaxBrightnessPercent)
        {
            return 0;
        }
        var dimFraction = (100 - clamped) / 100.0;
        var alpha = (int)Math.Round(dimFraction * 255.0);
        return (byte)Math.Clamp(alpha, 1, MaxDimmerAlpha);
    }
}

/// <summary>Immutable descriptor of an attached display with deterministic privacy-safe key.</summary>
public sealed record MonitorDisplayInfo(
    string DisplayKey,
    nint HMonitor,
    bool IsPrimary,
    MonitorBrightnessBackend Backend,
    int BrightnessPercent,
    int BoundsLeft,
    int BoundsTop,
    int BoundsWidth,
    int BoundsHeight)
{
    /// <summary>Short role label ("Primary" or "External").</summary>
    public string RoleBadge => IsPrimary ? "Primary" : "External";

    /// <summary>Short backend label ("Hardware DDC" or "Dimmer").</summary>
    public string BackendBadge => Backend == MonitorBrightnessBackend.HardwareDdc ? "Hardware DDC" : "Dimmer";

    /// <summary>Privacy-safe UI label derived solely from index and primary role (no EDID or serial).</summary>
    public string DisplayLabel => string.Format(
        CultureInfo.InvariantCulture,
        "Display {0} ({1})",
        DisplayKey.StartsWith("display-", StringComparison.Ordinal) ? DisplayKey[8..] : DisplayKey,
        RoleBadge);
}

/// <summary>Native DDC/CI and per-display layered dimmer driver.</summary>
public interface IMonitorBrightnessDriver
{
    /// <summary>Enumerates attached displays and probes hardware DDC/CI brightness capability.</summary>
    IReadOnlyList<MonitorDisplayInfo> EnumerateDisplays();

    /// <summary>Applies <paramref name="brightnessPercent"/> (25..100) via hardware DDC/CI or per-display dimmer.</summary>
    bool ApplyBrightness(MonitorDisplayInfo display, int brightnessPercent);

    /// <summary>Closes all active layered dimmer windows immediately.</summary>
    void ClearAllDimmers();
}

/// <summary>Host callback for rendering updates to the Monitor Brightness HUD window.</summary>
public interface IMonitorBrightnessHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for Monitor Brightness.</summary>
public static class MonitorBrightnessAction
{
    /// <summary>Icon key for toggling the Monitor Brightness HUD.</summary>
    public const string ToggleIcon = "monitor-brightness-toggle";

    /// <summary>Icon key for resetting all displays to 100%.</summary>
    public const string ResetIcon = "monitor-brightness-reset";

    /// <summary>Icon key for applying the Evening (60%) profile.</summary>
    public const string EveningIcon = "monitor-brightness-evening";

    /// <summary>Global shortcut to toggle the Monitor Brightness HUD (Ctrl+Alt+S, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('S', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for Monitor Brightness.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Monitor Brightness & DDC/CI HUD",
            Footer: "Monitor Brightness",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Monitor Brightness: Reset All (100%)",
            Footer: "Reset 100%",
            NamesFrontApp: false,
            Icon: ResetIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Monitor Brightness: Evening (60%)",
            Footer: "Evening 60%",
            NamesFrontApp: false,
            Icon: EveningIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="MonitorBrightnessActionKind"/>.</summary>
    public static MonitorBrightnessActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => MonitorBrightnessActionKind.ToggleHud,
        ResetIcon => MonitorBrightnessActionKind.ResetAll100,
        EveningIcon => MonitorBrightnessActionKind.PresetEvening,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the External DDC/CI and Per-Display Monitor Brightness HUD.
/// Enforces 25..100% blackout protection, supports Sync All Displays and 4 quick profiles, persists
/// deterministic keys atomically, and formats strictly privacy-safe count-only logs.
/// </summary>
public sealed class MonitorBrightnessModel
{
    private readonly IMonitorBrightnessStore _store;
    private List<MonitorDisplayInfo> _displays = [];

    /// <summary>Creates a new model backed by <paramref name="store"/>.</summary>
    public MonitorBrightnessModel(IMonitorBrightnessStore store)
    {
        _store = store;
        Config = _store.Load();
    }

    /// <summary>Current persisted configuration.</summary>
    public MonitorBrightnessConfig Config { get; private set; }

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether brightness adjustments apply simultaneously to all displays.</summary>
    public bool SyncAll => Config.SyncAll;

    /// <summary>Attached displays in canonical order (Primary first, then external displays).</summary>
    public IReadOnlyList<MonitorDisplayInfo> Displays => _displays;

    /// <summary>Currently selected display index (-1 when empty).</summary>
    public int SelectedIndex { get; private set; } = -1;

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>True when every display is at 100% brightness (0 dimmer overlays required).</summary>
    public bool AllAtFullBrightness => _displays.All(d => d.BrightnessPercent >= MonitorBrightnessMetrics.MaxBrightnessPercent);

    /// <summary>Marks the HUD visible without blocking on driver enumeration.</summary>
    public void Show(IMonitorBrightnessHost? host = null)
    {
        IsVisible = true;
        LastAction = "open";
        host?.RenderHud();
    }

    /// <summary>Opens the HUD and enumerates attached displays.</summary>
    public void Open(IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        IsVisible = true;
        LastAction = "open";
        Refresh(driver, host);
    }

    /// <summary>Hides the HUD without resetting active hardware brightness.</summary>
    public void Hide(IMonitorBrightnessHost? host = null)
    {
        IsVisible = false;
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Enumerates attached displays from <paramref name="driver"/> and merges/applies saved brightness levels.</summary>
    public void Refresh(IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        try
        {
            var raw = driver.EnumerateDisplays();
            ApplyEnumeratedDisplays(raw, driver, host);
        }
        catch
        {
            _displays = [];
            SelectedIndex = -1;
            LastAction = "error";
            host?.RenderHud();
        }
    }

    /// <summary>
    /// Merges a pre-enumerated display list (e.g. gathered off the UI thread) with saved brightness levels,
    /// reapplies active dimmer overlays on load/hotplug, and notifies the host.
    /// </summary>
    public void ApplyEnumeratedDisplays(
        IReadOnlyList<MonitorDisplayInfo> raw,
        IMonitorBrightnessDriver driver,
        IMonitorBrightnessHost? host = null)
    {
        _displays = raw
            .Select(d =>
            {
                var pct = MonitorBrightnessMetrics.ClampBrightness(d.BrightnessPercent);
                if (d.Backend == MonitorBrightnessBackend.Dimmer
                    && Config.DisplayBrightness.TryGetValue(d.DisplayKey, out var saved))
                {
                    pct = MonitorBrightnessMetrics.ClampBrightness(saved);
                }
                return d with { BrightnessPercent = pct };
            })
            .OrderByDescending(d => d.IsPrimary)
            .ThenBy(d => d.DisplayKey, StringComparer.Ordinal)
            .ToList();

        for (var i = 0; i < _displays.Count; i++)
        {
            var disp = _displays[i];
            if (disp.Backend == MonitorBrightnessBackend.Dimmer
                && disp.BrightnessPercent < MonitorBrightnessMetrics.MaxBrightnessPercent)
            {
                _ = driver.ApplyBrightness(disp, disp.BrightnessPercent);
            }
        }
        if (AllAtFullBrightness)
        {
            driver.ClearAllDimmers();
        }

        LastAction = "refresh";
        SelectedIndex = _displays.Count == 0 ? -1 : Math.Clamp(SelectedIndex < 0 ? 0 : SelectedIndex, 0, _displays.Count - 1);
        host?.RenderHud();
    }

    /// <summary>Toggles Sync All Displays mode and persists the choice.</summary>
    public void ToggleSyncAll(IMonitorBrightnessHost? host = null)
    {
        Config = Config with { SyncAll = !Config.SyncAll };
        _store.Save(Config);
        LastAction = Config.SyncAll ? "sync_on" : "sync_off";
        host?.RenderHud();
    }

    /// <summary>Moves display selection up or down.</summary>
    public void MoveSelection(int delta, IMonitorBrightnessHost? host = null)
    {
        if (_displays.Count == 0)
        {
            SelectedIndex = -1;
            return;
        }
        var current = SelectedIndex < 0 ? 0 : SelectedIndex;
        SelectedIndex = Math.Clamp(current + delta, 0, _displays.Count - 1);
        host?.RenderHud();
    }

    /// <summary>Adjusts brightness of the selected display (or all displays when SyncAll is on) by <paramref name="delta"/>.</summary>
    public bool AdjustSelected(int delta, IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        if (SelectedIndex < 0 || SelectedIndex >= _displays.Count)
        {
            return false;
        }
        var current = _displays[SelectedIndex];
        return SetDisplayBrightness(current.DisplayKey, current.BrightnessPercent + delta, driver, host);
    }

    /// <summary>Sets brightness (clamped 25..100) for <paramref name="displayKey"/> or all displays when SyncAll is on.</summary>
    public bool SetDisplayBrightness(
        string displayKey,
        int rawPercent,
        IMonitorBrightnessDriver driver,
        IMonitorBrightnessHost? host = null)
    {
        var targetPct = MonitorBrightnessMetrics.ClampBrightness(rawPercent);
        var updatedAny = false;
        var saved = new Dictionary<string, int>(Config.DisplayBrightness, StringComparer.Ordinal);

        for (var i = 0; i < _displays.Count; i++)
        {
            var disp = _displays[i];
            if (!Config.SyncAll && !string.Equals(disp.DisplayKey, displayKey, StringComparison.Ordinal))
            {
                continue;
            }
            if (TryApply(driver, disp, targetPct))
            {
                _displays[i] = disp with { BrightnessPercent = targetPct };
                saved[disp.DisplayKey] = targetPct;
                updatedAny = true;
            }
        }

        if (AllAtFullBrightness)
        {
            driver.ClearAllDimmers();
        }

        if (updatedAny)
        {
            Config = Config with { DisplayBrightness = saved };
            _store.Save(Config);
            LastAction = "set_brightness";
            host?.RenderHud();
        }
        return updatedAny;
    }

    /// <summary>Applies one of the 4 named brightness presets to the selected display (or all when SyncAll is on).</summary>
    public bool ApplyPreset(
        MonitorBrightnessPreset preset,
        IMonitorBrightnessDriver driver,
        IMonitorBrightnessHost? host = null)
    {
        var pct = (int)preset;
        if (pct >= MonitorBrightnessMetrics.MaxBrightnessPercent)
        {
            return ResetAll(driver, host);
        }

        if (_displays.Count == 0)
        {
            Refresh(driver, host);
        }
        if (_displays.Count == 0)
        {
            return false;
        }

        var key = SelectedIndex >= 0 && SelectedIndex < _displays.Count
            ? _displays[SelectedIndex].DisplayKey
            : _displays[0].DisplayKey;
        var ok = SetDisplayBrightness(key, pct, driver, host);
        LastAction = string.Format(CultureInfo.InvariantCulture, "preset_{0}", pct);
        return ok;
    }

    /// <summary>
    /// Applies a quick percent preset (clamped 25..100) to the selected display, or to every display when Sync
    /// All is on. Unlike the named 100% profile it never resets the displays it does not target.
    /// </summary>
    public bool ApplyPercent(int percent, IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        if (_displays.Count == 0)
        {
            Refresh(driver, host);
        }
        if (_displays.Count == 0)
        {
            return false;
        }
        var target = MonitorBrightnessMetrics.ClampBrightness(percent);
        var ok = SetDisplayBrightness(SelectedKey(), target, driver, host);
        LastAction = string.Format(CultureInfo.InvariantCulture, "percent_{0}", target);
        return ok;
    }

    /// <summary>Steps the selected display (or every display when Sync All is on) one
    /// <see cref="MonitorBrightnessMetrics.DefaultStep"/> up for a positive <paramref name="direction"/>, down for a negative one.</summary>
    public bool Step(int direction, IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        if (direction == 0 || _displays.Count == 0)
        {
            return false;
        }
        if (SelectedIndex < 0 || SelectedIndex >= _displays.Count)
        {
            SelectedIndex = 0;
        }
        var ok = AdjustSelected(Math.Sign(direction) * MonitorBrightnessMetrics.DefaultStep, driver, host);
        LastAction = direction > 0 ? "step_up" : "step_down";
        return ok;
    }

    /// <summary>Resets every display to 100% brightness and immediately closes all dimmer overlays.</summary>
    public bool ResetAll(IMonitorBrightnessDriver driver, IMonitorBrightnessHost? host = null)
    {
        var saved = new Dictionary<string, int>(Config.DisplayBrightness, StringComparer.Ordinal);
        for (var i = 0; i < _displays.Count; i++)
        {
            var disp = _displays[i];
            _ = TryApply(driver, disp, MonitorBrightnessMetrics.MaxBrightnessPercent);
            _displays[i] = disp with { BrightnessPercent = MonitorBrightnessMetrics.MaxBrightnessPercent };
            saved[disp.DisplayKey] = MonitorBrightnessMetrics.MaxBrightnessPercent;
        }

        driver.ClearAllDimmers();
        Config = Config with { DisplayBrightness = saved };
        _store.Save(Config);
        LastAction = "reset_100";
        host?.RenderHud();
        return true;
    }

    // One display that fails (no DDC/CI, unplugged mid-write, a driver error) never stops the others.
    private static bool TryApply(IMonitorBrightnessDriver driver, MonitorDisplayInfo display, int percent)
    {
        try
        {
            return driver.ApplyBrightness(display, percent);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            Support.AppLog.Warn($"monitor_brightness action=apply_failed type={e.GetType().Name}");
            return false;
        }
    }

    private string SelectedKey() => SelectedIndex >= 0 && SelectedIndex < _displays.Count
        ? _displays[SelectedIndex].DisplayKey
        : _displays[0].DisplayKey;

    /// <summary>Shuts down the HUD and immediately closes all dimmer overlays.</summary>
    public void Shutdown(IMonitorBrightnessDriver driver)
    {
        IsVisible = false;
        try
        {
            driver.ClearAllDimmers();
        }
        catch
        {
            // Ignore shutdown cleanup races.
        }
        LastAction = "shutdown";
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts only; zero monitor names or EDID).</summary>
    public string FormatSummary() => _displays.Count == 0
        ? "Monitor Brightness: Ready"
        : string.Format(
            CultureInfo.InvariantCulture,
            "Monitor Brightness: {0} {1}{2}",
            _displays.Count,
            _displays.Count == 1 ? "display" : "displays",
            SyncAll ? " (Synced)" : string.Empty);

    /// <summary>Formats a strictly privacy-safe log line (counts/flags only; never monitor names, serials, or EDID).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "monitor_brightness shown={0} displays={1} synced={2} action={3}",
        IsVisible,
        _displays.Count,
        SyncAll,
        LastAction);
}
