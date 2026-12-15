using System.Text;

namespace Flash.Kit.AI;

/// <summary>The kinds of block an AI answer is drawn as.</summary>
public enum AiBlockKind
{
    /// <summary>Running text (soft line breaks kept).</summary>
    Paragraph,

    /// <summary>A <c>#</c> to <c>######</c> heading; <see cref="AiBlock.Level"/> is 1 to 6.</summary>
    Heading,

    /// <summary>A fenced code block; <see cref="AiBlock.IsClosed"/> is false while its fence is still open.</summary>
    Code,

    /// <summary>A pipe table; <see cref="AiBlock.Rows"/> holds the header first.</summary>
    Table,

    /// <summary>A <c>-</c>, <c>*</c> or <c>+</c> item; <see cref="AiBlock.Level"/> is its nesting depth.</summary>
    Bullet,

    /// <summary>A numbered item; <see cref="AiBlock.Marker"/> is its number as written.</summary>
    Ordered,

    /// <summary>A <c>- [ ]</c> or <c>- [x]</c> item; <see cref="AiBlock.Checked"/> says which.</summary>
    Task,

    /// <summary>A <c>&gt;</c> quote.</summary>
    Quote,

    /// <summary>A <c>---</c>, <c>***</c> or <c>___</c> rule.</summary>
    Rule,
}

/// <summary>How a table column is aligned.</summary>
public enum AiTableAlign
{
    /// <summary>Left, the default.</summary>
    Left,

    /// <summary>Centred (<c>:-:</c>).</summary>
    Center,

    /// <summary>Right (<c>-:</c>).</summary>
    Right,
}

/// <summary>
/// One block of an answer. <see cref="Source"/> is the exact text it was read from, so while an answer streams
/// every block but the last compares equal to the one drawn a moment ago and its view can stay as it is.
/// </summary>
public sealed record AiBlock
{
    /// <summary>What it is.</summary>
    public AiBlockKind Kind { get; init; }

    /// <summary>Its text without the Markdown markers (a code block's code, an item's words).</summary>
    public string Text { get; init; } = "";

    /// <summary>The lines it was read from, as typed.</summary>
    public string Source { get; init; } = "";

    /// <summary>A heading's level (1 to 6), or a list item's nesting depth (0 at the margin).</summary>
    public int Level { get; init; }

    /// <summary>A code block's language, as its fence names it.</summary>
    public string Language { get; init; } = "";

    /// <summary>Whether a code block's closing fence arrived (false while it streams).</summary>
    public bool IsClosed { get; init; } = true;

    /// <summary>Whether a task item is ticked.</summary>
    public bool Checked { get; init; }

    /// <summary>A numbered item's number as written ("3").</summary>
    public string Marker { get; init; } = "";

    /// <summary>A table's rows, the header first, each as wide as the header.</summary>
    public IReadOnlyList<IReadOnlyList<string>> Rows { get; init; } = [];

    /// <summary>A table's column alignments.</summary>
    public IReadOnlyList<AiTableAlign> Aligns { get; init; } = [];

    /// <summary>Whether <paramref name="other"/> draws the same (same kind and the same source).</summary>
    public bool DrawsLike(AiBlock? other) => other is not null && other.Kind == Kind && other.Source == Source;
}

/// <summary>
/// Splits an AI answer into blocks: headings, paragraphs, fenced code (an unclosed fence takes the rest, so a
/// streaming code block shows as code at once), pipe tables, numbered, bulleted and nested lists, task lists,
/// quotes and rules. Inline styles (bold, code spans, links) stay in the text for the inline parser. Pure, so
/// the tests run it without a window.
/// </summary>
public static class AiMarkdownBlocks
{
    /// <summary>The blocks of <paramref name="markdown"/>, in order.</summary>
    public static IReadOnlyList<AiBlock> Parse(string markdown)
    {
        var lines = (markdown ?? "").Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n').Split('\n');
        var blocks = new List<AiBlock>();
        var i = 0;
        while (i < lines.Length)
        {
            var line = lines[i];
            if (line.Trim().Length == 0)
            {
                i++;
                continue;
            }
            if (Fence(line) is { } fence)
            {
                i = ReadCode(lines, i, fence, blocks);
                continue;
            }
            if (Heading(line) is { } heading)
            {
                blocks.Add(heading with { Source = line });
                i++;
                continue;
            }
            if (IsRule(line))
            {
                blocks.Add(new AiBlock { Kind = AiBlockKind.Rule, Source = line });
                i++;
                continue;
            }
            if (i + 1 < lines.Length && line.Contains('|', StringComparison.Ordinal) && Delimiter(lines[i + 1]) is { } aligns)
            {
                i = ReadTable(lines, i, aligns, blocks);
                continue;
            }
            if (Item(line) is { } item)
            {
                i = ReadItem(lines, i, item, blocks);
                continue;
            }
            if (QuoteText(line) is not null)
            {
                i = ReadQuote(lines, i, blocks);
                continue;
            }
            i = ReadParagraph(lines, i, blocks);
        }
        return blocks;
    }

    /// <summary>A table row's cells: the outer pipes dropped, <c>\|</c> kept as a pipe, each cell trimmed.</summary>
    public static IReadOnlyList<string> Cells(string row)
    {
        var text = row.Trim();
        if (text.StartsWith('|'))
        {
            text = text[1..];
        }
        if (text.EndsWith('|') && !text.EndsWith("\\|", StringComparison.Ordinal))
        {
            text = text[..^1];
        }
        var cells = new List<string>();
        var cell = new StringBuilder();
        for (var k = 0; k < text.Length; k++)
        {
            if (text[k] == '\\' && k + 1 < text.Length && text[k + 1] == '|')
            {
                _ = cell.Append('|');
                k++;
            }
            else if (text[k] == '|')
            {
                cells.Add(cell.ToString().Trim());
                _ = cell.Clear();
            }
            else
            {
                _ = cell.Append(text[k]);
            }
        }
        cells.Add(cell.ToString().Trim());
        return cells;
    }

    private sealed record FenceInfo(char Char, int Length, string Language);

    private sealed record ItemInfo(AiBlockKind Kind, int Indent, string Text, string Marker, bool Checked);

    private static int ReadCode(string[] lines, int start, FenceInfo fence, List<AiBlock> blocks)
    {
        var code = new List<string>();
        var i = start + 1;
        var closed = false;
        while (i < lines.Length)
        {
            if (Fence(lines[i]) is { } end && end.Char == fence.Char && end.Length >= fence.Length && end.Language.Length == 0)
            {
                closed = true;
                i++;
                break;
            }
            code.Add(lines[i]);
            i++;
        }
        blocks.Add(new AiBlock
        {
            Kind = AiBlockKind.Code,
            Text = string.Join('\n', code),
            Language = fence.Language,
            IsClosed = closed,
            Source = string.Join('\n', lines[start..i]),
        });
        return i;
    }

    private static int ReadTable(string[] lines, int start, IReadOnlyList<AiTableAlign> aligns, List<AiBlock> blocks)
    {
        var header = Cells(lines[start]);
        var width = header.Count;
        var rows = new List<IReadOnlyList<string>> { header };
        var i = start + 2;
        while (i < lines.Length && lines[i].Trim().Length > 0 && lines[i].Contains('|', StringComparison.Ordinal))
        {
            var cells = Cells(lines[i]).Take(width).ToList();
            while (cells.Count < width)
            {
                cells.Add("");
            }
            rows.Add(cells);
            i++;
        }
        var columnAligns = Enumerable.Range(0, width).Select(c => c < aligns.Count ? aligns[c] : AiTableAlign.Left).ToList();
        blocks.Add(new AiBlock
        {
            Kind = AiBlockKind.Table,
            Rows = rows,
            Aligns = columnAligns,
            Text = string.Join('\n', rows.Select(r => string.Join('\t', r))),
            Source = string.Join('\n', lines[start..i]),
        });
        return i;
    }

    // An item takes the indented lines under it that are not items of their own (a wrapped item).
    private static int ReadItem(string[] lines, int start, ItemInfo item, List<AiBlock> blocks)
    {
        var text = new StringBuilder(item.Text);
        var i = start + 1;
        while (i < lines.Length
            && lines[i].Trim().Length > 0
            && Indent(lines[i]) > item.Indent
            && Item(lines[i]) is null
            && Fence(lines[i]) is null)
        {
            _ = text.Append(' ').Append(lines[i].Trim());
            i++;
        }
        blocks.Add(new AiBlock
        {
            Kind = item.Kind,
            Text = text.ToString(),
            Level = Math.Min(item.Indent / 2, 6),
            Marker = item.Marker,
            Checked = item.Checked,
            Source = string.Join('\n', lines[start..i]),
        });
        return i;
    }

    private static int ReadQuote(string[] lines, int start, List<AiBlock> blocks)
    {
        var parts = new List<string>();
        var i = start;
        while (i < lines.Length && QuoteText(lines[i]) is { } quoted)
        {
            parts.Add(quoted);
            i++;
        }
        blocks.Add(new AiBlock { Kind = AiBlockKind.Quote, Text = string.Join('\n', parts).Trim(), Source = string.Join('\n', lines[start..i]) });
        return i;
    }

    private static int ReadParagraph(string[] lines, int start, List<AiBlock> blocks)
    {
        var parts = new List<string> { lines[start].Trim() };
        var i = start + 1;
        while (i < lines.Length && StartsParagraphLine(lines, i))
        {
            parts.Add(lines[i].Trim());
            i++;
        }
        blocks.Add(new AiBlock { Kind = AiBlockKind.Paragraph, Text = string.Join('\n', parts), Source = string.Join('\n', lines[start..i]) });
        return i;
    }

    // A paragraph goes on until a blank line or a line that starts another block.
    private static bool StartsParagraphLine(string[] lines, int i)
    {
        var line = lines[i];
        if (line.Trim().Length == 0 || Fence(line) is not null || Heading(line) is not null || IsRule(line)
            || Item(line) is not null || QuoteText(line) is not null)
        {
            return false;
        }
        return !(i + 1 < lines.Length && line.Contains('|', StringComparison.Ordinal) && Delimiter(lines[i + 1]) is not null);
    }

    private static FenceInfo? Fence(string line)
    {
        var indent = Indent(line);
        if (indent > 3)
        {
            return null;
        }
        var text = line.TrimStart();
        if (text.Length < 3 || (text[0] != '`' && text[0] != '~'))
        {
            return null;
        }
        var c = text[0];
        var length = 0;
        while (length < text.Length && text[length] == c)
        {
            length++;
        }
        if (length < 3)
        {
            return null;
        }
        var info = text[length..].Trim();
        // A backtick fence's info string may not hold a backtick (that is an inline code span).
        if (c == '`' && info.Contains('`', StringComparison.Ordinal))
        {
            return null;
        }
        var language = info.Split(' ', 2)[0];
        return new FenceInfo(c, length, language);
    }

    private static AiBlock? Heading(string line)
    {
        if (Indent(line) > 3)
        {
            return null;
        }
        var text = line.TrimStart();
        var level = 0;
        while (level < text.Length && text[level] == '#')
        {
            level++;
        }
        if (level is 0 or > 6 || (level < text.Length && text[level] != ' ' && text[level] != '\t'))
        {
            return null;
        }
        var words = text[level..].Trim().TrimEnd('#').TrimEnd();
        return new AiBlock { Kind = AiBlockKind.Heading, Level = level, Text = words };
    }

    private static bool IsRule(string line)
    {
        if (Indent(line) > 3)
        {
            return false;
        }
        var text = line.Trim();
        if (text.Length < 3 || text[0] is not ('-' or '*' or '_'))
        {
            return false;
        }
        var c = text[0];
        var count = 0;
        foreach (var ch in text)
        {
            if (ch == c)
            {
                count++;
            }
            else if (ch is not (' ' or '\t'))
            {
                return false;
            }
        }
        return count >= 3;
    }

    // The delimiter row under a table's header (|---|:--:|), with each column's alignment.
    private static List<AiTableAlign>? Delimiter(string line)
    {
        var text = line.Trim();
        if (text.Length == 0 || !text.Contains('-', StringComparison.Ordinal))
        {
            return null;
        }
        var aligns = new List<AiTableAlign>();
        foreach (var cell in Cells(text))
        {
            var c = cell.Trim();
            if (c.Length == 0 || c.Trim(':').Length == 0 || c.Trim(':').Any(ch => ch != '-'))
            {
                return null;
            }
            var left = c.StartsWith(':');
            var right = c.EndsWith(':');
            aligns.Add(left && right ? AiTableAlign.Center : right ? AiTableAlign.Right : AiTableAlign.Left);
        }
        // One column needs a pipe somewhere, or a lone "---" would be read as a table delimiter.
        return aligns.Count > 1 || text.Contains('|', StringComparison.Ordinal) ? aligns : null;
    }

    private static ItemInfo? Item(string line)
    {
        var indent = Indent(line);
        var text = line.TrimStart();
        if (text.Length >= 2 && text[0] is '-' or '*' or '+' && text[1] is ' ' or '\t')
        {
            var rest = text[2..].TrimStart();
            if (rest.Length >= 3 && rest[0] == '[' && rest[2] == ']' && rest[1] is ' ' or 'x' or 'X'
                && (rest.Length == 3 || rest[3] is ' ' or '\t'))
            {
                return new ItemInfo(AiBlockKind.Task, indent, rest[3..].Trim(), "", rest[1] != ' ');
            }
            return IsRule(line) ? null : new ItemInfo(AiBlockKind.Bullet, indent, rest.Trim(), "", false);
        }
        var digits = 0;
        while (digits < text.Length && digits < 9 && char.IsAsciiDigit(text[digits]))
        {
            digits++;
        }
        if (digits > 0 && digits + 1 < text.Length && text[digits] is '.' or ')' && text[digits + 1] is ' ' or '\t')
        {
            return new ItemInfo(AiBlockKind.Ordered, indent, text[(digits + 2)..].Trim(), text[..digits], false);
        }
        return null;
    }

    private static string? QuoteText(string line)
    {
        if (Indent(line) > 3)
        {
            return null;
        }
        var text = line.TrimStart();
        if (!text.StartsWith('>'))
        {
            return null;
        }
        var rest = text[1..];
        return rest.StartsWith(' ') ? rest[1..] : rest;
    }

    // Tabs count as four columns, as Markdown reads them.
    private static int Indent(string line)
    {
        var columns = 0;
        foreach (var c in line)
        {
            if (c == ' ')
            {
                columns++;
            }
            else if (c == '\t')
            {
                columns += 4;
            }
            else
            {
                break;
            }
        }
        return columns;
    }
}
