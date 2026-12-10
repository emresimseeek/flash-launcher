using System.Globalization;
using System.Text.RegularExpressions;

namespace Flash.Kit.PdfStudio;

/// <summary>The text of each page, read from the plugin's extract, which heads every page with a marker line.</summary>
public sealed partial class PdfPageTexts
{
    private readonly Dictionary<int, string> _pages;

    private PdfPageTexts(Dictionary<int, string> pages) => _pages = pages;

    /// <summary>No text yet.</summary>
    public static PdfPageTexts Empty { get; } = new([]);

    /// <summary>The pages that have text, in page order.</summary>
    public IEnumerable<int> Pages => _pages.Keys.Order();

    /// <summary>The text of 1-based <paramref name="page"/>, or empty when the page has none.</summary>
    public string Of(int page) => _pages.TryGetValue(page, out var text) ? text : "";

    /// <summary>Every page's text, with a blank line between pages.</summary>
    public string All => string.Join("\n\n", Pages.Select(Of).Where(t => t.Length > 0));

    /// <summary>Texts given page by page; the first is page 1.</summary>
    public static PdfPageTexts FromPages(IReadOnlyList<string> pages)
    {
        ArgumentNullException.ThrowIfNull(pages);
        var byPage = new Dictionary<int, string>();
        for (var i = 0; i < pages.Count; i++)
        {
            byPage[i + 1] = pages[i] ?? "";
        }
        return new PdfPageTexts(byPage);
    }

    /// <summary>Reads the extract: each page starts with a <c>--- Page N ---</c> line.</summary>
    public static PdfPageTexts Parse(string extract)
    {
        var pages = new Dictionary<int, string>();
        var marks = PageMark().Matches(extract ?? "");
        for (var i = 0; i < marks.Count; i++)
        {
            var mark = marks[i];
            var start = mark.Index + mark.Length;
            var end = i + 1 < marks.Count ? marks[i + 1].Index : extract!.Length;
            if (int.TryParse(mark.Groups[1].Value, NumberStyles.None, CultureInfo.InvariantCulture, out var page))
            {
                pages[page] = extract![start..end].Trim();
            }
        }
        return new PdfPageTexts(pages);
    }

    [GeneratedRegex(@"^--- Page (\d+) ---\r?$", RegexOptions.Multiline)]
    private static partial Regex PageMark();
}

/// <summary>One place the search text was found.</summary>
/// <param name="Page">The 1-based page.</param>
public readonly record struct PdfMatch(int Page);

/// <summary>
/// Case-insensitive search over the page texts: the matches in page order, which one is current, and the
/// page to jump to for it.
/// </summary>
public sealed class PdfTextSearch
{
    private PdfPageTexts _texts = PdfPageTexts.Empty;

    /// <summary>The text searched for.</summary>
    public string Query { get; private set; } = "";

    /// <summary>Every match in page order.</summary>
    public IReadOnlyList<PdfMatch> Matches { get; private set; } = [];

    /// <summary>The current match's index, or -1 when there is none.</summary>
    public int Current { get; private set; } = -1;

    /// <summary>Whether the page texts are loaded, so a search can run.</summary>
    public bool HasText { get; private set; }

    /// <summary>The page of the current match, or null.</summary>
    public int? CurrentPage => Current >= 0 ? Matches[Current].Page : null;

    /// <summary>The status line, such as <c>2 of 5</c> or <c>No matches</c>.</summary>
    public string Status => Query.Length == 0 ? ""
        : !HasText ? "Reading text…"
        : Matches.Count == 0 ? "No matches"
        : string.Create(CultureInfo.InvariantCulture, $"{Current + 1} of {Matches.Count}");

    /// <summary>New page texts (after an edit or a new document); the query runs again over them.</summary>
    public void SetTexts(PdfPageTexts? texts, int fromPage = 1)
    {
        _texts = texts ?? PdfPageTexts.Empty;
        HasText = texts is not null;
        Run(fromPage);
    }

    /// <summary>Searches for <paramref name="query"/>; the first match on or after <paramref name="fromPage"/> is current.</summary>
    public void Search(string query, int fromPage = 1)
    {
        Query = (query ?? "").Trim();
        Run(fromPage);
    }

    /// <summary>The next match, wrapping to the first; returns its page.</summary>
    public int? Next() => Step(1);

    /// <summary>The previous match, wrapping to the last; returns its page.</summary>
    public int? Previous() => Step(-1);

    private int? Step(int by)
    {
        if (Matches.Count == 0)
        {
            return null;
        }
        Current = ((Current + by) % Matches.Count + Matches.Count) % Matches.Count;
        return CurrentPage;
    }

    private void Run(int fromPage)
    {
        var found = new List<PdfMatch>();
        if (Query.Length > 0)
        {
            foreach (var page in _texts.Pages)
            {
                var text = _texts.Of(page);
                for (var at = text.IndexOf(Query, StringComparison.OrdinalIgnoreCase);
                    at >= 0;
                    at = text.IndexOf(Query, at + Query.Length, StringComparison.OrdinalIgnoreCase))
                {
                    found.Add(new PdfMatch(page));
                }
            }
        }
        Matches = found;
        if (found.Count == 0)
        {
            Current = -1;
            return;
        }
        var first = found.FindIndex(m => m.Page >= fromPage);
        Current = first >= 0 ? first : 0;
    }
}
