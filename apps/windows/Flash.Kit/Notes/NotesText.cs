using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Notes;

/// <summary>The kind of one block the note preview draws.</summary>
public enum MarkdownBlockKind
{
    /// <summary><c># </c> heading.</summary>
    Heading1,
    /// <summary><c>## </c> heading.</summary>
    Heading2,
    /// <summary><c>### </c> heading.</summary>
    Heading3,
    /// <summary><c>- </c> or <c>* </c> item.</summary>
    Bullet,
    /// <summary><c>&gt; </c> quote.</summary>
    Quote,
    /// <summary>A fenced code block.</summary>
    Code,
    /// <summary>Any other non-empty line.</summary>
    Paragraph,
}

/// <summary>One block of the note preview.</summary>
/// <param name="Kind">How it is drawn.</param>
/// <param name="Text">Its text, markers removed.</param>
/// <param name="Language">Optional fenced code language identifier (lowercase), or empty.</param>
public sealed record MarkdownBlock(MarkdownBlockKind Kind, string Text, string Language = "");

/// <summary>A quick-add line after its inline tokens were read.</summary>
/// <param name="Title">The words that are not tokens.</param>
/// <param name="Priority">The priority a token or the picker chose.</param>
/// <param name="DueDate">The due date a token or the picker chose.</param>
public sealed record ParsedTask(string Title, FlashTaskPriorityLevel Priority, string DueDate);

/// <summary>The quick-add line, today and tomorrow as civil dates, and the pickers' values used when no token says otherwise.</summary>
/// <param name="Raw">The trimmed line.</param>
/// <param name="Today">Today as <c>YYYY-MM-DD</c>.</param>
/// <param name="Tomorrow">Tomorrow as <c>YYYY-MM-DD</c>.</param>
/// <param name="Priority">The picker's priority.</param>
/// <param name="DueDate">The picker's due date.</param>
public sealed record QuickAddInput(string Raw, string Today, string Tomorrow, FlashTaskPriorityLevel Priority, string DueDate);

/// <summary>The Notes &amp; Tasks window's text rules, the same as the Mac app's.</summary>
public static class NotesText
{
    /// <summary>The title a new note gets.</summary>
    public const string UntitledNote = "Untitled Note";

    /// <summary>
    /// <paramref name="text"/> with every line break as one line feed. A Windows text box hands its lines back with
    /// carriage returns, so the editor's text is compared and saved in the form the core stores.
    /// </summary>
    public static string WithLineFeeds(string text) => Flash.Kit.Launcher.MultilineQuery.Normalize(text);

    /// <summary>
    /// Whether a field showing <paramref name="shown"/> must take <paramref name="value"/>. Line breaks never count,
    /// and a focused field keeps its text while only the spaces the save trims differ, so its caret stays put.
    /// </summary>
    public static bool NeedsRewrite(string shown, string value, bool isFocused)
    {
        var (field, model) = (WithLineFeeds(shown), WithLineFeeds(value));
        return field != model && !(isFocused && field.Trim() == model.Trim());
    }

    /// <summary>A selection of <paramref name="start"/> and <paramref name="length"/> kept inside a text of <paramref name="textLength"/>.</summary>
    public static (int Start, int Length) KeptSelection(int start, int length, int textLength)
    {
        var kept = Math.Clamp(start, 0, textLength);
        return (kept, Math.Clamp(length, 0, textLength - kept));
    }

    /// <summary>A civil date as the core stores due dates.</summary>
    public static string IsoDate(DateTime date) => date.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);

    /// <summary>The export file name for <paramref name="title"/>: characters a file name cannot hold become dashes.</summary>
    public static string SuggestedFilename(string title)
    {
        var trimmed = title.Trim();
        var name = trimmed.Length == 0 ? "untitled-note" : trimmed;
        foreach (var bad in "/:\\?%*|\"<>")
        {
            name = name.Replace(bad, '-');
        }
        return name.EndsWith(".md", StringComparison.Ordinal) ? name : name + ".md";
    }

    /// <summary>Whitespace-separated words.</summary>
    public static int WordCount(string text) =>
        text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).Length;

    /// <summary>User-perceived characters, so an emoji counts once as on the Mac.</summary>
    public static int CharCount(string text) => new StringInfo(text).LengthInTextElements;

    /// <summary>The first non-blank line, trimmed, or null.</summary>
    public static string? FirstLine(string text)
    {
        foreach (var line in text.Split('\n'))
        {
            var trimmed = line.Trim();
            if (trimmed.Length > 0)
            {
                return trimmed;
            }
        }
        return null;
    }

    /// <summary>The preview's blocks: headings, bullets, quotes, fenced code and paragraphs; blank lines drop.</summary>
    public static IReadOnlyList<MarkdownBlock> Blocks(string body)
    {
        var blocks = new List<MarkdownBlock>();
        var code = new List<string>();
        var inFence = false;
        var fenceLang = "";
        foreach (var line in body.Split('\n'))
        {
            var trimmed = line.Trim(' ', '\t');
            if (trimmed.StartsWith("```", StringComparison.Ordinal))
            {
                if (inFence)
                {
                    blocks.Add(new MarkdownBlock(MarkdownBlockKind.Code, string.Join('\n', code), fenceLang));
                    code.Clear();
                    fenceLang = "";
                }
                else
                {
                    var info = trimmed[3..].Trim();
                    var space = info.IndexOfAny([' ', '\t']);
                    fenceLang = (space > 0 ? info[..space] : info).ToLowerInvariant();
                }
                inFence = !inFence;
                continue;
            }
            if (inFence)
            {
                code.Add(line);
                continue;
            }
            if (trimmed.Length > 0)
            {
                blocks.Add(LineBlock(line, trimmed));
            }
        }
        if (inFence && code.Count > 0)
        {
            blocks.Add(new MarkdownBlock(MarkdownBlockKind.Code, string.Join('\n', code), fenceLang));
        }
        return blocks;
    }

    private static MarkdownBlock LineBlock(string line, string trimmed)
    {
        if (trimmed.StartsWith("### ", StringComparison.Ordinal))
        {
            return new(MarkdownBlockKind.Heading3, trimmed[4..]);
        }
        if (trimmed.StartsWith("## ", StringComparison.Ordinal))
        {
            return new(MarkdownBlockKind.Heading2, trimmed[3..]);
        }
        if (trimmed.StartsWith("# ", StringComparison.Ordinal))
        {
            return new(MarkdownBlockKind.Heading1, trimmed[2..]);
        }
        if (trimmed.StartsWith("- ", StringComparison.Ordinal) || trimmed.StartsWith("* ", StringComparison.Ordinal))
        {
            return new(MarkdownBlockKind.Bullet, trimmed[2..]);
        }
        return trimmed.StartsWith("> ", StringComparison.Ordinal)
            ? new(MarkdownBlockKind.Quote, trimmed[2..])
            : new(MarkdownBlockKind.Paragraph, line);
    }

    /// <summary>Reads the quick-add tokens (<c>!high</c>, <c>p1</c>, <c>today</c>, <c>tomorrow</c>, a civil date).
    /// A line of tokens only keeps its raw text and the pickers' values, so nothing typed is lost.</summary>
    public static ParsedTask ParseQuickAdd(QuickAddInput input)
    {
        var priority = input.Priority;
        var due = input.DueDate;
        var words = new List<string>();
        foreach (var token in input.Raw.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries))
        {
            switch (token.ToLowerInvariant())
            {
                case "!high" or "p1":
                    priority = FlashTaskPriorityLevel.High;
                    break;
                case "!med" or "!medium" or "p2":
                    priority = FlashTaskPriorityLevel.Medium;
                    break;
                case "!low" or "p3":
                    priority = FlashTaskPriorityLevel.Low;
                    break;
                case "!none":
                    priority = FlashTaskPriorityLevel.None;
                    break;
                case "today" or "@today":
                    due = input.Today;
                    break;
                case "tomorrow" or "@tomorrow":
                    due = input.Tomorrow;
                    break;
                default:
                    if (IsIsoDate(token))
                    {
                        due = token;
                    }
                    else
                    {
                        words.Add(token);
                    }
                    break;
            }
        }
        return words.Count == 0
            ? new ParsedTask(input.Raw, input.Priority, input.DueDate)
            : new ParsedTask(string.Join(' ', words), priority, due);
    }

    /// <summary>A strict civil <c>YYYY-MM-DD</c> date from 1970 on, ASCII digits only, that exists in the calendar.</summary>
    public static bool IsIsoDate(string value)
    {
        var parts = value.Split('-');
        if (parts.Length != 3 || parts[0].Length != 4 || parts[1].Length != 2 || parts[2].Length != 2)
        {
            return false;
        }
        if (!parts.All(p => p.All(char.IsAsciiDigit)))
        {
            return false;
        }
        var year = int.Parse(parts[0], CultureInfo.InvariantCulture);
        var month = int.Parse(parts[1], CultureInfo.InvariantCulture);
        var day = int.Parse(parts[2], CultureInfo.InvariantCulture);
        return year is >= 1970 and <= 9999 && month is >= 1 and <= 12 && day >= 1
            && day <= DateTime.DaysInMonth(year, month);
    }

    /// <summary>The priority's name as the pickers and badges show it.</summary>
    public static string PriorityName(FlashTaskPriorityLevel priority) => priority switch
    {
        FlashTaskPriorityLevel.High => "High",
        FlashTaskPriorityLevel.Medium => "Medium",
        FlashTaskPriorityLevel.Low => "Low",
        _ => "None",
    };
}
