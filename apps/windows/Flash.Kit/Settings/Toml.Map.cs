namespace Flash.Kit.Settings;

/// <summary>TOML inline tables of strings, the fragment form the core uses for StringMap settings
/// (<c>{ "WindowsTerminal.exe" = "ctrl_shift_v", notepad = "type" }</c>).</summary>
public static partial class Toml
{
    /// <summary>An inline table of basic strings; keys sorted so the written config line stays stable.</summary>
    public static string Map(IReadOnlyDictionary<string, string> map)
    {
        ArgumentNullException.ThrowIfNull(map);
        if (map.Count == 0)
        {
            return "{}";
        }
        var pairs = map.Keys.OrderBy(k => k, StringComparer.Ordinal).Select(k => $"{Quote(k)} = {Quote(map[k])}");
        return "{ " + string.Join(", ", pairs) + " }";
    }

    /// <summary>The pairs of an inline table the core wrote, or null when the fragment is not one. Keys may be
    /// bare (<c>a-b_c</c>), quoted, or dotted (<c>a.b = "x"</c>, read back as the key <c>a.b</c>).</summary>
    public static Dictionary<string, string>? StringMap(string fragment)
    {
        var s = fragment.Trim();
        if (s.Length < 2 || s[0] != '{' || s[^1] != '}')
        {
            return null;
        }
        var inner = s[1..^1];
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        var at = 0;
        SkipSpace(inner, ref at);
        while (at < inner.Length)
        {
            if (ReadKey(inner, ref at) is not { } key)
            {
                return null;
            }
            SkipSpace(inner, ref at);
            if (at >= inner.Length || inner[at] != '=')
            {
                return null;
            }
            at++;
            SkipSpace(inner, ref at);
            if (ReadString(inner, ref at) is not { } value)
            {
                return null;
            }
            map[key] = value;
            SkipSpace(inner, ref at);
            if (at < inner.Length)
            {
                if (inner[at] != ',')
                {
                    return null;
                }
                at++;
                SkipSpace(inner, ref at);
            }
        }
        return map;
    }

    // Dotted parts are joined with "." so a dotted app id survives either spelling.
    private static string? ReadKey(string s, ref int at)
    {
        var parts = new List<string>();
        while (true)
        {
            SkipSpace(s, ref at);
            var part = at < s.Length && s[at] is '"' or '\'' ? ReadString(s, ref at) : ReadBare(s, ref at);
            if (part is null)
            {
                return null;
            }
            parts.Add(part);
            SkipSpace(s, ref at);
            if (at < s.Length && s[at] == '.')
            {
                at++;
                continue;
            }
            return string.Join('.', parts);
        }
    }

    private static string? ReadBare(string s, ref int at)
    {
        var start = at;
        while (at < s.Length && (char.IsAsciiLetterOrDigit(s[at]) || s[at] is '_' or '-'))
        {
            at++;
        }
        return at > start ? s[start..at] : null;
    }
}
