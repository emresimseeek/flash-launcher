namespace Flash.Kit.Launcher;

/// <summary>One piece of a row title: its text and whether it is a matched (bold) part.</summary>
public readonly record struct TitleRun(string Text, bool Matched);

/// <summary>Splits a title into plain and matched runs from the core's UTF-16 ranges.</summary>
public static class TitleRuns
{
    /// <summary>
    /// The runs of <paramref name="title"/>. A range that reaches outside the title, overlaps an earlier
    /// one or is empty is ignored, so a bad block never breaks a row.
    /// </summary>
    public static IReadOnlyList<TitleRun> Split(string title, IReadOnlyList<(ushort Start, ushort Length)> matches)
    {
        var runs = new List<TitleRun>();
        var at = 0;
        foreach (var (start, length) in matches.OrderBy(m => m.Start))
        {
            if (length == 0 || start < at || start + length > title.Length)
            {
                continue;
            }
            if (start > at)
            {
                runs.Add(new TitleRun(title[at..start], false));
            }
            runs.Add(new TitleRun(title.Substring(start, length), true));
            at = start + length;
        }
        if (at < title.Length || runs.Count == 0)
        {
            runs.Add(new TitleRun(title[at..], false));
        }
        return runs;
    }
}
