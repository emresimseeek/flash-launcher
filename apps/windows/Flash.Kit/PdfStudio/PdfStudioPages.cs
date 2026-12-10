using System.Globalization;
using System.Text;

namespace Flash.Kit.PdfStudio;

/// <summary>The studio's zoom steps: a scale of the page's own size, where 1 shows it at 100%.</summary>
public static class PdfZoom
{
    /// <summary>One zoom-in step multiplies the scale by this, one zoom-out step divides by it.</summary>
    public const double Step = 1.2;

    /// <summary>The smallest scale.</summary>
    public const double Min = 0.25;

    /// <summary>The largest scale.</summary>
    public const double Max = 4.0;

    /// <summary>The widest page bitmap drawn, so a large page at a high zoom stays within memory.</summary>
    public const double MaxRenderPixels = 8192;

    /// <summary>The most pixels one page bitmap holds (4096 x 4096, 64 MB as 32-bit colour); a long or wide page at a
    /// high zoom is drawn smaller rather than allocating far more.</summary>
    public const double MaxRenderArea = 4096.0 * 4096.0;

    /// <summary>How many times its own size an exported page picture is, as on the Mac.</summary>
    public const double ExportScale = 2.0;

    /// <summary>How long zoom steps and resizes settle before the page is drawn again at the new size.</summary>
    public static readonly TimeSpan RenderSettle = TimeSpan.FromMilliseconds(150);

    /// <summary>
    /// The bitmap width to draw a page of <paramref name="pageWidth"/> x <paramref name="pageHeight"/> at, for a
    /// wanted <paramref name="wantedWidth"/>: capped so neither side passes <see cref="MaxRenderPixels"/> and the
    /// area stays within <see cref="MaxRenderArea"/>, keeping the page's shape.
    /// </summary>
    public static double RenderWidth(double pageWidth, double pageHeight, double wantedWidth)
    {
        if (!(pageWidth > 0 && pageHeight > 0 && wantedWidth > 0) || !double.IsFinite(wantedWidth))
        {
            return 1;
        }
        var ratio = pageHeight / pageWidth;
        var width = Math.Min(wantedWidth, MaxRenderPixels);
        width = Math.Min(width, MaxRenderPixels / ratio);
        width = Math.Min(width, Math.Sqrt(MaxRenderArea / ratio));
        return Math.Max(1, Math.Floor(width));
    }

    /// <summary>The next larger scale, capped at <see cref="Max"/>.</summary>
    public static double In(double scale) => Clamp(scale * Step);

    /// <summary>The next smaller scale, capped at <see cref="Min"/>.</summary>
    public static double Out(double scale) => Clamp(scale / Step);

    /// <summary>The scale kept within the range; a scale that is not a number falls back to 100%.</summary>
    public static double Clamp(double scale) => double.IsFinite(scale) && scale > 0 ? Math.Clamp(scale, Min, Max) : 1.0;

    /// <summary>The scale that shows the whole page in the view, or 100% while either size is not known yet.</summary>
    public static double Fit(double pageWidth, double pageHeight, double viewWidth, double viewHeight)
    {
        if (!(pageWidth > 0 && pageHeight > 0 && viewWidth > 0 && viewHeight > 0))
        {
            return 1.0;
        }
        return Clamp(Math.Min(viewWidth / pageWidth, viewHeight / pageHeight));
    }

    /// <summary>The scale as the toolbar reads it, such as <c>120%</c>.</summary>
    public static string Percent(double scale) =>
        string.Create(CultureInfo.InvariantCulture, $"{Math.Round(Clamp(scale) * 100, MidpointRounding.AwayFromZero)}%");
}

/// <summary>A new page order for the document and the page to show after it.</summary>
/// <param name="Order">The 1-based source pages of the new document, in order; a page may repeat.</param>
/// <param name="FocusPage">The 1-based page of the new document to show.</param>
public sealed record PdfPageEdit(IReadOnlyList<int> Order, int FocusPage)
{
    /// <summary>The order as the plugin's page selector, with ascending runs joined, such as <c>1-2,4-5</c>.</summary>
    public string Spec => PdfPageOrder.Spec(Order);
}

/// <summary>Page deletes, duplicates and moves, written as the page order the plugin's range extract builds.</summary>
public static class PdfPageOrder
{
    /// <summary>The current page removed; null when it is the only page or not a page of the document.</summary>
    public static PdfPageEdit? Delete(int pageCount, int page)
    {
        if (pageCount <= 1 || !IsPage(pageCount, page))
        {
            return null;
        }
        var order = Enumerable.Range(1, pageCount).Where(p => p != page).ToList();
        return new PdfPageEdit(order, Math.Min(page, pageCount - 1));
    }

    /// <summary>A copy of the current page right after it, which becomes the page shown.</summary>
    public static PdfPageEdit? Duplicate(int pageCount, int page)
    {
        if (!IsPage(pageCount, page))
        {
            return null;
        }
        var order = Enumerable.Range(1, pageCount).ToList();
        order.Insert(page, page);
        return new PdfPageEdit(order, page + 1);
    }

    /// <summary>The current page moved <paramref name="by"/> places; null when it would leave the document.</summary>
    public static PdfPageEdit? Move(int pageCount, int page, int by)
    {
        var target = page + by;
        if (by == 0 || !IsPage(pageCount, page) || !IsPage(pageCount, target))
        {
            return null;
        }
        var order = Enumerable.Range(1, pageCount).ToList();
        order.RemoveAt(page - 1);
        order.Insert(target - 1, page);
        return new PdfPageEdit(order, target);
    }

    /// <summary>The order as a page selector; consecutive ascending pages become one range.</summary>
    public static string Spec(IReadOnlyList<int> order)
    {
        ArgumentNullException.ThrowIfNull(order);
        var text = new StringBuilder();
        var i = 0;
        while (i < order.Count)
        {
            var start = order[i];
            var end = start;
            while (i + 1 < order.Count && order[i + 1] == end + 1)
            {
                end = order[++i];
            }
            if (text.Length > 0)
            {
                text.Append(',');
            }
            text.Append(start.ToString(CultureInfo.InvariantCulture));
            if (end != start)
            {
                text.Append('-').Append(end.ToString(CultureInfo.InvariantCulture));
            }
            i++;
        }
        return text.ToString();
    }

    private static bool IsPage(int pageCount, int page) => page >= 1 && page <= pageCount;
}

/// <summary>The outcome of reading a page selector typed in the split drawer.</summary>
/// <param name="Pages">The selected 1-based pages in order; empty when <paramref name="Error"/> is set.</param>
/// <param name="Error">Why the selector cannot be used, or null.</param>
public sealed record PdfRangeCheck(IReadOnlyList<int> Pages, string? Error)
{
    /// <summary>Whether the selector can be sent.</summary>
    public bool IsValid => Error is null;
}

/// <summary>
/// The split and stamp drawers' selector, read with the plugin's own rules (numbers, ranges, odd, even, reverse) so
/// a selector the plugin would refuse is caught while typing instead of after a round trip. The plugin keeps its
/// own copy (parsePageSpec in pdf-ops.ts): it runs in Node or the WASM box, apart from this process, and checks
/// every form whoever fills it, so the rules live in both languages and the tests of each pin the same cases.
/// </summary>
public static class PdfPageRange
{
    /// <summary>The plugin's cap on selected pages.</summary>
    public const int MaxSelectedPages = 10_000;

    /// <summary>Reads <paramref name="spec"/> against a document of <paramref name="pageCount"/> pages.</summary>
    public static PdfRangeCheck Check(string spec, int pageCount)
    {
        if (pageCount <= 0)
        {
            return Fail("The document has no pages");
        }
        var trimmed = (spec ?? "").Trim().ToLowerInvariant();
        switch (trimmed)
        {
            case "":
                return Fail("Enter pages such as 1-3, 5");
            case "all":
                return Pages(Enumerable.Range(1, pageCount));
            case "odd":
                return Pages(Enumerable.Range(1, pageCount).Where(p => p % 2 == 1));
            case "even":
                return pageCount < 2 ? Fail("This PDF has only 1 page (no even pages)") : Pages(Enumerable.Range(1, pageCount).Where(p => p % 2 == 0));
            case "reverse":
                return Pages(Enumerable.Range(1, pageCount).Reverse());
            default:
                break;
        }
        var pages = new List<int>();
        foreach (var raw in trimmed.Split(','))
        {
            var part = raw.Trim();
            if (part.Length == 0)
            {
                continue;
            }
            var dash = part.IndexOf('-', StringComparison.Ordinal);
            if (dash > 0 && TryPage(part[..dash], out var start) && TryPage(part[(dash + 1)..], out var end))
            {
                if (start > pageCount || end > pageCount)
                {
                    return Fail($"Page range \"{part}\" is outside 1–{pageCount}");
                }
                var step = start <= end ? 1 : -1;
                for (var p = start; ; p += step)
                {
                    pages.Add(p);
                    if (p == end)
                    {
                        break;
                    }
                }
            }
            else if (TryPage(part, out var single))
            {
                if (single > pageCount)
                {
                    return Fail($"Page {single} is outside 1–{pageCount}");
                }
                pages.Add(single);
            }
            else
            {
                return Fail($"Invalid page selector \"{part}\": use e.g. 1-3, 5, odd, even, or reverse");
            }
            if (pages.Count > MaxSelectedPages)
            {
                return Fail($"Selected pages exceed maximum limit ({MaxSelectedPages})");
            }
        }
        return pages.Count == 0 ? Fail("Enter at least one page number or range") : new PdfRangeCheck(pages, null);
    }

    private static bool TryPage(string text, out int page)
    {
        var digits = text.Trim();
        page = 0;
        return digits.Length > 0
            && digits.All(char.IsAsciiDigit)
            && int.TryParse(digits, NumberStyles.None, CultureInfo.InvariantCulture, out page)
            && page >= 1;
    }

    private static PdfRangeCheck Pages(IEnumerable<int> pages)
    {
        var list = pages.ToList();
        return list.Count > MaxSelectedPages ? Fail($"Selected pages exceed maximum limit ({MaxSelectedPages})") : new PdfRangeCheck(list, null);
    }

    private static PdfRangeCheck Fail(string error) => new([], error);
}
