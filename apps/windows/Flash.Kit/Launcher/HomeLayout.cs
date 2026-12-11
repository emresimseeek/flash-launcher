using Flash.Core;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Launcher;

/// <summary>What one line of the home list is.</summary>
public enum HomeLine
{
    /// <summary>A row of the block (selectable).</summary>
    Row,
    /// <summary>The "Pinned" header.</summary>
    PinnedHeader,
    /// <summary>The "Recent" header.</summary>
    RecentHeader,
    /// <summary>The "Suggested" header.</summary>
    SuggestedHeader,
    /// <summary>The cold-start hint under Flash's own row.</summary>
    Hint,
}

/// <summary>One line of the home list; <see cref="Row"/> is the block row for <see cref="HomeLine.Row"/>, else -1.</summary>
public readonly record struct HomeItem(HomeLine Line, int Row);

/// <summary>
/// The home block's sections as display lines (pure): Flash's own rows with no header, then "Pinned" and
/// "Suggested" when they have rows. Headers and the hint are never selectable, so the session's selection
/// stays a block row and only the window maps it to a list index.
/// </summary>
public static class HomeLayout
{
    /// <summary>The pinned section's header.</summary>
    public const string PinnedTitle = "Pinned";

    /// <summary>The recent section's header.</summary>
    public const string RecentTitle = "Recent";

    /// <summary>The suggested section's header.</summary>
    public const string SuggestedTitle = "Suggested";

    /// <summary>The cold-start line: any row's actions panel can pin it.</summary>
    public const string ColdStartHint = "Pin anything with Ctrl+K";

    /// <summary>A cold start: Flash's own row and nothing pinned, recent, or suggested.</summary>
    public static bool ShowsHint(HomeSections s) =>
        s.FlashRows > 0 && s.Pinned == 0 && s.Recent == 0 && s.Suggested == 0;

    /// <summary>The display lines for <paramref name="s"/> over a block of <paramref name="count"/> rows.</summary>
    public static IReadOnlyList<HomeItem> Items(HomeSections s, int count)
    {
        var items = new List<HomeItem>();
        var flash = Math.Clamp(s.FlashRows, 0, count);
        var pinned = Math.Clamp(s.Pinned, 0, count - flash);
        var recent = Math.Clamp(s.Recent, 0, count - flash - pinned);
        var suggested = Math.Clamp(s.Suggested, 0, count - flash - pinned - recent);
        for (var i = 0; i < flash; i++)
        {
            items.Add(new(HomeLine.Row, i));
        }
        if (ShowsHint(s) && flash > 0)
        {
            items.Add(new(HomeLine.Hint, -1));
        }
        if (pinned > 0)
        {
            items.Add(new(HomeLine.PinnedHeader, -1));
            for (var i = 0; i < pinned; i++)
            {
                items.Add(new(HomeLine.Row, flash + i));
            }
        }
        if (recent > 0)
        {
            items.Add(new(HomeLine.RecentHeader, -1));
            for (var i = 0; i < recent; i++)
            {
                items.Add(new(HomeLine.Row, flash + pinned + i));
            }
        }
        if (suggested > 0)
        {
            items.Add(new(HomeLine.SuggestedHeader, -1));
            for (var i = 0; i < suggested; i++)
            {
                items.Add(new(HomeLine.Row, flash + pinned + recent + i));
            }
        }
        return items;
    }

    /// <summary>The list index of block row <paramref name="row"/>, or -1.</summary>
    public static int ListIndexOf(IReadOnlyList<HomeItem> items, int row)
    {
        for (var i = 0; i < items.Count; i++)
        {
            if (items[i].Line == HomeLine.Row && items[i].Row == row)
            {
                return i;
            }
        }
        return -1;
    }

    /// <summary>The block row at list index <paramref name="index"/>, or -1 for a header, the hint or out of range.</summary>
    public static int RowAt(IReadOnlyList<HomeItem> items, int index) =>
        index >= 0 && index < items.Count && items[index].Line == HomeLine.Row ? items[index].Row : -1;

    /// <summary>The panel content for these lines: rows, headers, the gaps above headers that are not the
    /// first line, and the hint.</summary>
    public static PanelContent.Home Content(IReadOnlyList<HomeItem> items)
    {
        var rows = items.Count(i => i.Line == HomeLine.Row);
        var headers = items.Count(i => i.Line is HomeLine.PinnedHeader or HomeLine.RecentHeader or HomeLine.SuggestedHeader);
        var gaps = headers - (items.Count > 0 && items[0].Line is HomeLine.PinnedHeader or HomeLine.RecentHeader or HomeLine.SuggestedHeader ? 1 : 0);
        return new PanelContent.Home(rows, headers, gaps, items.Any(i => i.Line == HomeLine.Hint));
    }

    /// <summary>The height of the list part of the home, between the top padding and the bottom padding.</summary>
    public static double ListHeight(PanelContent.Home home) =>
        (home.Headers * L.SectionHeaderHeight) + (home.Gaps * L.SectionGap)
        + (Math.Min(Math.Max(home.RowCount, 0), L.MaxVisibleRows) * L.RowHeight)
        + (home.Hint ? L.RowHeight : 0);
}
