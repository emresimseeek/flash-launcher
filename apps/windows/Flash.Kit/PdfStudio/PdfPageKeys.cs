namespace Flash.Kit.PdfStudio;

/// <summary>What an edit did to the document's pages.</summary>
public enum PdfPageChangeKind
{
    /// <summary>No page changed (new metadata).</summary>
    None,
    /// <summary>The listed pages were turned: their look changed, their text did not.</summary>
    Turned,
    /// <summary>Something was drawn over the listed pages (a stamp): their look and text changed.</summary>
    Drawn,
    /// <summary>The pages were put in a new order, which may repeat or leave out pages.</summary>
    Reordered,
    /// <summary>Other PDFs' pages were added after the first <see cref="PdfPageChange.Pages"/>[0] pages.</summary>
    Appended,
}

/// <summary>What an edit did to the pages, so unchanged pages keep their thumbnail and text.</summary>
/// <param name="Kind">The kind of change.</param>
/// <param name="Pages">For a turn or a stamp the 1-based pages it touched; for a reorder the 1-based source
/// pages in their new order; for an append the page count before it.</param>
public sealed record PdfPageChange(PdfPageChangeKind Kind, IReadOnlyList<int> Pages)
{
    /// <summary>No page changed.</summary>
    public static PdfPageChange None { get; } = new(PdfPageChangeKind.None, []);

    /// <summary>1-based <paramref name="page"/> was turned.</summary>
    public static PdfPageChange Turned(int page) => new(PdfPageChangeKind.Turned, [page]);

    /// <summary>A stamp went over the pages <paramref name="spec"/> selects, or every page when it is blank.</summary>
    public static PdfPageChange Stamped(string spec, int pageCount)
    {
        IReadOnlyList<int> pages = string.IsNullOrWhiteSpace(spec) ? [.. Enumerable.Range(1, Math.Max(pageCount, 0))] : PdfPageRange.Check(spec, pageCount).Pages;
        return new(PdfPageChangeKind.Drawn, pages);
    }

    /// <summary>The pages now follow <paramref name="edit"/>'s order.</summary>
    public static PdfPageChange Reordered(PdfPageEdit edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        return new(PdfPageChangeKind.Reordered, edit.Order);
    }

    /// <summary>Pages were added after the first <paramref name="pageCount"/>.</summary>
    public static PdfPageChange Appended(int pageCount) => new(PdfPageChangeKind.Appended, [pageCount]);
}

/// <summary>
/// A key per page for its look (the thumbnail) and its text. An edit gives new keys only to the pages it
/// changed, so a cache keyed by them stays valid for every other page, wherever a reorder moved it.
/// </summary>
public sealed class PdfPageKeys
{
    private long _next = 1;

    /// <summary>The look key of each page, in page order.</summary>
    public IReadOnlyList<long> Look { get; private set; } = [];

    /// <summary>The text key of each page, in page order.</summary>
    public IReadOnlyList<long> Text { get; private set; } = [];

    /// <summary>New keys for every page of a newly opened document.</summary>
    public void Reset(int pageCount)
    {
        Look = Fresh(pageCount);
        Text = Fresh(pageCount);
    }

    /// <summary>
    /// The keys after <paramref name="change"/>, which left <paramref name="pageCount"/> pages. A change whose
    /// page count does not add up gives every page new keys rather than a wrong cached picture.
    /// </summary>
    public void Apply(PdfPageChange change, int pageCount)
    {
        ArgumentNullException.ThrowIfNull(change);
        var look = Look.ToList();
        var text = Text.ToList();
        switch (change.Kind)
        {
            case PdfPageChangeKind.None when pageCount == look.Count:
                return;
            case PdfPageChangeKind.Turned or PdfPageChangeKind.Drawn when pageCount == look.Count:
                foreach (var page in change.Pages.Where(p => p >= 1 && p <= pageCount))
                {
                    look[page - 1] = _next++;
                    if (change.Kind == PdfPageChangeKind.Drawn)
                    {
                        text[page - 1] = _next++;
                    }
                }
                break;
            case PdfPageChangeKind.Reordered when pageCount == change.Pages.Count && change.Pages.All(p => p >= 1 && p <= look.Count):
                look = [.. change.Pages.Select(p => Look[p - 1])];
                text = [.. change.Pages.Select(p => Text[p - 1])];
                break;
            case PdfPageChangeKind.Appended when change.Pages.Count == 1 && change.Pages[0] == look.Count && pageCount >= look.Count:
                look.AddRange(Fresh(pageCount - look.Count));
                text.AddRange(Fresh(pageCount - text.Count));
                break;
            default:
                Reset(pageCount);
                return;
        }
        Look = look;
        Text = text;
    }

    private List<long> Fresh(int count)
    {
        var keys = new List<long>(Math.Max(count, 0));
        for (var i = 0; i < count; i++)
        {
            keys.Add(_next++);
        }
        return keys;
    }
}
