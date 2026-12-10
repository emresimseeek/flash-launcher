using Flash.Design;
using P = Flash.Design.FlashTokens.Color.Visual;

namespace Flash.Kit.Plugins;

/// <summary>
/// How the visual dashboard's parts tint a row's icon, each by the Mac app's rule for that part. Weather and
/// transfer names draw in their own colour there; the icon font draws one colour, so a name the Mac draws in
/// several takes the one of them that names what its glyph shows.
/// </summary>
public static class VisualIcons
{
    /// <summary>
    /// The palette colour a named icon draws in whatever part shows it, or null for a name with no colour of
    /// its own, which takes the part's fallback. Sun, UV and lightning are gold; clouds and fog silver;
    /// rain, drops, wind and snow sky blue; download cyan; a moon indigo; upload violet.
    /// </summary>
    public static ThemedColor? PaletteOf(string? name) => name?.Trim().ToLowerInvariant() switch
    {
        "sun" or "clear" or "clear-day" or "uv" or "sun-uv" or "storm" or "thunder" => P.SunGold,
        "moon" or "clear-night" => P.NightIndigo,
        "partly-cloudy" or "cloud-sun" or "cloud" or "cloudy" or "fog" => P.CloudSilver,
        "drizzle" or "rain" or "drop" or "humidity" or "wind" or "snow" => P.RainSkyBlue,
        "download" => P.DownloadCyan,
        "upload" => P.UploadViolet,
        _ => null,
    };

    /// <summary>
    /// The icon in a visual card's header or a telemetry cell, left of its label: the name's colour, else the
    /// secondary text colour.
    /// </summary>
    public static RowIcon? ForCardHeader(PluginRichUiState rich, int row, VisualTheme theme)
    {
        ArgumentNullException.ThrowIfNull(rich);
        return Named(rich.IconsByRow.GetValueOrDefault(row), null, theme);
    }

    /// <summary>A range row's icon between its day and its bar: the name's colour, else gold.</summary>
    public static RowIcon? ForRange(PluginRichUiState rich, int row, VisualTheme theme)
    {
        ArgumentNullException.ThrowIfNull(rich);
        return Named(rich.IconsByRow.GetValueOrDefault(row), P.SunGold, theme);
    }

    /// <summary>
    /// A strip tile's icon between its label and its value: the name's colour, else the badge text colour
    /// of the item's tone, neutral included. The tile is a well, so a selected card leaves it.
    /// </summary>
    public static RowIcon? ForStrip(PluginStripItem item, VisualTheme theme)
    {
        ArgumentNullException.ThrowIfNull(item);
        return Named(item.Icon, null, theme) is { } icon
            ? icon with { Tone = PluginMetrics.ToneOf(item.Tone), HasOwnFill = true }
            : null;
    }

    /// <summary>
    /// A plain row's icon in its box: the first badge's tone, the secondary text colour for a neutral one,
    /// as a KPI card without a metric paints it. The box is filled with that tone, so a selected row leaves
    /// the icon; in high contrast the box is clear and the icon follows the selection.
    /// </summary>
    public static RowIcon? ForSecondary(PluginRichUiState rich, int row, VisualTheme theme) =>
        RowIcons.ForCard(rich, row, null) is { } icon ? icon with { HasOwnFill = !theme.HighContrast } : null;

    /// <summary>
    /// Whether the hero draws as the Mac app's atmospheric header: a backdrop washes the dashboard and the
    /// hero has no line. A hero with a visual draws as that visual's card before this is asked.
    /// </summary>
    public static bool IsAtmosphericHero(PluginVisualsState visuals, PluginMetric? metric)
    {
        ArgumentNullException.ThrowIfNull(visuals);
        // The Mac app asks whether the hero's line is missing; this metric carries a missing line as an empty
        // one, as the Mac app never keeps an empty line.
        return visuals.Backdrop is not null && (metric is null || metric.Sparkline.Count == 0);
    }

    /// <summary>
    /// The dashboard hero's icon. The atmospheric header draws the name's colour, else the primary text
    /// colour of its title; the banner keeps the metric's tone.
    /// </summary>
    public static RowIcon? ForDashboardHero(PluginRichUiState rich, int row, PluginMetric? metric, VisualTheme theme)
    {
        ArgumentNullException.ThrowIfNull(rich);
        if (!IsAtmosphericHero(rich.Visuals, metric))
        {
            return RowIcons.ForHero(rich, row, metric);
        }
        return Named(rich.IconsByRow.GetValueOrDefault(row), null, theme) is { } icon ? icon with { IsPrimary = true } : null;
    }

    private static RowIcon? Named(string? name, ThemedColor? fallback, VisualTheme theme)
    {
        if (RowIcons.GlyphOf(name) is not { } glyph)
        {
            return null;
        }
        var color = PaletteOf(name) ?? fallback;
        return new RowIcon(glyph, null)
        {
            Rgb = theme.HighContrast || color is not { } c ? null : VisualPalette.Of(c, theme.Dark),
        };
    }
}
