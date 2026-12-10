using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared limits and defaults for Night Warmth and Extra Dim overlay.</summary>
public static class NightDimMetrics
{
    /// <summary>Minimum dim level (0%).</summary>
    public const double MinDim = 0.0;

    /// <summary>Maximum dim level (70%) so the screen always stays readable.</summary>
    public const double MaxDim = 0.70;

    /// <summary>Default dim level (35%).</summary>
    public const double DefaultDim = 0.35;

    /// <summary>Dim step increment (10%).</summary>
    public const double DimStep = 0.10;

    /// <summary>Minimum warmth level (0% neutral).</summary>
    public const double MinWarmth = 0.0;

    /// <summary>Maximum warmth level (100% deep amber).</summary>
    public const double MaxWarmth = 1.0;

    /// <summary>Default warmth level (65%).</summary>
    public const double DefaultWarmth = 0.65;

    /// <summary>Warmth step increment (15%).</summary>
    public const double WarmthStep = 0.15;

    /// <summary>Hard ceiling for Win32 layered alpha byte so the desktop never goes black.</summary>
    public const byte MaxAlphaByte = 185;
}

/// <summary>Named Night Warmth and Extra Dim preset profile.</summary>
public readonly record struct NightDimPreset(string Id, string Label, double DimLevel, double Warmth);

/// <summary>Resolved RGBA and Win32 COLORREF (<c>0x00BBGGRR</c>) overlay paint values.</summary>
public readonly record struct NightDimOverlayVisual(byte Red, byte Green, byte Blue, byte Alpha, uint ColorRef);

/// <summary>Supported actions for Night Warmth and Extra Dim.</summary>
public enum NightDimActionKind
{
    /// <summary>Toggle the night warmth and dim overlay on or off.</summary>
    Toggle,

    /// <summary>Apply the Warm Evening preset (20% dim, 55% warmth).</summary>
    WarmEvening,

    /// <summary>Apply the Amber Night preset (35% dim, 85% warmth).</summary>
    AmberNight,

    /// <summary>Apply the Extra Dim preset (50% dim, 15% warmth).</summary>
    ExtraDim,

    /// <summary>Apply the Deep Night preset (65% dim, 75% warmth).</summary>
    DeepNight,
}

/// <summary>Shared action metadata for Night Warmth and Extra Dim.</summary>
public static class NightDimAction
{
    /// <summary>Display title for toggling Night Warmth and Dim.</summary>
    public const string ToggleTitle = "Toggle Night Warmth & Dim";

    private const string ToggleIcon = "flash.night_dim.toggle";
    private const string WarmEveningIcon = "flash.night_dim.warm_evening";
    private const string AmberNightIcon = "flash.night_dim.amber_night";
    private const string ExtraDimIcon = "flash.night_dim.extra_dim";
    private const string DeepNightIcon = "flash.night_dim.deep_night";

    /// <summary>Creates the synthetic actions-panel entries for Night Warmth and Extra Dim.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('N', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Night Dim: Warm Evening",
                Footer: "Warm Evening",
                NamesFrontApp: false,
                Icon: WarmEveningIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Night Dim: Amber Night",
                Footer: "Amber Night",
                NamesFrontApp: false,
                Icon: AmberNightIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Night Dim: Extra Dim",
                Footer: "Extra Dim",
                NamesFrontApp: false,
                Icon: ExtraDimIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Night Dim: Deep Night",
                Footer: "Deep Night",
                NamesFrontApp: false,
                Icon: DeepNightIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Night Dim entry.</summary>
    public static NightDimActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => NightDimActionKind.Toggle,
            WarmEveningIcon => NightDimActionKind.WarmEvening,
            AmberNightIcon => NightDimActionKind.AmberNight,
            ExtraDimIcon => NightDimActionKind.ExtraDim,
            DeepNightIcon => NightDimActionKind.DeepNight,
            _ => null,
        };
}

/// <summary>Platform seam for applying and tearing down the click-through night overlay.</summary>
public interface INightDimDriver
{
    /// <summary>Creates or updates the topmost click-through overlay with <paramref name="colorRef"/> and <paramref name="alphaByte"/>.</summary>
    bool ApplyOverlay(uint colorRef, byte alphaByte);

    /// <summary>Destroys the overlay window and frees any GDI brush resources.</summary>
    void DestroyOverlay();
}

/// <summary>Pure C# state machine, preset table, and tint calculator for Night Warmth and Extra Dim.</summary>
public sealed class NightDimModel
{
    /// <summary>Warm Evening preset (20% dim, 55% warmth).</summary>
    public static readonly NightDimPreset WarmEvening = new("warm-evening", "Warm Evening", 0.20, 0.55);

    /// <summary>Amber Night preset (35% dim, 85% warmth).</summary>
    public static readonly NightDimPreset AmberNight = new("amber-night", "Amber Night", 0.35, 0.85);

    /// <summary>Extra Dim preset (50% dim, 15% warmth).</summary>
    public static readonly NightDimPreset ExtraDim = new("extra-dim", "Extra Dim", 0.50, 0.15);

    /// <summary>Deep Night preset (65% dim, 75% warmth).</summary>
    public static readonly NightDimPreset DeepNight = new("deep-night", "Deep Night", 0.65, 0.75);

    private static readonly NightDimPreset[] _presets =
    {
        WarmEvening,
        AmberNight,
        ExtraDim,
        DeepNight,
    };

    /// <summary>Built-in Night Warmth and Extra Dim presets.</summary>
    public static IReadOnlyList<NightDimPreset> Presets => _presets;

    /// <summary>True when the overlay is currently active.</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Current dim level clamped to <c>[0.0, 0.70]</c>.</summary>
    public double DimLevel { get; private set; } = NightDimMetrics.DefaultDim;

    /// <summary>Current amber warmth level clamped to <c>[0.0, 1.0]</c>.</summary>
    public double Warmth { get; private set; } = NightDimMetrics.DefaultWarmth;

    /// <summary>Current resolved overlay color and alpha.</summary>
    public NightDimOverlayVisual CurrentVisual => ComputeVisual(DimLevel, Warmth);

    /// <summary>Clamps a dim level into [<see cref="NightDimMetrics.MinDim"/>, <see cref="NightDimMetrics.MaxDim"/>].</summary>
    public static double ClampDim(double value) =>
        double.IsFinite(value)
            ? Math.Round(Math.Clamp(value, NightDimMetrics.MinDim, NightDimMetrics.MaxDim), 2, MidpointRounding.AwayFromZero)
            : NightDimMetrics.DefaultDim;

    /// <summary>Clamps a warmth level into [<see cref="NightDimMetrics.MinWarmth"/>, <see cref="NightDimMetrics.MaxWarmth"/>].</summary>
    public static double ClampWarmth(double value) =>
        double.IsFinite(value)
            ? Math.Round(Math.Clamp(value, NightDimMetrics.MinWarmth, NightDimMetrics.MaxWarmth), 2, MidpointRounding.AwayFromZero)
            : NightDimMetrics.DefaultWarmth;

    /// <summary>Computes Win32 COLORREF (<c>0x00BBGGRR</c>) and safe alpha byte (capped at <see cref="NightDimMetrics.MaxAlphaByte"/>).</summary>
    public static NightDimOverlayVisual ComputeVisual(double dimLevel, double warmth)
    {
        var d = ClampDim(dimLevel);
        var w = ClampWarmth(warmth);
        var r = (byte)Math.Clamp((int)Math.Round(w * 255.0), 0, 255);
        var g = (byte)Math.Clamp((int)Math.Round(w * 118.0), 0, 255);
        var b = (byte)Math.Clamp((int)Math.Round(w * 18.0), 0, 255);
        var effectiveAlpha = d <= 0.0 && w <= 0.0
            ? 0.0
            : Math.Clamp(d + (w * 0.12 * (1.0 - d)), 0.0, 1.0);
        var alpha = (byte)Math.Min(NightDimMetrics.MaxAlphaByte, (int)Math.Round(effectiveAlpha * 255.0));
        var colorRef = (uint)(r | (g << 8) | (b << 16));
        return new NightDimOverlayVisual(r, g, b, alpha, colorRef);
    }

    /// <summary>Formats a concise status summary (e.g. <c>"Night Dim · 35% · Warm"</c> or <c>"Night Dim · Off"</c>).</summary>
    public string FormatSummary()
    {
        if (!IsEnabled)
        {
            return "Night Dim \u00B7 Off";
        }
        var pct = (int)Math.Round(DimLevel * 100.0);
        var tone = Warmth >= 0.75 ? "Amber" : Warmth >= 0.35 ? "Warm" : "Neutral";
        return $"Night Dim \u00B7 {pct.ToString(CultureInfo.InvariantCulture)}% \u00B7 {tone}";
    }

    /// <summary>Toggles the overlay on or off via <paramref name="driver"/>.</summary>
    public bool Toggle(INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        return IsEnabled ? !Disable(driver) : Enable(driver);
    }

    /// <summary>Enables the overlay with the current dim and warmth settings.</summary>
    public bool Enable(INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        var visual = CurrentVisual;
        if (!driver.ApplyOverlay(visual.ColorRef, visual.Alpha))
        {
            IsEnabled = false;
            return false;
        }
        IsEnabled = true;
        return true;
    }

    /// <summary>Disables and destroys the overlay immediately.</summary>
    public bool Disable(INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        driver.DestroyOverlay();
        return true;
    }

    /// <summary>Applies a named <paramref name="preset"/> and activates the overlay.</summary>
    public bool ApplyPreset(NightDimPreset preset, INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        DimLevel = ClampDim(preset.DimLevel);
        Warmth = ClampWarmth(preset.Warmth);
        return Enable(driver);
    }

    /// <summary>Adjusts dim level by <paramref name="delta"/> and updates the overlay when active.</summary>
    public double StepDim(double delta, INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        DimLevel = ClampDim(DimLevel + delta);
        if (IsEnabled)
        {
            var visual = CurrentVisual;
            _ = driver.ApplyOverlay(visual.ColorRef, visual.Alpha);
        }
        return DimLevel;
    }

    /// <summary>Adjusts warmth level by <paramref name="delta"/> and updates the overlay when active.</summary>
    public double StepWarmth(double delta, INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        Warmth = ClampWarmth(Warmth + delta);
        if (IsEnabled)
        {
            var visual = CurrentVisual;
            _ = driver.ApplyOverlay(visual.ColorRef, visual.Alpha);
        }
        return Warmth;
    }

    /// <summary>Unconditionally destroys the overlay during app shutdown.</summary>
    public void Shutdown(INightDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        driver.DestroyOverlay();
    }
}
