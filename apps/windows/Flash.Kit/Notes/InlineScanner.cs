using System.Text;

namespace Flash.Kit.Notes;

/// <summary>
/// One line's inline parse. The constructor builds, in linear passes, where every code span, bracket, parenthesis
/// and autolink closes, so the parse itself never searches ahead; emphasis is then matched per run of text with the
/// CommonMark delimiter stack.
/// </summary>
internal sealed class InlineScanner
{
    private const string Escapable = "\\`*_{}[]()#+-.!~<>|\"'";

    private readonly string _text;
    private readonly Dictionary<int, List<int>> _tickRuns = new();
    private readonly int[] _bracketClose;
    private readonly int[] _parenClose;
    private readonly int[] _nextGt;
    private readonly int[] _nextLt;
    private readonly int[] _nextSpace;
    private readonly int[] _nextInk;
    private readonly int[] _prevInk;

    public InlineScanner(string text)
    {
        _text = text;
        _nextGt = NextWhere(c => c == '>');
        _nextLt = NextWhere(c => c == '<');
        _nextSpace = NextWhere(char.IsWhiteSpace);
        _nextInk = NextWhere(c => !char.IsWhiteSpace(c));
        _prevInk = new int[text.Length];
        for (var i = 0; i < text.Length; i++)
        {
            _prevInk[i] = !char.IsWhiteSpace(text[i]) ? i : i > 0 ? _prevInk[i - 1] : -1;
        }
        for (var i = 0; i < text.Length; i++)
        {
            if (text[i] == '`' && (i == 0 || text[i - 1] != '`'))
            {
                var length = RunLength(i, text.Length, '`');
                if (!_tickRuns.TryGetValue(length, out var starts))
                {
                    starts = [];
                    _tickRuns[length] = starts;
                }
                starts.Add(i);
            }
        }
        _bracketClose = new int[text.Length];
        _parenClose = new int[text.Length];
        MatchPairs();
    }

    /// <summary>The spans of <c>[start, end)</c>; inside a link's text no further link opens.</summary>
    public List<InlineSpan> Run(int start, int end, Uri? link, bool isInLink)
    {
        var nodes = new List<InlineNode>();
        var plain = new StringBuilder();
        var i = start;
        while (i < end)
        {
            var c = _text[i];
            if (c == '\\' && i + 1 < end && Escapable.Contains(_text[i + 1], StringComparison.Ordinal))
            {
                _ = plain.Append(_text[i + 1]);
                i += 2;
                continue;
            }
            var next = i + 1;
            var node = c switch
            {
                '`' => CodeAt(i, end, out next),
                '[' when !isInLink => LinkAt(i, end, out next),
                '<' when !isInLink => AutoLinkAt(i, end, out next),
                '*' or '_' or '~' => DelimiterAt(i, end, out next),
                _ => null,
            };
            if (node is null)
            {
                // What did not open stays as typed, its whole marker run with it, so "**" is never two "*".
                _ = plain.Append(_text, i, next - i);
                i = next;
                continue;
            }
            if (plain.Length > 0)
            {
                nodes.Add(new InlineNode { Text = plain.ToString() });
                _ = plain.Clear();
            }
            nodes.Add(node);
            i = next;
        }
        if (plain.Length > 0)
        {
            nodes.Add(new InlineNode { Text = plain.ToString() });
        }
        return InlineEmphasis.Emit(nodes, link);
    }

    // Brackets and parentheses pair up in one pass, skipping what the parse skips (escapes, code, autolinks), so a
    // link's closers are looked up instead of searched for.
    private void MatchPairs()
    {
        Array.Fill(_bracketClose, -1);
        Array.Fill(_parenClose, -1);
        var brackets = new Stack<int>();
        var parens = new Stack<int>();
        var i = 0;
        while (i < _text.Length)
        {
            var c = _text[i];
            if (c == '\\' && i + 1 < _text.Length && Escapable.Contains(_text[i + 1], StringComparison.Ordinal))
            {
                i += 2;
                continue;
            }
            if (c == '`')
            {
                var length = RunLength(i, _text.Length, '`');
                var close = CodeClose(i + length, length, _text.Length);
                i = close >= 0 ? close + length : i + length;
                continue;
            }
            if (c == '<' && AutoLinkEnd(i, _text.Length) is var gt and >= 0)
            {
                i = gt + 1;
                continue;
            }
            switch (c)
            {
                case '[':
                    brackets.Push(i);
                    break;
                case ']' when brackets.Count > 0:
                    _bracketClose[brackets.Pop()] = i;
                    break;
                case '(':
                    parens.Push(i);
                    break;
                case ')' when parens.Count > 0:
                    _parenClose[parens.Pop()] = i;
                    break;
                default:
                    break;
            }
            i++;
        }
    }

    // A run of n backticks closes at the next run of exactly n; one space on both ends is dropped.
    private InlineNode? CodeAt(int at, int end, out int next)
    {
        var length = RunLength(at, end, '`');
        next = at + length;
        var close = CodeClose(next, length, end);
        if (close < 0)
        {
            return null;
        }
        var code = _text[next..close].Replace('\n', ' ');
        if (code.Length >= 2 && code[0] == ' ' && code[^1] == ' ' && code.Trim().Length > 0)
        {
            code = code[1..^1];
        }
        next = close + length;
        return new InlineNode { Text = code, IsCode = true };
    }

    // The start of the first backtick run of exactly <paramref name="length"/> at or after <paramref name="from"/>
    // that ends by <paramref name="end"/>, or -1.
    private int CodeClose(int from, int length, int end)
    {
        if (!_tickRuns.TryGetValue(length, out var starts))
        {
            return -1;
        }
        var index = starts.BinarySearch(from);
        index = index < 0 ? ~index : index;
        return index < starts.Count && starts[index] + length <= end ? starts[index] : -1;
    }

    private InlineNode? LinkAt(int at, int end, out int next)
    {
        next = at + 1;
        var close = _bracketClose[at];
        if (close < 0 || close + 1 >= end || _text[close + 1] != '(')
        {
            return null;
        }
        var shut = _parenClose[close + 1];
        if (shut < 0 || shut >= end || Destination(close + 1, shut) is not { } target)
        {
            return null;
        }
        next = shut + 1;
        return new InlineNode { Inner = Run(at + 1, close, SafeLink(target), isInLink: true) };
    }

    // The address in "(address "title")", or null when what follows the address is not a title. Parentheses in the
    // address are balanced by the pairing, so "(…/Rust_(language))" keeps its last one.
    private string? Destination(int open, int shut)
    {
        var start = _nextInk[open + 1];
        if (start >= shut)
        {
            return "";
        }
        int from, to, after;
        if (_text[start] == '<')
        {
            var gt = _nextGt[start];
            if (gt >= shut)
            {
                return null;
            }
            (from, to, after) = (start + 1, gt, gt + 1);
        }
        else
        {
            (from, to) = (start, Math.Min(_nextSpace[start], shut));
            after = to;
        }
        var title = _nextInk[after];
        if (title < shut)
        {
            // The title is not drawn; it only has to be one.
            var mark = _text[title];
            var last = _prevInk[shut - 1];
            if (mark is not ('"' or '\'' or '(') || last <= title || _text[last] != (mark == '(' ? ')' : mark))
            {
                return null;
            }
        }
        return _text[from..to];
    }

    private InlineNode? AutoLinkAt(int at, int end, out int next)
    {
        var gt = AutoLinkEnd(at, end);
        next = gt < 0 ? at + 1 : gt + 1;
        if (gt < 0)
        {
            return null;
        }
        var address = _text[(at + 1)..gt];
        return new InlineNode { Inner = [new InlineSpan(address, InlineStyle.None, SafeLink(address))] };
    }

    // Where the autolink opened at <paramref name="at"/> closes, or -1. Its text holds no space or "<", so the
    // address checks of all the failed "<" cover separate stretches of the line.
    private int AutoLinkEnd(int at, int end)
    {
        if (at + 1 >= _text.Length)
        {
            return -1;
        }
        var gt = _nextGt[at + 1];
        return gt < end && _nextSpace[at + 1] > gt && _nextLt[at + 1] > gt && SafeLink(_text[(at + 1)..gt]) is not null ? gt : -1;
    }

    // A marker run that can open or close emphasis, by the CommonMark flanking rules; "~" counts only as a pair.
    private InlineNode? DelimiterAt(int at, int end, out int next)
    {
        var c = _text[at];
        var length = RunLength(at, end, c);
        next = at + length;
        if (c == '~' && length != 2)
        {
            return null;
        }
        var before = at > 0 ? _text[at - 1] : ' ';
        var after = next < _text.Length ? _text[next] : ' ';
        var isLeft = !char.IsWhiteSpace(after) && (!IsPunctuation(after) || char.IsWhiteSpace(before) || IsPunctuation(before));
        var isRight = !char.IsWhiteSpace(before) && (!IsPunctuation(before) || char.IsWhiteSpace(after) || IsPunctuation(after));
        var canOpen = c == '_' ? isLeft && (!isRight || IsPunctuation(before)) : isLeft;
        var canClose = c == '_' ? isRight && (!isLeft || IsPunctuation(after)) : isRight;
        return canOpen || canClose
            ? new InlineNode { Marker = c, Count = length, Original = length, CanOpen = canOpen, CanClose = canClose }
            : null;
    }

    private int RunLength(int at, int end, char c)
    {
        var stop = at;
        while (stop < end && _text[stop] == c)
        {
            stop++;
        }
        return stop - at;
    }

    // For each index, the first index at or after it whose character matches, or the text's length.
    private int[] NextWhere(Func<char, bool> matches)
    {
        var next = new int[_text.Length + 1];
        next[_text.Length] = _text.Length;
        for (var i = _text.Length - 1; i >= 0; i--)
        {
            next[i] = matches(_text[i]) ? i : next[i + 1];
        }
        return next;
    }

    private static bool IsPunctuation(char c) => char.IsPunctuation(c) || char.IsSymbol(c);

    private static Uri? SafeLink(string target) =>
        Uri.TryCreate(target, UriKind.Absolute, out var uri)
        && (uri.Scheme == Uri.UriSchemeHttps || uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeMailto)
            ? uri
            : null;
}

/// <summary>A piece of one run of text: plain or code text, a marker run, or a finished link.</summary>
internal sealed class InlineNode
{
    public string Text { get; init; } = "";
    public bool IsCode { get; init; }
    public List<InlineSpan>? Inner { get; init; }
    public char Marker { get; init; }
    public int Count { get; set; }
    public int Original { get; init; }
    public bool CanOpen { get; init; }
    public bool CanClose { get; init; }
    public int Prev { get; set; } = -1;
    public int Next { get; set; } = -1;
}

/// <summary>
/// CommonMark's emphasis pass over one run's nodes: each closer looks back along a linked stack of openers, with a
/// floor per marker kind so a closer never walks past openers an earlier closer already ruled out; matched styles
/// are recorded as depth changes at their two ends and summed in one sweep.
/// </summary>
internal static class InlineEmphasis
{
    private const int Bold = 0;
    private const int Italic = 1;
    private const int Struck = 2;

    public static List<InlineSpan> Emit(List<InlineNode> nodes, Uri? link)
    {
        var depth = new int[3, nodes.Count + 1];
        Match(nodes, depth);
        var spans = new List<InlineSpan>(nodes.Count);
        var (bold, italic, struck) = (0, 0, 0);
        for (var i = 0; i < nodes.Count; i++)
        {
            bold += depth[Bold, i];
            italic += depth[Italic, i];
            struck += depth[Struck, i];
            var style = (bold > 0 ? InlineStyle.Bold : 0) | (italic > 0 ? InlineStyle.Italic : 0) | (struck > 0 ? InlineStyle.Strikethrough : 0);
            var node = nodes[i];
            if (node.Inner is { } inner)
            {
                spans.AddRange(inner.Select(s => s with { Style = s.Style | style }));
            }
            else if (node.Marker != '\0')
            {
                spans.Add(new InlineSpan(new string(node.Marker, node.Count), style, link));
            }
            else
            {
                spans.Add(new InlineSpan(node.Text, node.IsCode ? style | InlineStyle.Code : style, link));
            }
        }
        return spans;
    }

    private static void Match(List<InlineNode> nodes, int[,] depth)
    {
        var current = Link(nodes);
        var floors = new int[18];
        Array.Fill(floors, -1);
        while (current >= 0)
        {
            var closer = nodes[current];
            if (!closer.CanClose)
            {
                current = closer.Next;
                continue;
            }
            var floor = FloorOf(closer);
            var opener = closer.Prev;
            // Openers sit in index order along the stack, so the floor is compared by index: the floor's own node
            // may have been unlinked since, and an equality test would then walk past it.
            while (opener > floors[floor] && !Pairs(nodes[opener], closer))
            {
                opener = nodes[opener].Prev;
            }
            if (opener <= floors[floor])
            {
                floors[floor] = closer.Prev;
                var next = closer.Next;
                if (!closer.CanOpen)
                {
                    Unlink(nodes, current);
                }
                current = next;
                continue;
            }
            var open = nodes[opener];
            var used = closer.Marker == '~' || (open.Count >= 2 && closer.Count >= 2) ? 2 : 1;
            open.Count -= used;
            closer.Count -= used;
            var kind = closer.Marker == '~' ? Struck : used == 2 ? Bold : Italic;
            depth[kind, opener + 1]++;
            depth[kind, current]--;
            // Markers between the pair can no longer pair with anything outside it.
            for (var between = open.Next; between >= 0 && between != current; between = nodes[between].Next)
            {
                Unlink(nodes, between);
            }
            if (open.Count == 0)
            {
                Unlink(nodes, opener);
            }
            if (closer.Count == 0)
            {
                var next = closer.Next;
                Unlink(nodes, current);
                current = next;
            }
        }
    }

    // Chains the marker nodes into the stack; the first one's index, or -1.
    private static int Link(List<InlineNode> nodes)
    {
        var (first, last) = (-1, -1);
        for (var i = 0; i < nodes.Count; i++)
        {
            if (nodes[i].Marker == '\0')
            {
                continue;
            }
            nodes[i].Prev = last;
            if (last >= 0)
            {
                nodes[last].Next = i;
            }
            else
            {
                first = i;
            }
            last = i;
        }
        return first;
    }

    private static bool Pairs(InlineNode opener, InlineNode closer)
    {
        if (opener.Marker != closer.Marker || !opener.CanOpen)
        {
            return false;
        }
        // The rule of three: a run that can both open and close pairs only when the lengths do not sum to a
        // multiple of three, unless both are multiples, so "*foo**bar**baz*" nests as typed.
        var isOddMatch = (closer.CanOpen || opener.CanClose)
            && (opener.Original + closer.Original) % 3 == 0
            && !(opener.Original % 3 == 0 && closer.Original % 3 == 0);
        return closer.Marker == '~' || !isOddMatch;
    }

    private static int FloorOf(InlineNode closer) =>
        (closer.Marker switch { '*' => 0, '_' => 1, _ => 2 } * 6) + (closer.CanOpen ? 3 : 0) + (closer.Original % 3);

    private static void Unlink(List<InlineNode> nodes, int index)
    {
        var (prev, next) = (nodes[index].Prev, nodes[index].Next);
        if (prev >= 0)
        {
            nodes[prev].Next = next;
        }
        if (next >= 0)
        {
            nodes[next].Prev = prev;
        }
    }
}
