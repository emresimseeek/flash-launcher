namespace Flash.Kit.DesktopShell;

/// <summary>What an icon looks like as a whole, for the contrast halo: a coloured picture, or a single-colour glyph
/// that is dark or light and could vanish into a pill of the same tone.</summary>
public enum DockIconToneKind
{
    /// <summary>Coloured, or mid-grey: it reads on any pill.</summary>
    Color,

    /// <summary>A dark single-colour glyph.</summary>
    Dark,

    /// <summary>A light single-colour glyph.</summary>
    Light,
}

/// <summary>The halo behind an icon on the pill.</summary>
public enum DockIconHalo
{
    /// <summary>None: the icon reads on the pill as it is.</summary>
    None,

    /// <summary>The full halo behind a single-colour glyph of the pill's own tone.</summary>
    Strong,

    /// <summary>A softer luminous lift behind a dark coloured icon on a dark pill.</summary>
    Soft,
}

/// <summary>Sorts an icon's pixels into <see cref="DockIconToneKind"/> and says when it needs a halo.</summary>
public static class DockIconTone
{
    // A pixel counts once it is at least half covered; a glyph is single-colour when nearly all of those are grey.
    private const int CoveredAlpha = 128;
    private const double GreyChroma = 0.12;
    private const double GreyShare = 0.9;
    private const double DarkLuma = 0.3;
    private const double LightLuma = 0.75;
    // A coloured icon this dark on average (a terminal, a dark brand tile) still melts into a dark pill.
    private const double DimLuma = 0.22;

    /// <summary>The tone of premultiplied BGRA pixels.</summary>
    public static DockIconToneKind Of(ReadOnlySpan<byte> bgra)
    {
        var covered = 0;
        var grey = 0;
        var luma = 0.0;
        for (var i = 0; i + 3 < bgra.Length; i += 4)
        {
            var a = bgra[i + 3];
            if (a < CoveredAlpha)
            {
                continue;
            }
            // Back to straight colour before judging it.
            var b = bgra[i] / (double)a;
            var g = bgra[i + 1] / (double)a;
            var r = bgra[i + 2] / (double)a;
            covered++;
            var max = Math.Max(r, Math.Max(g, b));
            var min = Math.Min(r, Math.Min(g, b));
            if (max - min <= GreyChroma)
            {
                grey++;
            }
            luma += (0.2126 * r) + (0.7152 * g) + (0.0722 * b);
        }
        if (covered == 0 || grey < covered * GreyShare)
        {
            return DockIconToneKind.Color;
        }
        var mean = luma / covered;
        return mean <= DarkLuma ? DockIconToneKind.Dark : mean >= LightLuma ? DockIconToneKind.Light : DockIconToneKind.Color;
    }

    /// <summary>Whether a glyph of <paramref name="tone"/> needs a halo on a pill that is <paramref name="darkPill"/>:
    /// only a glyph of the pill's own tone, so dark pills show light glyphs bare and light pills dark ones.</summary>
    public static bool NeedsHalo(DockIconToneKind tone, bool darkPill) =>
        (tone == DockIconToneKind.Dark && darkPill) || (tone == DockIconToneKind.Light && !darkPill);

    /// <summary>The mean straight luminance (0 to 1) of the pixels that are at least half covered, or null when none are.</summary>
    public static double? MeanLuma(ReadOnlySpan<byte> bgra)
    {
        var covered = 0;
        var luma = 0.0;
        for (var i = 0; i + 3 < bgra.Length; i += 4)
        {
            var a = bgra[i + 3];
            if (a < CoveredAlpha)
            {
                continue;
            }
            covered++;
            luma += ((0.2126 * bgra[i + 2]) + (0.7152 * bgra[i + 1]) + (0.0722 * bgra[i])) / a;
        }
        return covered == 0 ? null : luma / covered;
    }

    /// <summary>The halo premultiplied BGRA pixels need on a pill that is <paramref name="darkPill"/>.</summary>
    public static DockIconHalo Halo(ReadOnlySpan<byte> bgra, bool darkPill)
    {
        var tone = Of(bgra);
        if (NeedsHalo(tone, darkPill))
        {
            return DockIconHalo.Strong;
        }
        return darkPill && tone == DockIconToneKind.Color && MeanLuma(bgra) is { } mean && mean <= DimLuma
            ? DockIconHalo.Soft
            : DockIconHalo.None;
    }

    /// <summary>Premultiplies straight-alpha BGRA in place; leaves pixels that are already premultiplied (no channel
    /// above its alpha anywhere) as they are. A bitmap whose alpha is zero everywhere while it has colour is a GDI
    /// bitmap with no alpha channel at all: it is made opaque instead of being erased to nothing. Returns whether it
    /// changed them.</summary>
    public static bool Premultiply(Span<byte> bgra)
    {
        var anyAlpha = false;
        var anyColor = false;
        for (var i = 0; i + 3 < bgra.Length && !anyAlpha; i += 4)
        {
            anyAlpha = bgra[i + 3] != 0;
            anyColor |= bgra[i] != 0 || bgra[i + 1] != 0 || bgra[i + 2] != 0;
        }
        if (!anyAlpha)
        {
            if (!anyColor)
            {
                return false;
            }
            for (var i = 3; i < bgra.Length; i += 4)
            {
                bgra[i] = byte.MaxValue;
            }
            return true;
        }
        var straight = false;
        for (var i = 0; i + 3 < bgra.Length && !straight; i += 4)
        {
            var a = bgra[i + 3];
            straight = bgra[i] > a || bgra[i + 1] > a || bgra[i + 2] > a;
        }
        if (!straight)
        {
            return false;
        }
        for (var i = 0; i + 3 < bgra.Length; i += 4)
        {
            var a = bgra[i + 3];
            bgra[i] = (byte)(((bgra[i] * a) + 127) / 255);
            bgra[i + 1] = (byte)(((bgra[i + 1] * a) + 127) / 255);
            bgra[i + 2] = (byte)(((bgra[i + 2] * a) + 127) / 255);
        }
        return true;
    }
}
