namespace Flash.Kit.FilePeek;

/// <summary>What a piece of a fenced code block is, for its colour.</summary>
public enum CodeTokenKind
{
    /// <summary>Whitespace, punctuation, operators and ordinary names.</summary>
    Plain,
    /// <summary>A language keyword.</summary>
    Keyword,
    /// <summary>An UpperCamelCase name, read as a type.</summary>
    Type,
    /// <summary>A string or character literal.</summary>
    String,
    /// <summary>A number literal.</summary>
    Number,
    /// <summary>An <c>@attribute</c>, a decorator, a lifetime, or a <c>.member</c> after a dot.</summary>
    Attribute,
    /// <summary>A line or block comment.</summary>
    Comment,
}

/// <summary>A run of a code block: its kind and where it sits in the text.</summary>
/// <param name="Kind">What the run is.</param>
/// <param name="Start">The first character.</param>
/// <param name="Length">How many characters.</param>
public readonly record struct CodeToken(CodeTokenKind Kind, int Start, int Length);

/// <summary>
/// Colours a fenced code block in one forward pass with no regular expressions, so the cost is linear in the
/// text and a reply streaming in can be coloured again on every update. The runs cover the text exactly, in
/// order and without gaps, and neighbours of one kind are merged, which keeps the number of text runs low.
/// Comment markers follow the fence's language: <c>#</c> starts a comment only in the hash languages, so C#'s
/// <c>#region</c> or a CSS colour stays code. Unterminated strings stop at the line end (backtick and triple
/// quoted strings at the end of the text), so a half-streamed block never hangs or overruns.
/// </summary>
public static class CodeSyntaxTokenizer
{
    private static readonly HashSet<string> _keywords = new(StringComparer.Ordinal)
    {
        "abstract", "and", "as", "async", "await", "base", "bool", "break", "byte", "case", "catch", "char", "checked",
        "class", "const", "continue", "crate", "def", "default", "defer", "del", "delegate", "do", "double", "dyn",
        "elif", "else", "enum", "esac", "event", "except", "explicit", "export", "extends", "extern", "false", "fi",
        "final", "finally", "fixed", "float", "fn", "for", "foreach", "from", "func", "function", "go", "goto", "guard",
        "if", "impl", "implements", "import", "in", "init", "int", "interface", "internal", "is", "lambda", "let",
        "lock", "long", "loop", "match", "mod", "module", "mut", "namespace", "new", "nil", "None", "nonlocal", "not",
        "null", "object", "operator", "or", "out", "override", "package", "params", "pass", "private", "protected",
        "pub", "public", "raise", "readonly", "record", "ref", "required", "return", "sbyte", "sealed", "self",
        "Self", "short", "static", "string", "struct", "super", "switch", "then", "this", "throw", "throws", "trait",
        "true", "True", "False", "try", "type", "typeof", "uint", "ulong", "unsafe", "use", "ushort", "using", "val",
        "var", "virtual", "void", "volatile", "when", "where", "while", "with", "yield", "echo", "local",
    };

    private static readonly HashSet<string> _sqlKeywords = new(StringComparer.OrdinalIgnoreCase)
    {
        "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "drop",
        "alter", "index", "join", "inner", "left", "right", "outer", "on", "group", "by", "order", "having", "limit",
        "offset", "as", "and", "or", "not", "null", "is", "in", "like", "distinct", "union", "all", "primary", "key",
        "foreign", "references", "default", "case", "when", "then", "else", "end", "exists", "begin", "commit",
        "with", "integer", "text", "real", "blob", "varchar", "int", "returning", "conflict", "do", "nothing",
    };

    private static readonly HashSet<string> _hashLanguages = new(StringComparer.OrdinalIgnoreCase)
    {
        "python", "py", "ruby", "rb", "sh", "bash", "zsh", "shell", "console", "powershell", "ps1", "pwsh", "yaml",
        "yml", "toml", "perl", "pl", "r", "dockerfile", "docker", "make", "makefile", "cmake", "ini", "conf",
        "nix", "elixir", "ex", "julia", "gitignore", "env",
    };

    private static readonly HashSet<string> _dashLanguages = new(StringComparer.OrdinalIgnoreCase)
    {
        "sql", "sqlite", "postgres", "postgresql", "mysql", "lua", "haskell", "hs",
    };

    private static readonly HashSet<string> _noSlashLanguages = new(StringComparer.OrdinalIgnoreCase)
    {
        "python", "py", "ruby", "rb", "sh", "bash", "zsh", "shell", "console", "powershell", "ps1", "pwsh", "yaml",
        "yml", "toml", "perl", "pl", "r", "dockerfile", "docker", "make", "makefile", "ini", "conf", "lua",
        "haskell", "hs", "elixir", "ex", "julia", "gitignore", "env", "html", "xml", "markdown", "md",
    };

    private static readonly HashSet<string>.AlternateLookup<ReadOnlySpan<char>> _keywordLookup =
        _keywords.GetAlternateLookup<ReadOnlySpan<char>>();

    private static readonly HashSet<string>.AlternateLookup<ReadOnlySpan<char>> _sqlLookup =
        _sqlKeywords.GetAlternateLookup<ReadOnlySpan<char>>();

    /// <summary>The runs of <paramref name="code"/> for a fence tagged <paramref name="language"/> (may be empty).</summary>
    public static IReadOnlyList<CodeToken> Tokenize(string code, string? language)
    {
        var tokens = new List<CodeToken>();
        if (string.IsNullOrEmpty(code))
        {
            return tokens;
        }
        var lang = (language ?? "").Trim();
        var hash = _hashLanguages.Contains(lang);
        var dash = _dashLanguages.Contains(lang);
        var slash = !_noSlashLanguages.Contains(lang);
        var sql = lang.Contains("sql", StringComparison.OrdinalIgnoreCase) || lang.Equals("postgres", StringComparison.OrdinalIgnoreCase);
        var rust = lang.Equals("rust", StringComparison.OrdinalIgnoreCase) || lang.Equals("rs", StringComparison.OrdinalIgnoreCase);
        var python = lang.Equals("python", StringComparison.OrdinalIgnoreCase) || lang.Equals("py", StringComparison.OrdinalIgnoreCase);
        var text = code.AsSpan();
        var n = text.Length;
        var i = 0;
        while (i < n)
        {
            var c = text[i];
            var start = i;
            CodeTokenKind kind;
            if (slash && c == '/' && i + 1 < n && text[i + 1] == '/')
            {
                i = LineEnd(text, i);
                kind = CodeTokenKind.Comment;
            }
            else if (slash && c == '/' && i + 1 < n && text[i + 1] == '*')
            {
                var close = text[(i + 2)..].IndexOf("*/");
                i = close < 0 ? n : i + 2 + close + 2;
                kind = CodeTokenKind.Comment;
            }
            else if (hash && c == '#')
            {
                i = LineEnd(text, i);
                kind = CodeTokenKind.Comment;
            }
            else if (dash && c == '-' && i + 1 < n && text[i + 1] == '-')
            {
                i = LineEnd(text, i);
                kind = CodeTokenKind.Comment;
            }
            else if (python && (c == '"' || c == '\'') && i + 2 < n && text[i + 1] == c && text[i + 2] == c)
            {
                var close = text[(i + 3)..].IndexOf(text.Slice(i, 3));
                i = close < 0 ? n : i + 3 + close + 3;
                kind = CodeTokenKind.String;
            }
            else if (rust && c == '\'' && i + 2 < n && IsIdentStart(text[i + 1]) && text[i + 2] != '\'')
            {
                // A lifetime ('a, 'static), not a character literal.
                i++;
                while (i < n && IsIdentPart(text[i]))
                {
                    i++;
                }
                kind = CodeTokenKind.Attribute;
            }
            else if (c is '"' or '\'' or '`')
            {
                i = StringEnd(text, i, c);
                kind = CodeTokenKind.String;
            }
            else if (char.IsAsciiDigit(c))
            {
                i = NumberEnd(text, i);
                kind = CodeTokenKind.Number;
            }
            else if (c == '@' && i + 1 < n && IsIdentStart(text[i + 1]))
            {
                i += 2;
                while (i < n && (IsIdentPart(text[i]) || text[i] == '.'))
                {
                    i++;
                }
                kind = CodeTokenKind.Attribute;
            }
            else if (IsIdentStart(c))
            {
                while (i < n && IsIdentPart(text[i]))
                {
                    i++;
                }
                kind = Word(text[start..i], afterDot: start > 0 && text[start - 1] == '.', sql);
            }
            else
            {
                // Whitespace and punctuation up to the next character that could start something else.
                i++;
                while (i < n && IsPlainRun(text[i]))
                {
                    i++;
                }
                kind = CodeTokenKind.Plain;
            }
            Add(tokens, kind, start, i - start);
        }
        return tokens;
    }

    /// <summary>The theme brush a run of <paramref name="kind"/> is drawn with (dark and light both).</summary>
    public static string BrushKeyOf(CodeTokenKind kind) => kind switch
    {
        CodeTokenKind.Keyword => "FlashAccentPalettePinkTextBrush",
        CodeTokenKind.Type => "FlashAccentPaletteBlueTextBrush",
        CodeTokenKind.String => "FlashAccentPaletteGreenTextBrush",
        CodeTokenKind.Number => "FlashAccentPaletteOrangeTextBrush",
        CodeTokenKind.Attribute => "FlashAccentPalettePurpleTextBrush",
        CodeTokenKind.Comment => "FlashTextTertiaryBrush",
        _ => "FlashTextPrimaryBrush",
    };

    private static CodeTokenKind Word(ReadOnlySpan<char> word, bool afterDot, bool sql)
    {
        if (sql && _sqlLookup.Contains(word))
        {
            return CodeTokenKind.Keyword;
        }
        if (afterDot)
        {
            return CodeTokenKind.Attribute;
        }
        if (_keywordLookup.Contains(word))
        {
            return CodeTokenKind.Keyword;
        }
        return IsTypeName(word) ? CodeTokenKind.Type : CodeTokenKind.Plain;
    }

    // UpperCamelCase: a capital first and at least one lower-case letter, so ALL_CAPS constants stay plain.
    private static bool IsTypeName(ReadOnlySpan<char> word) =>
        word.Length > 1 && char.IsUpper(word[0]) && word[1..].IndexOfAnyInRange('a', 'z') >= 0;

    private static void Add(List<CodeToken> tokens, CodeTokenKind kind, int start, int length)
    {
        if (tokens.Count > 0 && tokens[^1] is { } last && last.Kind == kind)
        {
            tokens[^1] = last with { Length = last.Length + length };
            return;
        }
        tokens.Add(new CodeToken(kind, start, length));
    }

    private static int LineEnd(ReadOnlySpan<char> text, int from)
    {
        var at = text[from..].IndexOfAny('\r', '\n');
        return at < 0 ? text.Length : from + at;
    }

    private static int StringEnd(ReadOnlySpan<char> text, int from, char quote)
    {
        var i = from + 1;
        while (i < text.Length)
        {
            var c = text[i];
            if (c == '\\')
            {
                i += 2;
                continue;
            }
            if (c == quote)
            {
                return i + 1;
            }
            if (quote != '`' && c is '\r' or '\n')
            {
                return i;
            }
            i++;
        }
        return text.Length;
    }

    private static int NumberEnd(ReadOnlySpan<char> text, int from)
    {
        var i = from + 1;
        while (i < text.Length)
        {
            var c = text[i];
            if (char.IsAsciiLetterOrDigit(c) || c == '_')
            {
                i++;
            }
            else if (c == '.' && i + 1 < text.Length && char.IsAsciiDigit(text[i + 1]))
            {
                i += 2;
            }
            else
            {
                break;
            }
        }
        return i;
    }

    private static bool IsIdentStart(char c) => char.IsLetter(c) || c is '_' or '$';

    private static bool IsIdentPart(char c) => char.IsLetterOrDigit(c) || c is '_' or '$';

    // Characters that never start a token of their own, so a plain run can swallow them.
    private static bool IsPlainRun(char c) =>
        !IsIdentStart(c) && !char.IsAsciiDigit(c) && c is not ('"' or '\'' or '`' or '/' or '#' or '-' or '@');
}
