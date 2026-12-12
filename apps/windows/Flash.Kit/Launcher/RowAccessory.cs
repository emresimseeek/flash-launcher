using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;

namespace Flash.Kit.Launcher;

/// <summary>The words at a row's right edge. A row's accessory (a keyword, an inline script command's live output
/// line) takes the kind label's place, as on the Mac; a row without one shows its kind.</summary>
public static class RowAccessory
{
    /// <summary>The accessory's first line, or the kind label when the row has no accessory.</summary>
    public static string Label(ResultRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        return Line(record.Accessory) is { Length: > 0 } line ? line : KindLabels.For(record.Kind);
    }

    /// <summary>Whether the right edge shows row data (which may be long and change over time) rather than a kind.</summary>
    public static bool IsAccessory(ResultRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        return Line(record.Accessory).Length > 0;
    }

    /// <summary>The widest the accessory may draw in a row <paramref name="rowWidth"/> wide: what the title's share
    /// leaves, so a long script output never pushes the title out. A list not laid out yet has no width, and a cap of
    /// zero would hide the line, so it gets no cap until the next fill.</summary>
    public static double MaxWidth(double rowWidth) =>
        rowWidth > 0 ? rowWidth * (1 - FlashTokens.Launcher.TitleMaxFraction) : double.PositiveInfinity;

    // An inline script's output may carry several lines; the row shows the first one.
    private static string Line(string accessory)
    {
        var text = accessory.AsSpan().Trim();
        var end = text.IndexOfAny('\r', '\n');
        return (end < 0 ? text : text[..end]).TrimEnd().ToString();
    }
}
