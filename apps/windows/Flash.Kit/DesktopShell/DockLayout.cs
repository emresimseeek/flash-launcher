using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>Hover magnification: a raised-cosine bump centred on the pointer, full growth on the icon under it
/// and fading to nothing <see cref="FlashTokens.Dock.MagnificationReach"/> icons away.</summary>
public static class DockMagnifier
{
    /// <summary>The scale of an icon <paramref name="distance"/> icons from the pointer (1 means its own size).</summary>
    public static double Scale(double distance, double strength, double reach)
    {
        if (!(strength > 0) || !(reach > 0) || !double.IsFinite(distance))
        {
            return 1.0;
        }
        var d = Math.Abs(distance);
        return d >= reach ? 1.0 : 1.0 + (strength * (1.0 + Math.Cos(Math.PI * d / reach)) / 2.0);
    }

    /// <summary>The scale of each of <paramref name="count"/> icons with the pointer at <paramref name="pointer"/>
    /// (in icon units from the first icon's leading edge, so 0.5 is the first icon's centre); every icon at 1 when
    /// magnification is off or the pointer is away. A pointer past either end counts as at that end.</summary>
    public static double[] Scales(int count, double? pointer, double strength, bool enabled, double reach = FlashTokens.Dock.MagnificationReach)
    {
        var scales = new double[Math.Max(0, count)];
        Array.Fill(scales, 1.0);
        if (!enabled || pointer is not { } p || !double.IsFinite(p) || count == 0)
        {
            return scales;
        }
        var at = Math.Clamp(p, 0, count);
        for (var i = 0; i < scales.Length; i++)
        {
            scales[i] = Scale(i + 0.5 - at, strength, reach);
        }
        return scales;
    }

    /// <summary>Where the pointer is in icon units, from its offset along the dock and the resting layout.</summary>
    public static double PointerSlot(double along, double restStart, double slot) =>
        slot > 0 ? (along - restStart) / slot : 0;

    /// <summary>The most the row can grow along its length while magnifying, in the same unit as
    /// <paramref name="icon"/> (the bump's area is <c>strength × reach</c> icons, less on a short row).</summary>
    public static double ExtraLength(double icon, double strength, int icons, double reach = FlashTokens.Dock.MagnificationReach) =>
        strength > 0 && icons > 0 ? Math.Ceiling(icon * strength * Math.Min(reach, icons)) : 0;
}

/// <summary>Where a dock goes on one monitor, in physical pixels.</summary>
/// <param name="Shown">The pill at rest.</param>
/// <param name="Expanded">The pill while the pointer is over it (room for magnified icons).</param>
/// <param name="Reveal">The strip left at the edge while it is hidden.</param>
/// <param name="IconPx">The icon size used, after shrinking to fit a short edge.</param>
public readonly record struct DockGeometry(ShellRect Shown, ShellRect Expanded, ShellRect Reveal, int IconPx);

/// <summary>
/// The dock's geometry: a pill centred on its edge inside the usable area, a margin away from the edge; a left or
/// right dock centres in the part below the top bar. Every size is a design token or a setting in DIPs, turned
/// into physical pixels with the monitor's scale.
/// </summary>
public static class DockLayout
{
    /// <summary>Whether icons run down a column.</summary>
    public static bool IsVertical(DockEdge edge) => edge != DockEdge.Bottom;

    /// <summary>The appbar edge of a dock edge.</summary>
    public static AppBarEdge AppBarEdgeOf(DockEdge edge) => edge switch
    {
        DockEdge.Left => AppBarEdge.Left,
        DockEdge.Right => AppBarEdge.Right,
        _ => AppBarEdge.Bottom,
    };

    /// <summary>The pill's thickness across its edge at rest: an icon and the padding on both sides.</summary>
    public static int Thickness(int iconPx, double scale) => iconPx + (2 * ShellLayout.Px(FlashTokens.Dock.Padding, scale));

    /// <summary>The pill's length along its edge at rest.</summary>
    public static int Length(int icons, int dividers, int iconPx, DockSettings settings, double scale)
    {
        ArgumentNullException.ThrowIfNull(settings);
        var slots = icons + dividers;
        var gap = ShellLayout.Px(settings.Spacing, scale);
        return (icons * iconPx)
            + (dividers * ShellLayout.Px(FlashTokens.Dock.DividerThickness, scale))
            + (Math.Max(0, slots - 1) * gap)
            + (2 * ShellLayout.Px(FlashTokens.Dock.PaddingEnds, scale));
    }

    /// <summary>The strip an always-visible dock reserves: the pill's thickness and its margin.</summary>
    public static int ReservedThickness(DockSettings settings, double scale)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return Thickness(ShellLayout.Px(settings.IconSize, scale), scale) + ShellLayout.Px(FlashTokens.Dock.EdgeMargin, scale);
    }

    /// <summary>The dock's geometry in <paramref name="area"/> (the work area, the monitor, or the reserved strip),
    /// with <paramref name="topInset"/> pixels at its top kept clear for a top bar.</summary>
    public static DockGeometry Place(ShellRect area, double scale, DockSettings settings, int icons, int dividers, int topInset)
    {
        ArgumentNullException.ThrowIfNull(settings);
        var vertical = IsVertical(settings.Edge);
        var margin = ShellLayout.Px(FlashTokens.Dock.EdgeMargin, scale);
        var top = area.Y + Math.Clamp(vertical ? topInset : 0, 0, area.Height);
        var room = Math.Max(0, (vertical ? area.Bottom - top : area.Width) - (2 * margin));
        var icon = ShellLayout.Px(settings.IconSize, scale);
        var length = Length(icons, dividers, icon, settings, scale);
        if (length > room && icons > 0)
        {
            // Too many icons for this edge: every icon shrinks by the same amount until the row fits.
            icon = Math.Max(1, icon - (int)Math.Ceiling((length - room) / (double)icons));
            length = Math.Min(room, Length(icons, dividers, icon, settings, scale));
        }
        var thickness = Thickness(icon, scale);
        var grow = settings.Magnify ? (int)Math.Ceiling(icon * settings.Magnification) : 0;
        var extra = settings.Magnify ? (int)DockMagnifier.ExtraLength(icon, settings.Magnification, icons) : 0;
        var expandedLength = Math.Min(Math.Max(room, length), length + extra);
        var reveal = Math.Max(1, ShellLayout.Px(FlashTokens.Dock.RevealStrip, scale));
        return settings.Edge switch
        {
            DockEdge.Left => new DockGeometry(
                new ShellRect(area.X + margin, Center(top, area.Bottom, length), thickness, length),
                new ShellRect(area.X + margin, Center(top, area.Bottom, expandedLength), thickness + grow, expandedLength),
                new ShellRect(area.X, Center(top, area.Bottom, length), reveal, length),
                icon),
            DockEdge.Right => new DockGeometry(
                new ShellRect(area.Right - margin - thickness, Center(top, area.Bottom, length), thickness, length),
                new ShellRect(area.Right - margin - thickness - grow, Center(top, area.Bottom, expandedLength), thickness + grow, expandedLength),
                new ShellRect(area.Right - reveal, Center(top, area.Bottom, length), reveal, length),
                icon),
            _ => new DockGeometry(
                new ShellRect(Center(area.X, area.Right, length), area.Bottom - margin - thickness, length, thickness),
                new ShellRect(Center(area.X, area.Right, expandedLength), area.Bottom - margin - thickness - grow, expandedLength, thickness + grow),
                new ShellRect(Center(area.X, area.Right, length), area.Bottom - reveal, length, reveal),
                icon),
        };
    }

    /// <summary>The band along the dock's edge a window must touch to cover the dock (smart auto-hide).</summary>
    public static ShellRect EdgeBand(ShellRect area, DockEdge edge, ShellRect shown) => edge switch
    {
        DockEdge.Left => ShellRect.FromEdges(area.X, shown.Y, shown.Right, shown.Bottom),
        DockEdge.Right => ShellRect.FromEdges(shown.X, shown.Y, area.Right, shown.Bottom),
        _ => ShellRect.FromEdges(shown.X, shown.Y, shown.Right, area.Bottom),
    };

    /// <summary>The monitors (by index into <paramref name="monitors"/>) that show a dock: the primary one, all of
    /// them, or the one under <paramref name="cursor"/> (the primary when the pointer is on none).</summary>
    public static IReadOnlyList<int> PickMonitors(DockMonitorMode mode, IReadOnlyList<(ShellRect Bounds, bool IsPrimary)> monitors, (int X, int Y)? cursor)
    {
        ArgumentNullException.ThrowIfNull(monitors);
        if (monitors.Count == 0)
        {
            return [];
        }
        if (mode == DockMonitorMode.All)
        {
            return [.. Enumerable.Range(0, monitors.Count)];
        }
        var primary = Math.Max(0, monitors.ToList().FindIndex(m => m.IsPrimary));
        if (mode == DockMonitorMode.Cursor && cursor is { } c)
        {
            for (var i = 0; i < monitors.Count; i++)
            {
                var b = monitors[i].Bounds;
                if (c.X >= b.X && c.X < b.Right && c.Y >= b.Y && c.Y < b.Bottom)
                {
                    return [i];
                }
            }
        }
        return [primary];
    }

    private static int Center(int start, int end, int length) => start + (((end - start) - length) / 2);
}
