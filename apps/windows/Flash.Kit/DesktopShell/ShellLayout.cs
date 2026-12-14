using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>A screen rectangle in physical pixels.</summary>
public readonly record struct ShellRect(int X, int Y, int Width, int Height)
{
    /// <summary>The right edge (exclusive).</summary>
    public int Right => X + Width;

    /// <summary>The bottom edge (exclusive).</summary>
    public int Bottom => Y + Height;

    /// <summary>The rectangle from its edges.</summary>
    public static ShellRect FromEdges(int left, int top, int right, int bottom) => new(left, top, right - left, bottom - top);
}

/// <summary>
/// Where the island and the top bar go. Sizes are design tokens in device-independent pixels, turned into
/// physical pixels with the monitor's scale; the island sits centered just below the top edge, or just below
/// the bar when one shows on the same monitor, so the two never overlap.
/// </summary>
public static class ShellLayout
{
    /// <summary>How many frames the island's resize takes.</summary>
    public const int AnimationSteps = 8;

    /// <summary>The time between two frames of the resize, in ms.</summary>
    public const int AnimationFrameMs = 16;

    /// <summary>The bar's height in DIPs.</summary>
    public static double BarHeightDip => FlashTokens.Media.MenuTransportSize;

    /// <summary>The gap between the top edge (or the bar) and the island, in DIPs.</summary>
    public static double IslandGapDip => FlashTokens.Space.S;

    /// <summary>The compact island's height in DIPs.</summary>
    public static double CompactHeightDip => FlashTokens.Media.PillHeight + FlashTokens.Space.S;

    /// <summary>The island's size in DIPs for an activity, compact or expanded.</summary>
    public static (double Width, double Height) IslandSizeDip(IslandActivity activity, bool expanded)
    {
        if (expanded && IslandModel.CanExpand(activity))
        {
            return (FlashTokens.Dictation.PillWidth, FlashTokens.Media.MenuArtSize);
        }
        return activity == IslandActivity.None
            ? (FlashTokens.Media.ArtworkSize, CompactHeightDip)
            : (FlashTokens.Media.MenuWidth, CompactHeightDip);
    }

    /// <summary>A DIP length in physical pixels at <paramref name="scale"/> (a scale of zero or less reads as 1).</summary>
    public static int Px(double dip, double scale) => (int)Math.Round(dip * (scale > 0 ? scale : 1.0));

    /// <summary>The bar across the top of <paramref name="monitor"/>.</summary>
    public static ShellRect BarBounds(ShellRect monitor, double scale) =>
        new(monitor.X, monitor.Y, monitor.Width, Math.Min(monitor.Height, Px(BarHeightDip, scale)));

    /// <summary>The island on <paramref name="monitor"/>, below the bar when <paramref name="barShown"/>.</summary>
    public static ShellRect IslandBounds(ShellRect monitor, double scale, IslandActivity activity, bool expanded, bool barShown)
    {
        var (w, h) = IslandSizeDip(activity, expanded);
        var width = Math.Min(Px(w, scale), monitor.Width);
        var top = Math.Min(monitor.Bottom, monitor.Y + Px(IslandGapDip, scale) + (barShown ? BarBounds(monitor, scale).Height : 0));
        var height = Math.Max(0, Math.Min(Px(h, scale), monitor.Bottom - top));
        var x = monitor.X + ((monitor.Width - width) / 2);
        return new ShellRect(x, top, width, height);
    }

    /// <summary>How far below the top edge another top-center pill (the dictation one) must start so it clears the
    /// bar and the island; 0 when neither shows.</summary>
    public static int TopInset(ShellRect monitor, double scale, bool barShown, ShellRect? island)
    {
        var inset = barShown ? BarBounds(monitor, scale).Height : 0;
        if (island is { } r && r.Bottom > monitor.Y)
        {
            inset = Math.Max(inset, r.Bottom - monitor.Y);
        }
        return inset;
    }

    /// <summary>The ease-out curve of the resize (fast start, soft landing).</summary>
    public static double EaseOut(double t)
    {
        var x = 1.0 - Math.Clamp(t, 0.0, 1.0);
        return 1.0 - (x * x * x);
    }

    /// <summary>The frame <paramref name="step"/> of <see cref="AnimationSteps"/> between two rectangles.</summary>
    public static ShellRect Frame(ShellRect from, ShellRect to, int step)
    {
        var t = EaseOut(step / (double)AnimationSteps);
        static int Mix(int a, int b, double t) => (int)Math.Round(a + ((b - a) * t));
        return new ShellRect(Mix(from.X, to.X, t), Mix(from.Y, to.Y, t), Mix(from.Width, to.Width, t), Mix(from.Height, to.Height, t));
    }
}
