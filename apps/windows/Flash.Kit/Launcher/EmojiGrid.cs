using E = Flash.Design.FlashTokens.Emoji;

namespace Flash.Kit.Launcher;

/// <summary>A category pill over the emoji grid: the tag the core filters by, and its title.</summary>
/// <param name="Tag">The core's category tag; empty for every category.</param>
/// <param name="Title">The pill's title.</param>
public sealed record EmojiCategory(string Tag, string Title);

/// <summary>A skin tone the grid's people and hands take: the core's setting value, its title and a sample.</summary>
/// <param name="Value">The <c>emoji.skin_tone</c> value.</param>
/// <param name="Title">The tone's name.</param>
/// <param name="Sample">A waving hand in that tone.</param>
public sealed record EmojiSkinTone(string Value, string Title, string Sample);

/// <summary>
/// The emoji scope's grid: its category pills, its column count per window size and its arrow moves. The tiles
/// are the block's rows in the core's order, so a tile's index is its row.
/// </summary>
public static class EmojiGrid
{
    // The core parses these tags into its own category filter; the order is the pill bar's.
    private static readonly EmojiCategory[] _categories =
    [
        new("", "All"),
        new("smileys", "Smileys"),
        new("people", "People"),
        new("nature", "Nature"),
        new("food", "Food"),
        new("travel", "Travel"),
        new("activities", "Activities"),
        new("objects", "Objects"),
        new("symbols", "Symbols"),
        new("flags", "Flags"),
    ];

    // The core's tone names; the sample is the waving hand with that Fitzpatrick modifier.
    private static readonly EmojiSkinTone[] _skinTones =
    [
        new(DefaultSkinTone, "Default", "\U0001F44B"),
        new("light", "Light", "\U0001F44B\U0001F3FB"),
        new("medium_light", "Medium Light", "\U0001F44B\U0001F3FC"),
        new("medium", "Medium", "\U0001F44B\U0001F3FD"),
        new("medium_dark", "Medium Dark", "\U0001F44B\U0001F3FE"),
        new("dark", "Dark", "\U0001F44B\U0001F3FF"),
    ];

    /// <summary>The pills, "All" first.</summary>
    public static IReadOnlyList<EmojiCategory> Categories => _categories;

    /// <summary>The setting the core tones the grid's rows by; a change makes the shown results stale, so the
    /// grid binds the toned block the core sends next.</summary>
    public const string SkinToneKey = "emoji.skin_tone";

    /// <summary>The tone the core uses when none is set: no modifier.</summary>
    public const string DefaultSkinTone = "default";

    /// <summary>The tones in the Settings row's order, no modifier first.</summary>
    public static IReadOnlyList<EmojiSkinTone> SkinTones => _skinTones;

    /// <summary>The known tone <paramref name="value"/> names, or the default for an unknown or empty one, as the
    /// core falls back.</summary>
    public static string SkinToneOf(string? value) =>
        Array.Exists(_skinTones, t => t.Value == value) ? value! : DefaultSkinTone;

    /// <summary>The grid's line when the query or category leaves no emoji.</summary>
    public const string EmptyLine = "No emojis found";

    /// <summary>The preview bar's word beside the Tab keycap: Tab steps the category.</summary>
    public const string CategoryHint = "Category";

    /// <summary>The tiles in one grid line for the launcher's window size.</summary>
    public static int Columns(LauncherWindowSize size) => size switch
    {
        LauncherWindowSize.Compact => (int)E.CompactColumns,
        LauncherWindowSize.Large => (int)E.LargeColumns,
        _ => (int)E.Columns,
    };

    /// <summary>The tag <paramref name="delta"/> pills from <paramref name="tag"/>, wrapping at both ends; an
    /// unknown tag counts as "All".</summary>
    public static string StepCategory(string tag, int delta)
    {
        var current = Array.FindIndex(_categories, c => c.Tag == tag);
        var count = _categories.Length;
        var next = ((Math.Max(current, 0) + delta) % count + count) % count;
        return _categories[next].Tag;
    }

    /// <summary>
    /// The tile an arrow selects: Left and Right step one tile and stop at the ends; Up and Down step one line,
    /// and Down from a line above the last, partial one lands on the last tile rather than staying put.
    /// </summary>
    public static int Move(int current, GridMove move, int count, int columns)
    {
        if (count <= 0)
        {
            return 0;
        }
        var cols = Math.Max(1, columns);
        var at = Math.Clamp(current, 0, count - 1);
        return move switch
        {
            GridMove.Left => Math.Max(0, at - 1),
            GridMove.Right => Math.Min(count - 1, at + 1),
            GridMove.Up => at >= cols ? at - cols : at,
            _ => at + cols < count ? at + cols : at / cols < (count - 1) / cols ? count - 1 : at,
        };
    }

    /// <summary>The grid lines <paramref name="count"/> tiles fill.</summary>
    public static int Lines(int count, int columns) => count <= 0 ? 0 : ((count - 1) / Math.Max(1, columns)) + 1;

    /// <summary>The emoji's shortcode as the preview bar shows it: its name in lower case, words joined by
    /// underscores, between colons.</summary>
    public static string Shortcode(string name) =>
        name.Length == 0 ? "" : $":{name.ToLowerInvariant().Replace(' ', '_')}:";
}
