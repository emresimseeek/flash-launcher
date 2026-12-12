using Flash.Design;
using B = Flash.Design.FlashTokens.Color.Badge;
using P = Flash.Design.FlashTokens.Color.AccentPalette;

namespace Flash.Kit.Plugins;

/// <summary>The theme a visual primitive paints in: code colours follow it, high contrast uses theme brushes.</summary>
public readonly record struct VisualTheme(bool Dark, bool HighContrast);

/// <summary>
/// The colours code paints on visual primitives, as 0xRRGGBB from the accent palette tokens in the panel's
/// theme. The Mac app ramps its gauges and bars through three stops per tone and its UV arc through five;
/// these are the closest accent tokens to those stops. High contrast does not use them: the views fall
/// back to the theme brushes of their styles there.
/// </summary>
public static class VisualPalette
{
    /// <summary>The ramp colour at <paramref name="t"/> (0..1) for a primitive's <paramref name="tone"/>.</summary>
    public static uint Ramp(uint tone, double t, bool dark) => tone switch
    {
        5 => Sample([P.Purple.FillPressed, P.Purple.Fill, P.Pink.Fill], t, dark),
        3 or 6 => Sample([P.Blue.Fill, P.Yellow.Fill, P.Orange.Fill], t, dark),
        _ => Sample([P.Blue.FillPressed, P.Blue.Fill, P.Green.Fill], t, dark),
    };

    /// <summary>The UV spectrum at <paramref name="t"/> (0..1): low green to extreme purple.</summary>
    public static uint Spectrum(double t, bool dark) =>
        Sample([P.Green.Fill, P.Yellow.Fill, P.Orange.Fill, P.Red.Fill, P.Purple.Fill], t, dark);

    /// <summary>
    /// The tint a semantic backdrop token washes the top of the panel with, or null for an unknown token.
    /// </summary>
    public static uint? Backdrop(uint tokenId, bool dark)
    {
        ThemedColor? role = tokenId switch
        {
            1 => P.Blue.Fill,
            2 => P.Purple.FillPressed,
            3 => P.Graphite.Fill,
            4 => P.Blue.FillPressed,
            5 => P.Blue.Text,
            6 => P.Purple.Fill,
            7 => P.Graphite.FillPressed,
            8 => FlashTokens.Color.Accent.Fill,
            _ => null,
        };
        return role is { } r ? Of(r, dark) : null;
    }

    /// <summary>The badge fill and label roles of a primitive's <paramref name="tone"/>, as row badges paint it.</summary>
    public static (ThemedColor Fill, ThemedColor Label) Badge(uint tone) => PluginMetrics.ToneOf(tone) switch
    {
        MetricTone.Accent => (B.AccentBg, B.AccentFg),
        MetricTone.Success => (B.SuccessBg, B.SuccessFg),
        MetricTone.Warning => (B.WarningBg, B.WarningFg),
        MetricTone.Danger => (B.DangerBg, B.DangerFg),
        MetricTone.Purple => (B.PurpleBg, B.PurpleFg),
        MetricTone.Orange => (B.OrangeBg, B.OrangeFg),
        _ => (B.NeutralBg, B.NeutralFg),
    };

    /// <summary>A plugin's <c>#RRGGBB</c> colour (a contrast preview's), or null when it is not one.</summary>
    public static uint? ParseHex(string hex)
    {
        var raw = hex.StartsWith('#') ? hex[1..] : hex;
        return raw.Length == 6 && uint.TryParse(raw, System.Globalization.NumberStyles.HexNumber, null, out var rgb)
            ? rgb
            : null;
    }

    /// <summary>The value of <paramref name="role"/> in the panel's theme, after the chosen theme and accent replaced
    /// a base role token.</summary>
    public static uint Of(ThemedColor role, bool dark)
    {
        var themed = Look.ActiveTheme.Current.Remap(role);
        return dark ? themed.Dark : themed.Light;
    }

    /// <summary>The colour <paramref name="t"/> (0..1) of the way from <paramref name="a"/> to <paramref name="b"/>.</summary>
    public static uint Lerp(uint a, uint b, double t)
    {
        var f = Math.Clamp(t, 0.0, 1.0);
        uint Channel(int shift)
        {
            var from = (int)((a >> shift) & 0xFF);
            var to = (int)((b >> shift) & 0xFF);
            return (uint)Math.Round(from + ((to - from) * f)) << shift;
        }
        return Channel(16) | Channel(8) | Channel(0);
    }

    private static uint Sample(ThemedColor[] stops, double t, bool dark)
    {
        var scaled = Math.Clamp(t, 0.0, 1.0) * (stops.Length - 1);
        var low = Math.Min((int)scaled, stops.Length - 2);
        return Lerp(Of(stops[low], dark), Of(stops[low + 1], dark), scaled - low);
    }
}

/// <summary>How a primitive's text splits into the lines its readout draws, as the Mac app splits it.</summary>
public static class VisualReadout
{
    /// <summary>
    /// An arc's label <c>"UV 3 · Moderate"</c> reads as a large <c>3</c> over <c>Moderate</c>; a label
    /// without the separator is all large.
    /// </summary>
    public static (string Value, string Category) Arc(string label)
    {
        var pieces = label.Split('·').Select(p => p.Trim()).ToArray();
        return pieces.Length >= 2 ? (pieces[0].Replace("UV ", "", StringComparison.Ordinal), pieces[1]) : (label, "");
    }

    /// <summary>
    /// A compass shows its sublabel's first word large (the speed) over the rest and its label
    /// (<c>"12 km/h"</c>, <c>"NW"</c> reads <c>12</c> over <c>km/h · NW</c>); without a sublabel the label
    /// is the large line.
    /// </summary>
    public static (string Primary, string Secondary) Compass(string label, string sublabel)
    {
        var text = sublabel.Length == 0 ? label : sublabel;
        var parts = text.Split(' ', 2);
        var secondary = parts.Length > 1 ? $"{parts[1]} · {label}" : sublabel.Length == 0 ? "" : label;
        return (parts[0], secondary);
    }

    /// <summary>A contrast preview's WCAG grade: the best level its flags pass.</summary>
    public static string Grade(PluginContrast contrast) =>
        contrast.PassesAAANormal ? "AAA" : contrast.PassesAANormal ? "AA" : contrast.PassesAALarge ? "AA Large" : "Fail";

    /// <summary>The screen reader name of a compass: its label, its bearing, its sublabel.</summary>
    public static string CompassName(PluginCompass compass) =>
        string.Join(' ', new[] { compass.Label, $"{compass.Degrees} degrees", compass.Sublabel }.Where(s => s.Length > 0));

    /// <summary>The letters a compass rose draws at north, east, south and west.</summary>
    public static readonly IReadOnlyList<string> CompassLetters = ["N", "E", "S", "W"];

    /// <summary>The screen reader name of an image preview: its caption, or what it is when it has none.</summary>
    public static string ImageName(string caption) => caption.Length == 0 ? "Image preview" : caption;

    /// <summary>The screen reader name of the block's progress bar: its label, or its share done.</summary>
    public static string ProgressName(PluginProgress progress) =>
        progress.Label.Length == 0 ? $"{progress.Permille / 10}%" : progress.Label;

    /// <summary>The screen reader name of a span between two labels, a range bar's or a timeline's.</summary>
    public static string RangeName(string low, string high) => $"{low} to {high}";
}
