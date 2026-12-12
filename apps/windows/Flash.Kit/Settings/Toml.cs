using System.Globalization;
using System.Text;

namespace Flash.Kit.Settings;

/// <summary>The few TOML value fragments the settings read and write through the core.</summary>
public static partial class Toml
{
    /// <summary>A TOML basic string, quotes, backslashes and control characters escaped.</summary>
    public static string Quote(string text)
    {
        var s = new StringBuilder("\"");
        foreach (var c in text)
        {
            _ = c switch
            {
                '"' => s.Append("\\\""),
                '\\' => s.Append("\\\\"),
                '\n' => s.Append("\\n"),
                '\r' => s.Append("\\r"),
                '\t' => s.Append("\\t"),
                _ when char.IsControl(c) => s.Append(CultureInfo.InvariantCulture, $"\\u{(int)c:X4}"),
                _ => s.Append(c),
            };
        }
        return s.Append('"').ToString();
    }

    /// <summary>The text of a basic string fragment, or null when it is not one.</summary>
    public static string? String(string fragment)
    {
        var s = fragment.Trim();
        var at = 0;
        return ReadString(s, ref at) is { } text && at == s.Length ? text : null;
    }

    /// <summary>A boolean fragment, or null.</summary>
    public static bool? Bool(string fragment) => fragment.Trim() switch
    {
        "true" => true,
        "false" => false,
        _ => null,
    };

    /// <summary>An integer fragment, or null.</summary>
    public static long? Int(string fragment) =>
        long.TryParse(fragment.Trim(), NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out var n) ? n : null;

    /// <summary>An array of basic strings, or null when the fragment is anything else.</summary>
    public static List<string>? StringArray(string fragment)
    {
        var s = fragment.Trim();
        if (s.Length < 2 || s[0] != '[' || s[^1] != ']')
        {
            return null;
        }
        var items = new List<string>();
        var at = 1;
        while (true)
        {
            SkipSpace(s, ref at);
            if (at < s.Length && s[at] == ']')
            {
                return at == s.Length - 1 ? items : null;
            }
            if (ReadString(s, ref at) is not { } item)
            {
                return null;
            }
            items.Add(item);
            SkipSpace(s, ref at);
            if (at < s.Length && s[at] == ',')
            {
                at++;
            }
        }
    }

    /// <summary>An array of basic strings as one fragment.</summary>
    public static string Array(IEnumerable<string> items) => "[" + string.Join(", ", items.Select(Quote)) + "]";

    private static void SkipSpace(string s, ref int at)
    {
        while (at < s.Length && char.IsWhiteSpace(s[at]))
        {
            at++;
        }
    }

    // The core writes a value back in the form its TOML writer picks, and that writer prefers a literal
    // string ('...', no escapes) for text with backslashes, which every Windows path has.
    private static string? ReadLiteral(string s, ref int at)
    {
        var quotes = s.AsSpan(at).StartsWith("'''") ? 3 : 1;
        var close = s.IndexOf(quotes == 3 ? "'''" : "'", at + quotes, StringComparison.Ordinal);
        if (close < 0)
        {
            return null;
        }
        var text = s[(at + quotes)..close];
        at = close + quotes;
        // A multi-line literal drops the newline right after its opening quotes.
        return quotes == 3 && text.StartsWith('\n') ? text[1..] : quotes == 3 && text.StartsWith("\r\n", StringComparison.Ordinal) ? text[2..] : text;
    }

    private static string? ReadString(string s, ref int at)
    {
        if (at < s.Length && s[at] == '\'')
        {
            return ReadLiteral(s, ref at);
        }
        if (at >= s.Length || s[at] != '"' || s.AsSpan(at).StartsWith("\"\"\""))
        {
            return null;
        }
        var text = new StringBuilder();
        for (at++; at < s.Length; at++)
        {
            var c = s[at];
            if (c == '"')
            {
                at++;
                return text.ToString();
            }
            if (c != '\\')
            {
                text.Append(c);
                continue;
            }
            if (++at >= s.Length)
            {
                return null;
            }
            switch (s[at])
            {
                case '"': text.Append('"'); break;
                case '\\': text.Append('\\'); break;
                case 'n': text.Append('\n'); break;
                case 'r': text.Append('\r'); break;
                case 't': text.Append('\t'); break;
                case 'u' when at + 4 < s.Length && int.TryParse(s.AsSpan(at + 1, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var u):
                    text.Append((char)u);
                    at += 4;
                    break;
                default:
                    return null;
            }
        }
        return null;
    }
}
