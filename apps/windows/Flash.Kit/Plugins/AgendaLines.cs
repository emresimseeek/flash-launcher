using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>One drawn line of an agenda: a day heading, or a block row under it.</summary>
public readonly record struct AgendaLine(bool IsHeading, string Text, int Row);

/// <summary>
/// The lines an agenda draws under its hero banner. The core sends every day first, each with the number of
/// items it holds, then every item sorted by time within its day, so the items are dealt out to the days in
/// that order. A day with no items keeps its heading.
/// </summary>
public static class AgendaLines
{
    /// <summary>The agenda's headings and rows, leaving out <paramref name="heroRow"/>, which the banner shows.</summary>
    public static IReadOnlyList<AgendaLine> Of(IReadOnlyList<LayoutRecord> records, int rowCount, int heroRow)
    {
        var items = records.Where(r => r.Kind == LayoutRecordKind.Item).Select(r => r.Row).ToList();
        var lines = new List<AgendaLine>();
        void Add(uint row)
        {
            if (row < (uint)Math.Max(rowCount, 0) && (int)row != heroRow)
            {
                lines.Add(new(false, "", (int)row));
            }
        }

        if (records.Count == 0)
        {
            for (var row = 0u; row < (uint)Math.Max(rowCount, 0); row++)
            {
                Add(row);
            }
            return lines;
        }
        var next = 0;
        foreach (var day in records.Where(r => r.Kind == LayoutRecordKind.Section))
        {
            lines.Add(new(true, day.Text, -1));
            for (var i = 0u; i < day.Count && next < items.Count; i++)
            {
                Add(items[next++]);
            }
        }
        // Items the day counts leave over stay visible, under the last day.
        for (; next < items.Count; next++)
        {
            Add(items[next]);
        }
        return lines;
    }
}
