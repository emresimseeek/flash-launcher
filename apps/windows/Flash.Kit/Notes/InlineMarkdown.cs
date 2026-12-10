namespace Flash.Kit.Notes;

/// <summary>How a piece of inline text is drawn.</summary>
[Flags]
public enum InlineStyle
{
    /// <summary>Plain text.</summary>
    None = 0,
    /// <summary><c>**strong**</c> or <c>__strong__</c>.</summary>
    Bold = 1,
    /// <summary><c>*emphasis*</c> or <c>_emphasis_</c>.</summary>
    Italic = 2,
    /// <summary><c>`code`</c>.</summary>
    Code = 4,
    /// <summary><c>~~struck~~</c>.</summary>
    Strikethrough = 8,
}

/// <summary>One run of the preview's inline text.</summary>
/// <param name="Text">The text, markers removed.</param>
/// <param name="Style">How it is drawn.</param>
/// <param name="Link">The web or mail address it links to, or null.</param>
public sealed record InlineSpan(string Text, InlineStyle Style, Uri? Link = null);

/// <summary>
/// The inline Markdown the note preview draws, as the Mac preview's inline-only parsing does: strong and emphasis
/// with <c>*</c> or <c>_</c>, code spans, strikethrough, <c>[text](address)</c> links and <c>&lt;address&gt;</c>
/// autolinks, and backslash escapes. A marker without its closing partner stays as typed. Only web and mail
/// addresses become links.
/// </summary>
/// <remarks>
/// A note line is typed text, so the parse must stay fast on anything: every closer is looked up in a table built
/// in one pass, and emphasis is matched with the CommonMark delimiter stack instead of a search per opener, so the
/// work grows with the line's length and never recurses deeper than a link's text.
/// </remarks>
public static class InlineMarkdown
{
    /// <summary>The longest line parsed; the rest of a longer line is drawn as typed.</summary>
    public const int MaxLength = 10_000;

    /// <summary>The runs of <paramref name="text"/>; adjacent runs of one style are merged.</summary>
    public static IReadOnlyList<InlineSpan> Parse(string text)
    {
        var cut = text.Length <= MaxLength ? text.Length : char.IsHighSurrogate(text[MaxLength - 1]) ? MaxLength - 1 : MaxLength;
        var head = text[..cut];
        var spans = new InlineScanner(head).Run(0, head.Length, null, isInLink: false);
        if (cut < text.Length)
        {
            spans.Add(new InlineSpan(text[cut..], InlineStyle.None));
        }
        return Merge(spans);
    }

    private static List<InlineSpan> Merge(List<InlineSpan> spans)
    {
        var merged = new List<InlineSpan>(spans.Count);
        foreach (var span in spans)
        {
            if (span.Text.Length == 0)
            {
                continue;
            }
            if (merged.Count > 0 && merged[^1] is { } last && last.Style == span.Style && last.Link == span.Link)
            {
                merged[^1] = last with { Text = last.Text + span.Text };
            }
            else
            {
                merged.Add(span);
            }
        }
        return merged;
    }
}
