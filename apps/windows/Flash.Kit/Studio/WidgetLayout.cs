using System.Globalization;
using System.Text.Json;

namespace Flash.Kit.Studio;

/// <summary>
/// Splits the core's laid-out cards into pages of rows. The core solves the 12-column spans and row
/// indices but does not send page numbers, so a row ends where the row index changes or the next span
/// would pass 12 columns, and a page holds one row (strip) or two (grid).
/// </summary>
public static class WidgetLayout
{
    /// <summary>Pages of rows of cards for <paramref name="layout"/> (<c>"strip"</c> or <c>"grid"</c>).</summary>
    public static IReadOnlyList<IReadOnlyList<IReadOnlyList<WidgetCard>>> Partition(IReadOnlyList<WidgetCard> cards, string layout)
    {
        var pages = new List<IReadOnlyList<IReadOnlyList<WidgetCard>>>();
        if (cards.Count == 0)
        {
            return pages;
        }
        var rowsPerPage = string.Equals(layout, WidgetValues.LayoutGrid, StringComparison.Ordinal) ? 2 : 1;
        var page = new List<IReadOnlyList<WidgetCard>>();
        var row = new List<WidgetCard>();
        var rowSpan = 0;
        int? rowIndex = null;

        void FlushRow()
        {
            if (row.Count == 0)
            {
                return;
            }
            page.Add(row);
            row = [];
            rowSpan = 0;
            if (page.Count >= rowsPerPage)
            {
                pages.Add(page);
                page = [];
            }
        }

        foreach (var card in cards)
        {
            var span = SpanOf(card);
            var rowChanged = rowIndex is { } current && card.RowIndex != current;
            if (rowChanged || (row.Count > 0 && rowSpan + span > WidgetValues.Columns))
            {
                FlushRow();
            }
            row.Add(card);
            rowSpan += span;
            rowIndex = card.RowIndex;
        }
        FlushRow();
        if (page.Count > 0)
        {
            pages.Add(page);
        }
        return pages;
    }

    /// <summary>The card's span clamped to <c>1..=12</c>; a missing span counts as a quarter row.</summary>
    public static int SpanOf(WidgetCard card) =>
        card.ColSpan == 0 ? WidgetValues.Columns / 4 : Math.Clamp((int)card.ColSpan, 1, WidgetValues.Columns);

    /// <summary>True when the quiet slot keycap shows in the card header.</summary>
    public static bool ShowsQuietKeycap(string mode) =>
        string.Equals(mode, WidgetValues.ShortcutsAlways, StringComparison.Ordinal);

    /// <summary>True when the bold <c>Alt+N</c> overlay keycap shows: only while Alt is held in hold mode.</summary>
    public static bool ShowsOverlayKeycap(string mode, bool altHeld) =>
        altHeld && string.Equals(mode, WidgetValues.ShortcutsOnModifier, StringComparison.Ordinal);
}

/// <summary>Typed reads of a card payload or widget config element; every read tolerates a missing or mistyped field.</summary>
public static class WidgetPayload
{
    /// <summary>The string field <paramref name="name"/>, or <paramref name="fallback"/>.</summary>
    public static string Str(JsonElement e, string name, string fallback = "") =>
        Field(e, name) is { ValueKind: JsonValueKind.String } v ? v.GetString() ?? fallback : fallback;

    /// <summary>The integer field <paramref name="name"/> (a number or a numeric string), or <paramref name="fallback"/>.</summary>
    public static long Int(JsonElement e, string name, long fallback = 0) => Field(e, name) switch
    {
        { ValueKind: JsonValueKind.Number } v when v.TryGetInt64(out var n) => n,
        { ValueKind: JsonValueKind.Number } v => (long)v.GetDouble(),
        { ValueKind: JsonValueKind.String } v when long.TryParse(v.GetString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n) => n,
        _ => fallback,
    };

    /// <summary>The integer field <paramref name="name"/>, or null when it is missing or null.</summary>
    public static long? IntOrNull(JsonElement e, string name) =>
        Field(e, name) is { ValueKind: JsonValueKind.Number } v && v.TryGetInt64(out var n) ? n : null;

    /// <summary>The boolean field <paramref name="name"/>, or <paramref name="fallback"/>.</summary>
    public static bool Bool(JsonElement e, string name, bool fallback = false) => Field(e, name) switch
    {
        { ValueKind: JsonValueKind.True } => true,
        { ValueKind: JsonValueKind.False } => false,
        _ => fallback,
    };

    /// <summary>The object field <paramref name="name"/>, or an undefined element.</summary>
    public static JsonElement Obj(JsonElement e, string name) =>
        Field(e, name) is { ValueKind: JsonValueKind.Object } v ? v : default;

    /// <summary>The elements of array field <paramref name="name"/> (empty when missing).</summary>
    public static IReadOnlyList<JsonElement> Arr(JsonElement e, string name) =>
        Field(e, name) is { ValueKind: JsonValueKind.Array } v ? [.. v.EnumerateArray()] : [];

    private static JsonElement? Field(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) ? v : null;
}
