namespace Flash.Kit.Plugins;

/// <summary>What a row icon is painted with.</summary>
public enum RowIconInk
{
    /// <summary>The secondary text colour: the row has no tone to show.</summary>
    Secondary,

    /// <summary>The badge text colour of the icon's tone.</summary>
    Tone,

    /// <summary>The selection's secondary text colour, which every theme pairs with the selection fill.</summary>
    Selected,

    /// <summary>The primary text colour: a row with no tone whose icon stands beside large primary text.</summary>
    Primary,

    /// <summary>A colour painted from code, <see cref="RowIcon.Rgb"/>.</summary>
    Painted,
}

/// <summary>A row's semantic icon as a card, the hero, a list row's badge or the empty state draws it.</summary>
/// <param name="Glyph">The Segoe Fluent Icons glyph.</param>
/// <param name="Tone">The tone the icon is painted in, or null for the secondary text colour.</param>
public sealed record RowIcon(string Glyph, MetricTone? Tone)
{
    /// <summary>
    /// A named colour as 0xRRGGBB in the panel's theme, painted over the tone; null in high contrast, which
    /// keeps the theme's brushes.
    /// </summary>
    public uint? Rgb { get; init; }

    /// <summary>Whether an icon with neither tone nor colour takes the primary text colour, not the secondary.</summary>
    public bool IsPrimary { get; init; }

    /// <summary>
    /// Whether the icon sits on a fill of its own (a well, a chip, an icon box), which a selection never
    /// covers, so a selected card leaves its paint alone.
    /// </summary>
    public bool HasOwnFill { get; init; }

    /// <summary>
    /// The paint for the card's state. The Mac app keeps the tone on a selected card; here a tone colour on
    /// the selection fill loses its contrast, so a selected card takes the selection's colour as its value
    /// text does, unless the icon has a fill of its own.
    /// </summary>
    public RowIconInk Ink(bool selected) =>
        selected && !HasOwnFill ? RowIconInk.Selected
        : Rgb is not null ? RowIconInk.Painted
        : Tone is not null ? RowIconInk.Tone
        : IsPrimary ? RowIconInk.Primary
        : RowIconInk.Secondary;
}

/// <summary>
/// The glyph a plugin's semantic icon name draws, in the system icon font a <c>FontIcon</c> uses by default.
/// The names and aliases are the Mac app's. The font has no exact match for some of them, so these take the
/// nearest glyph in meaning: partly-cloudy, cloud-sun and fog a cloud; rain and drizzle a drop; snow an
/// asterisk; storm and thunder a lightning bolt; wind the wind-direction arrow (the font has no wind glyph);
/// uv, sunrise and sunset the sun; bookmark a flag; code braces; a pin, a lock and a plus in a circle stand
/// for their filled or circled Mac symbols.
/// </summary>
public static class RowIcons
{
    /// <summary>Every name and alias the Mac app knows, lowercase, to its glyph.</summary>
    public static IReadOnlyDictionary<string, string> ByName { get; } = new Dictionary<string, string>(StringComparer.Ordinal)
    {
        ["check"] = "\uEC61",
        ["checkmark"] = "\uEC61",
        ["success"] = "\uEC61",
        ["alert"] = "\uF736",
        ["warning"] = "\uF736",
        ["error"] = "\uEB90",
        ["xmark"] = "\uEB90",
        ["failure"] = "\uEB90",
        ["info"] = "\uF167",
        ["code"] = "\uE943",
        ["trash"] = "\uE74D",
        ["delete"] = "\uE74D",
        ["search"] = "\uE721",
        ["magnifyingglass"] = "\uE721",
        ["folder"] = "\uE8B7",
        ["file"] = "\uE8A5",
        ["doc"] = "\uE8A5",
        ["document"] = "\uE8A5",
        ["globe"] = "\uE774",
        ["web"] = "\uE774",
        ["link"] = "\uE71B",
        ["star"] = "\uE735",
        ["clock"] = "\uE917",
        ["timer"] = "\uE917",
        ["terminal"] = "\uE756",
        ["key"] = "\uE72E",
        ["lock"] = "\uE72E",
        ["mail"] = "\uE715",
        ["envelope"] = "\uE715",
        ["calendar"] = "\uE787",
        ["user"] = "\uE77B",
        ["person"] = "\uE77B",
        ["gear"] = "\uE713",
        ["settings"] = "\uE713",
        ["plus"] = "\uECC8",
        ["add"] = "\uECC8",
        ["copy"] = "\uE8C8",
        ["clipboard"] = "\uE8C8",
        ["edit"] = "\uE70F",
        ["pencil"] = "\uE70F",
        ["refresh"] = "\uE72C",
        ["sync"] = "\uE72C",
        ["download"] = "\uE896",
        ["upload"] = "\uE898",
        ["bolt"] = "\uE945",
        ["tag"] = "\uE8EC",
        ["bookmark"] = "\uE7C1",
        ["sun"] = "\uE706",
        ["clear"] = "\uE706",
        ["clear-day"] = "\uE706",
        ["moon"] = "\uE708",
        ["clear-night"] = "\uE708",
        ["partly-cloudy"] = "\uE753",
        ["cloud-sun"] = "\uE753",
        ["cloud"] = "\uE753",
        ["cloudy"] = "\uE753",
        ["fog"] = "\uE753",
        ["drizzle"] = "\uEB42",
        ["rain"] = "\uEB42",
        ["snow"] = "\uEA38",
        ["storm"] = "\uE945",
        ["thunder"] = "\uE945",
        ["wind"] = "\uEBE6",
        ["drop"] = "\uEB42",
        ["humidity"] = "\uEB42",
        ["uv"] = "\uE706",
        ["sun-uv"] = "\uE706",
        ["gauge"] = "\uEC4A",
        ["speed"] = "\uEC4A",
        ["speedometer"] = "\uEC4A",
        ["barometer"] = "\uEC4A",
        ["pressure"] = "\uEC4A",
        ["thermometer"] = "\uE9CA",
        ["feels"] = "\uE9CA",
        ["sunrise"] = "\uE706",
        ["sunset"] = "\uE706",
        ["pin"] = "\uE841",
    };

    /// <summary>
    /// What a name the table does not hold draws, as the Mac app draws sparkles for it, so a plugin's newer
    /// icon name still marks its row.
    /// </summary>
    public const string Fallback = "\uF1BA";

    /// <summary>
    /// The glyph for <paramref name="name"/>, matched without case (invariant, so a Turkish locale still reads
    /// "INFO" as "info") or surrounding whitespace as the Mac app matches it; <see cref="Fallback"/> for an
    /// unknown name, and null for an empty one, which draws no icon.
    /// </summary>
    public static string? GlyphOf(string? name) =>
        string.IsNullOrWhiteSpace(name) ? null : ByName.GetValueOrDefault(name.Trim().ToLowerInvariant(), Fallback);

    /// <summary>
    /// The icon of a dashboard card, as the Mac app tints its KPI cards: the metric's tone, else the first
    /// badge's, and the secondary text colour when that tone is neutral.
    /// </summary>
    public static RowIcon? ForCard(PluginRichUiState rich, int row, PluginMetric? metric)
    {
        ArgumentNullException.ThrowIfNull(rich);
        if (GlyphOf(rich.IconsByRow.GetValueOrDefault(row)) is not { } glyph)
        {
            return null;
        }
        var tone = metric?.Tone
            ?? (rich.BadgesByRow.GetValueOrDefault(row) is { Count: > 0 } badges ? PluginMetrics.ToneOf(badges[0].Tone) : MetricTone.Neutral);
        return new RowIcon(glyph, tone == MetricTone.Neutral ? null : tone);
    }

    /// <summary>
    /// The icon of the hero, as the Mac app tints its banner: the metric's tone, a neutral one included, and
    /// the secondary text colour without a metric.
    /// </summary>
    public static RowIcon? ForHero(PluginRichUiState rich, int row, PluginMetric? metric)
    {
        ArgumentNullException.ThrowIfNull(rich);
        return GlyphOf(rich.IconsByRow.GetValueOrDefault(row)) is { } glyph ? new RowIcon(glyph, metric?.Tone) : null;
    }

    /// <summary>
    /// The icon over an empty view's title, in the secondary text colour as the Mac app tints it; null when
    /// the plugin names none.
    /// </summary>
    public static RowIcon? ForEmptyState(PluginEmptyState? empty) =>
        GlyphOf(empty?.Icon) is { } glyph ? new RowIcon(glyph, null) : null;
}
