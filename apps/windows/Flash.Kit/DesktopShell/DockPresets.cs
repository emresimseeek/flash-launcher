using System.Globalization;
using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>The choices the settings page offers for the dock, each one a value of a design token.</summary>
public static class DockPresets
{
    /// <summary>The dock sizes, by icon size: the pill around the icon keeps the same proportions at each.</summary>
    public static IReadOnlyList<(double Value, string Label)> IconSizes { get; } =
    [
        (FlashTokens.Dock.IconSizeMin, "Compact"),
        (FlashTokens.Dock.IconSizeMedium, "Medium"),
        (FlashTokens.Dock.IconSizeLarge, "Large"),
        (FlashTokens.Dock.IconSizeMax, "Extra large"),
    ];

    /// <summary>The gaps between icons: tight, normal, wide.</summary>
    public static IReadOnlyList<(double Value, string Label)> Spacings { get; } =
    [
        (FlashTokens.Space.Xs, "Tight"),
        (FlashTokens.Dock.IconSpacing, "Normal"),
        (FlashTokens.Dock.IconSpacingMax, "Wide"),
    ];

    /// <summary>The magnification strengths; 0 turns it off.</summary>
    public static IReadOnlyList<(double Value, string Label)> Magnifications { get; } =
    [
        (0, "Off"),
        (FlashTokens.Dock.Magnification / 2, "Subtle"),
        (FlashTokens.Dock.Magnification, "Normal"),
        (FlashTokens.Dock.MagnificationMax, "Strong"),
    ];

    /// <summary>The edges.</summary>
    public static IReadOnlyList<(DockEdge Value, string Label)> Edges { get; } =
        [(DockEdge.Bottom, "Bottom"), (DockEdge.Left, "Left"), (DockEdge.Right, "Right")];

    /// <summary>The monitor modes.</summary>
    public static IReadOnlyList<(DockMonitorMode Value, string Label)> MonitorModes { get; } =
        [(DockMonitorMode.All, "All Monitors"), (DockMonitorMode.Primary, "Primary Monitor"), (DockMonitorMode.Cursor, "Active Monitor")];

    /// <summary>The auto-hide modes.</summary>
    public static IReadOnlyList<(DockAutoHideMode Value, string Label)> AutoHideModes { get; } =
        [(DockAutoHideMode.AlwaysVisible, "Always visible"), (DockAutoHideMode.Smart, "Smart"), (DockAutoHideMode.Always, "Always hide")];

    /// <summary>The surface fills.</summary>
    public static IReadOnlyList<(DockGlassMode Value, string Label)> GlassModes { get; } =
        [(DockGlassMode.Glass, "Glass"), (DockGlassMode.Solid, "Solid"), (DockGlassMode.TrueBlack, "True black")];

    /// <summary>The glass tints: clear, balanced, frosted.</summary>
    public static IReadOnlyList<(double Value, string Label)> GlassTints { get; } =
    [
        (FlashTokens.Dock.GlassTintClear, "Clear"),
        (FlashTokens.Dock.GlassTint, "Balanced"),
        (FlashTokens.Dock.GlassTintFrosted, "Frosted"),
    ];

    /// <summary>The icon effect sets.</summary>
    public static IReadOnlyList<(DockIconAnimation Value, string Label)> IconAnimations { get; } =
        [(DockIconAnimation.Subtle, "Subtle"), (DockIconAnimation.Playful, "Playful"), (DockIconAnimation.Off, "Off")];

    /// <summary>What the Search button can open.</summary>
    public static IReadOnlyList<(DockSearchTarget Value, string Label)> SearchTargets { get; } =
        [(DockSearchTarget.Flash, "Flash"), (DockSearchTarget.Windows, "Windows Search")];

    /// <summary>The preset nearest to <paramref name="value"/> (so a hand-edited file still shows a choice).</summary>
    public static int Nearest(IReadOnlyList<(double Value, string Label)> presets, double value)
    {
        ArgumentNullException.ThrowIfNull(presets);
        var best = 0;
        for (var i = 1; i < presets.Count; i++)
        {
            if (Math.Abs(presets[i].Value - value) < Math.Abs(presets[best].Value - value))
            {
                best = i;
            }
        }
        return best;
    }

    /// <summary>The magnification preset the dock shows now: Off when magnification is switched off.</summary>
    public static int MagnificationIndex(DockSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return settings.Magnify && settings.Magnification > 0 ? Math.Max(1, Nearest(Magnifications, settings.Magnification)) : 0;
    }

    /// <summary>The dock with magnification preset <paramref name="index"/> applied.</summary>
    public static DockSettings WithMagnification(DockSettings settings, int index)
    {
        ArgumentNullException.ThrowIfNull(settings);
        var value = Magnifications[Math.Clamp(index, 0, Magnifications.Count - 1)].Value;
        return value > 0 ? settings with { Magnify = true, Magnification = value } : settings with { Magnify = false };
    }

    /// <summary>A preset's value as the page's radio group carries it.</summary>
    public static string Key(double value) => value.ToString("R", CultureInfo.InvariantCulture);
}
