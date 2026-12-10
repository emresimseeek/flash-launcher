using Flash.Core;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Plugins;

/// <summary>
/// The featured hero row of a list, agenda or dashboard block. The core keeps the row in the block at its
/// own index and names it in a hero record; the app lifts it out to a banner on top, so it shows once.
/// </summary>
public static class PluginHero
{
    /// <summary>
    /// The banner takes the place of this many list rows, so the panel, whose height counts whole rows,
    /// keeps its size and the rows below it stay whole.
    /// </summary>
    public const int RowSlots = 3;

    /// <summary>The list rows a panel shows below the banner.</summary>
    public const int ListRowsBelow = (int)L.MaxVisibleRows - RowSlots;

    /// <summary>The banner's height.</summary>
    public const double Height = RowSlots * L.RowHeight;

    /// <summary>The hero's block row, or -1 when the core named none inside the block.</summary>
    public static int RowOf(IReadOnlyList<LayoutRecord> records, int rowCount)
    {
        foreach (var record in records)
        {
            if (record.Kind == LayoutRecordKind.Hero && record.Row < (uint)Math.Max(rowCount, 0))
            {
                return (int)record.Row;
            }
        }
        return -1;
    }

    /// <summary>The rows the panel makes room for: the banner's slots and the list below it, or the block.</summary>
    public static int PanelRows(int blockCount, bool hasHero) =>
        hasHero ? RowSlots + Math.Clamp(blockCount - 1, 0, ListRowsBelow) : blockCount;

    /// <summary>The list items of a block with a hero: every item but the hero row, and no header left empty by it.</summary>
    public static IReadOnlyList<PluginListItem> ListItemsWithout(IReadOnlyList<PluginListItem> items, int heroRow)
    {
        var kept = new List<PluginListItem>(items.Count);
        for (var i = 0; i < items.Count; i++)
        {
            var item = items[i];
            if (!item.IsHeader)
            {
                if (item.Row != heroRow)
                {
                    kept.Add(item);
                }
                continue;
            }
            var next = i + 1;
            var hasRows = false;
            for (; next < items.Count && !items[next].IsHeader; next++)
            {
                hasRows |= items[next].Row != heroRow;
            }
            if (hasRows)
            {
                kept.Add(item);
            }
        }
        return kept;
    }
}
