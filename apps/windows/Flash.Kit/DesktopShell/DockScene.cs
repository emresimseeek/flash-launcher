using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>
/// The dock's fixed window on one monitor, in physical pixels. The window never moves or resizes while the pointer
/// plays over it: it holds the pill at its edge plus headroom inward for magnified icons, the launch bounce and the
/// name pill, and room along the edge for the pill to widen and a name pill to overhang the last icon. Inside it,
/// positions are edge-local: <c>along</c> runs with the dock, <c>across</c> runs inward from the screen edge.
/// </summary>
/// <param name="Window">The window on the screen.</param>
/// <param name="Edge">The screen edge the dock sits on.</param>
/// <param name="IconPx">The icon size at rest.</param>
/// <param name="Padding">The inset along the dock between each of the pill's ends and its first or last icon.</param>
/// <param name="Thickness">The pill's thickness across the edge; it never changes on hover.</param>
/// <param name="Margin">The gap between the screen edge and the pill.</param>
/// <param name="PillCenter">The pill's centre along the dock, window-local.</param>
/// <param name="Shown">The pill at rest on the screen (the reservation, the edge band and the preview anchor).</param>
/// <param name="Raise">How far icons sit inward of the pill's centre line, leaving the running marks a band.</param>
public readonly record struct DockFrame(ShellRect Window, DockEdge Edge, int IconPx, int Padding, int Thickness, int Margin, double PillCenter, ShellRect Shown, int Raise = 0)
{
    /// <summary>Whether the dock runs down a column.</summary>
    public bool Vertical => DockLayout.IsVertical(Edge);

    /// <summary>The window's length along the dock.</summary>
    public int AlongLength => Vertical ? Window.Height : Window.Width;

    /// <summary>The window's depth inward from the edge.</summary>
    public int AcrossLength => Vertical ? Window.Width : Window.Height;

    /// <summary>The across offset of an icon's near side at rest: the margin, half the pill's spare thickness and
    /// the raise.</summary>
    public int IconBase => Margin + ((Thickness - IconPx) / 2) + Raise;

    /// <summary>The across centre of the running marks: the middle of the band between the screen-side rim and
    /// the icons.</summary>
    public double MarkCenter => Margin + ((IconBase - Margin) / 2.0);

    /// <summary>A window-local rectangle from an edge-local span.</summary>
    public ShellRect ToWindow(double along0, double along1, double across0, double across1)
    {
        var a0 = (int)Math.Floor(Math.Min(along0, along1));
        var a1 = (int)Math.Ceiling(Math.Max(along0, along1));
        var c0 = (int)Math.Floor(Math.Min(across0, across1));
        var c1 = (int)Math.Ceiling(Math.Max(across0, across1));
        return Edge switch
        {
            DockEdge.Left => new ShellRect(c0, a0, c1 - c0, a1 - a0),
            DockEdge.Right => new ShellRect(Window.Width - c1, a0, c1 - c0, a1 - a0),
            _ => new ShellRect(a0, Window.Height - c1, a1 - a0, c1 - c0),
        };
    }

    /// <summary>The edge-local point of a window-local one.</summary>
    public (double Along, double Across) ToLocal(double x, double y) => Edge switch
    {
        DockEdge.Left => (y, x),
        DockEdge.Right => (y, Window.Width - x),
        _ => (x, Window.Height - y),
    };
}

/// <summary>One slot as drawn now, edge-local.</summary>
/// <param name="Item">The slot's index in the dock's items.</param>
/// <param name="Center">Its centre along the dock.</param>
/// <param name="Size">Its length along the dock (an icon's drawn size, or a divider's thickness).</param>
/// <param name="Base">Across offset of its near side.</param>
/// <param name="Lift">How far a bounce lifts it inward.</param>
/// <param name="Divider">Whether it is a divider.</param>
public readonly record struct DockSlotPlace(int Item, double Center, double Size, double Base, double Lift, bool Divider)
{
    /// <summary>The across offset of its far side.</summary>
    public double Top => Base + Lift + Size;
}

/// <summary>The dock as drawn now: its slots and the pill around them, edge-local.</summary>
public sealed record DockScene(IReadOnlyList<DockSlotPlace> Slots, double PillStart, double PillLength)
{
    /// <summary>The end of the pill along the dock.</summary>
    public double PillEnd => PillStart + PillLength;
}

/// <summary>The dock's frame, its live layout, and what the pointer is over. Pure arithmetic in physical pixels.</summary>
public static class DockFrames
{
    /// <summary>The fixed window for a dock on <paramref name="area"/>, built around <see cref="DockLayout.Place"/>'s
    /// resting pill.</summary>
    public static DockFrame Place(ShellRect area, double scale, DockSettings settings, int icons, int dividers, int topInset)
    {
        ArgumentNullException.ThrowIfNull(settings);
        var geometry = DockLayout.Place(area, scale, settings, icons, dividers, topInset);
        var vertical = DockLayout.IsVertical(settings.Edge);
        var icon = geometry.IconPx;
        var pad = ShellLayout.Px(FlashTokens.Dock.PaddingEnds, scale);
        var raise = ShellLayout.Px(FlashTokens.Dock.IconRaise, scale);
        var margin = ShellLayout.Px(FlashTokens.Dock.EdgeMargin, scale);
        var thickness = DockLayout.Thickness(icon, scale);
        var rest = DockLayout.Length(icons, dividers, icon, settings, scale);
        var grow = settings.Magnify ? (int)Math.Ceiling(icon * settings.Magnification) : 0;
        var extra = settings.Magnify ? (int)DockMagnifier.ExtraLength(icon, settings.Magnification, icons) : 0;
        var head = Headroom(scale, grow, vertical);
        // A name pill over the first or last icon may reach past the pill's end; side docks overhang by its height.
        var overhang = vertical ? ShellLayout.Px(FlashTokens.Dock.TooltipHeight, scale) : ShellLayout.Px(FlashTokens.Dock.TooltipMaxWidth, scale) / 2;
        var across = margin + thickness + head;
        var top = area.Y + Math.Clamp(vertical ? topInset : 0, 0, area.Height);
        var alongStart = vertical ? top : area.X;
        var alongEnd = vertical ? area.Bottom : area.Right;
        var length = Math.Min(Math.Max(0, alongEnd - alongStart), rest + extra + (2 * overhang));
        var shown = geometry.Shown;
        var center = vertical ? shown.Y + (shown.Height / 2.0) : shown.X + (shown.Width / 2.0);
        var start = (int)Math.Round(center - (length / 2.0));
        start = Math.Clamp(start, alongStart, Math.Max(alongStart, alongEnd - length));
        var window = settings.Edge switch
        {
            DockEdge.Left => new ShellRect(area.X, start, across, length),
            DockEdge.Right => new ShellRect(area.Right - across, start, across, length),
            _ => new ShellRect(start, area.Bottom - across, length, across),
        };
        return new DockFrame(window, settings.Edge, icon, pad, thickness, margin, center - start, shown, raise);
    }

    /// <summary>The room inward of the pill: icon growth, the launch bounce and the name pill with its gaps (its
    /// width for a side dock, which shows names beside the icons).</summary>
    public static int Headroom(double scale, int grow, bool vertical) =>
        grow + ShellLayout.Px(FlashTokens.Dock.BounceHeight, scale) + (2 * ShellLayout.Px(FlashTokens.Dock.TooltipGap, scale))
        + ShellLayout.Px(vertical ? FlashTokens.Dock.TooltipMaxWidth : FlashTokens.Dock.TooltipHeight, scale);

    /// <summary>Lays the slots out from their live scales and lifts. <paramref name="scales"/> and
    /// <paramref name="lifts"/> run over the icons only (dividers skipped); the pill hugs the row and stays centred
    /// on <see cref="DockFrame.PillCenter"/>, so magnified icons widen it along the dock only.</summary>
    public static DockScene Layout(DockFrame frame, IReadOnlyList<bool> dividers, IReadOnlyList<double> scales, IReadOnlyList<double> lifts, int gapPx, int dividerPx)
    {
        ArgumentNullException.ThrowIfNull(dividers);
        ArgumentNullException.ThrowIfNull(scales);
        ArgumentNullException.ThrowIfNull(lifts);
        var sizes = new double[dividers.Count];
        var icon = 0;
        for (var i = 0; i < dividers.Count; i++)
        {
            sizes[i] = dividers[i] ? dividerPx : frame.IconPx * (icon < scales.Count ? scales[icon] : 1.0);
            icon += dividers[i] ? 0 : 1;
        }
        var content = sizes.Sum() + (Math.Max(0, sizes.Length - 1) * gapPx);
        var pillLength = content + (2 * frame.Padding);
        var pillStart = frame.PillCenter - (pillLength / 2);
        var slots = new DockSlotPlace[sizes.Length];
        var at = pillStart + frame.Padding;
        icon = 0;
        for (var i = 0; i < sizes.Length; i++)
        {
            var lift = dividers[i] ? 0 : (icon < lifts.Count ? lifts[icon] : 0);
            slots[i] = new DockSlotPlace(i, at + (sizes[i] / 2), sizes[i], frame.IconBase, lift, dividers[i]);
            at += sizes[i] + gapPx;
            icon += dividers[i] ? 0 : 1;
        }
        return new DockScene(slots, pillStart, pillLength);
    }

    /// <summary>Where the pointer is in icon units for <see cref="DockMagnifier.Scales"/>, from its edge-local
    /// along offset and the resting row (dividers count as no width, as the magnifier sees only icons).</summary>
    public static double PointerSlot(DockFrame frame, double along, int icons, int dividers, int gapPx, int dividerPx)
    {
        var rest = (icons * frame.IconPx) + (dividers * dividerPx) + (Math.Max(0, icons + dividers - 1) * gapPx);
        var start = frame.PillCenter - (rest / 2.0);
        return DockMagnifier.PointerSlot(along, start, frame.IconPx + gapPx);
    }

    /// <summary>The icon slot under an edge-local point, or -1: its column along the dock (half a gap either side)
    /// from the screen edge up to its lifted far side.</summary>
    public static int HitSlot(DockFrame frame, DockScene scene, double along, double across, int gapPx)
    {
        ArgumentNullException.ThrowIfNull(scene);
        if (across < 0)
        {
            return -1;
        }
        foreach (var slot in scene.Slots)
        {
            var half = (slot.Size + gapPx) / 2.0;
            if (!slot.Divider && along >= slot.Center - half && along < slot.Center + half
                && across < Math.Max(slot.Top, frame.Margin + frame.Thickness))
            {
                return slot.Item;
            }
        }
        return -1;
    }

    /// <summary>Whether an edge-local point is over the dock's content (the pill or an icon), so the window takes
    /// the pointer there; everywhere else the app beneath does.</summary>
    public static bool IsContent(DockFrame frame, DockScene scene, double along, double across, int gapPx)
    {
        ArgumentNullException.ThrowIfNull(scene);
        var overPill = along >= scene.PillStart && along < scene.PillEnd && across >= 0 && across < frame.Margin + frame.Thickness;
        return overPill || HitSlot(frame, scene, along, across, gapPx) >= 0;
    }

    /// <summary>The window-local part of the window that takes input and may draw (a window region does both): the
    /// whole window while the pointer plays over the dock or anything still moves (magnified icons, a bounce and the
    /// name pill reach into the headroom), at rest only the pill between <paramref name="pillStart"/> and
    /// <paramref name="pillEnd"/> with the reach of its shadow, and once fully hidden only the reveal strip along
    /// the pill. Everywhere else the apps beneath get the pointer, which a hit-test answer alone cannot give them
    /// across processes.</summary>
    public static ShellRect InputBand(DockFrame frame, double pillStart, double pillEnd, bool active, bool hidden, double scale) =>
        InputBand(frame, pillStart, pillEnd, active ? DockRegion.Active : hidden ? DockRegion.Hidden : DockRegion.Rest, scale);

    /// <summary>The window-local rectangle of a <see cref="DockRegion"/> (see the overload above).</summary>
    public static ShellRect InputBand(DockFrame frame, double pillStart, double pillEnd, DockRegion region, double scale)
    {
        if (region == DockRegion.Active)
        {
            return new ShellRect(0, 0, frame.Window.Width, frame.Window.Height);
        }
        if (region == DockRegion.Hidden)
        {
            var reveal = Math.Max(1, ShellLayout.Px(FlashTokens.Dock.RevealStrip, scale));
            return frame.ToWindow(Math.Max(0, pillStart), Math.Min(frame.AlongLength, pillEnd), 0, reveal);
        }
        var reach = ShellLayout.Px(FlashTokens.Dock.ShadowBlur + FlashTokens.Dock.ShadowOffset, scale);
        return frame.ToWindow(Math.Max(0, pillStart - reach), Math.Min(frame.AlongLength, pillEnd + reach), 0,
            Math.Min(frame.AcrossLength, frame.Margin + frame.Thickness + reach));
    }

    /// <summary>How far auto-hide slides the dock toward its edge when fully hidden: the pill, its margin and the
    /// shadow it casts, so nothing of it stays on screen.</summary>
    public static int SlideDistance(DockFrame frame, double scale) =>
        frame.Margin + frame.Thickness + ShellLayout.Px(FlashTokens.Dock.ShadowBlur + FlashTokens.Dock.ShadowOffset, scale);

    /// <summary>The name pill's rectangle (edge-local) for a slot, centred on it along the dock and kept inside the
    /// window; for a side dock it sits beside the icon instead.</summary>
    public static (double Along0, double Along1, double Across0, double Across1) TooltipSpan(DockFrame frame, DockSlotPlace slot, double width, double height, double gap)
    {
        if (frame.Vertical)
        {
            var near = Math.Max(slot.Top, frame.Margin + frame.Thickness) + gap;
            var a0 = Math.Clamp(slot.Center - (height / 2), 0, Math.Max(0, frame.AlongLength - height));
            return (a0, a0 + height, near, near + width);
        }
        var start = Math.Clamp(slot.Center - (width / 2), 0, Math.Max(0, frame.AlongLength - width));
        var bottom = Math.Max(slot.Top, frame.Margin + frame.Thickness) + gap;
        return (start, start + width, bottom, bottom + height);
    }
}
