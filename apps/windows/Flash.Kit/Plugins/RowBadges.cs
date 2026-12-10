namespace Flash.Kit.Plugins;

/// <summary>One badge chip on a plugin's list row.</summary>
/// <param name="Text">The chip's label.</param>
/// <param name="Tone">The tone of its fill, label and icon.</param>
/// <param name="Icon">The icon before the label, or null.</param>
public sealed record BadgeChip(string Text, MetricTone Tone, RowIcon? Icon);

/// <summary>The badge chips a plugin's list row draws where other rows show their kind.</summary>
public static class RowBadges
{
    /// <summary>
    /// The chips a row draws at most. The plugin protocol keeps four per row, so a longer list only comes from
    /// a newer core, and four short chips are what fit beside a row's title.
    /// </summary>
    public const int MaxPerRow = 4;

    /// <summary>
    /// The chips of <paramref name="badges"/> in their order, at most <see cref="MaxPerRow"/>. An icon takes
    /// its chip's tone, neutral included, and sits on the chip's own fill.
    /// </summary>
    public static IReadOnlyList<BadgeChip> ChipsOf(IReadOnlyList<PluginRowBadge>? badges)
    {
        if (badges is not { Count: > 0 })
        {
            return [];
        }
        var chips = new BadgeChip[Math.Min(badges.Count, MaxPerRow)];
        for (var i = 0; i < chips.Length; i++)
        {
            var badge = badges[i];
            var tone = PluginMetrics.ToneOf(badge.Tone);
            var icon = RowIcons.GlyphOf(badge.Icon) is { } glyph ? new RowIcon(glyph, tone) { HasOwnFill = true } : null;
            chips[i] = new BadgeChip(badge.Text, tone, icon);
        }
        return chips;
    }

    /// <summary>
    /// What a screen reader hears for a row: its <paramref name="title"/>, then its chips' labels in order.
    /// The Mac app reads a row's right-hand text after its title, and the chips stand where that text is.
    /// </summary>
    public static string SpokenName(string title, IReadOnlyList<BadgeChip> chips)
    {
        ArgumentNullException.ThrowIfNull(chips);
        var name = title;
        for (var i = 0; i < chips.Count; i++)
        {
            name = $"{name}, {chips[i].Text}";
        }
        return name;
    }
}
