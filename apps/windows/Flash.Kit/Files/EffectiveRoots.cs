using System.Globalization;
using System.Text;

namespace Flash.Kit.Files;

/// <summary>The roots the core indexes, spelled exactly as the core spells them, and what was dropped.</summary>
/// <param name="Roots">Absolute roots in config order, home expanded, duplicates and nested roots dropped.</param>
/// <param name="Homeless">"~" roots dropped because there is no usable home folder.</param>
/// <param name="Nested">Roots dropped because another root holds them.</param>
public sealed record RootSet(IReadOnlyList<string> Roots, int Homeless, int Nested);

/// <summary>
/// The core's root algorithm, repeated step for step: the index matches an event to its root by a
/// byte prefix of the core's own spelling, so a root spelled any other way silently matches nothing.
/// </summary>
public static class EffectiveRoots
{
    /// <summary>The home folder the core uses: USERPROFILE when set and not empty, else the profile
    /// folder Windows reports (what std's home lookup reads, in that order).</summary>
    public static string? Home(Func<string, string?> environment, Func<string?> profileDirectory)
    {
        var profile = environment("USERPROFILE");
        return string.IsNullOrEmpty(profile) ? profileDirectory() : profile;
    }

    /// <summary>The effective roots of a configured list.</summary>
    public static RootSet Resolve(IReadOnlyList<string> configured, string? home)
    {
        var homeless = 0;
        var expanded = new List<(string Key, string Root)>();
        foreach (var root in configured)
        {
            string? path;
            if (root == "~")
            {
                path = home;
            }
            else if (root.StartsWith("~/", StringComparison.Ordinal) || root.StartsWith("~\\", StringComparison.Ordinal))
            {
                path = home is null ? null : JoinLikeStd(home, root[2..]);
            }
            else
            {
                path = root;
            }
            // The core keeps only roots that are valid UTF-8; a lone surrogate is how a non-UTF-8 name reads here.
            if (path is null || HasLoneSurrogate(path))
            {
                homeless++;
                continue;
            }
            var text = TrimEndSeparators(path.Replace('/', '\\'));
            var key = FolderKey(text);
            if (!expanded.Exists(e => e.Key == key))
            {
                expanded.Add((key, text));
            }
        }
        var roots = new List<string>();
        var nested = 0;
        for (var i = 0; i < expanded.Count; i++)
        {
            var inside = false;
            for (var j = 0; j < expanded.Count && !inside; j++)
            {
                inside = j != i && IsUnder(expanded[i].Key, expanded[j].Key);
            }
            if (inside)
            {
                nested++;
            }
            else
            {
                roots.Add(expanded[i].Root);
            }
        }
        return new RootSet(roots, homeless, nested);
    }

    /// <summary>True when <paramref name="path"/> is <paramref name="root"/> or lies under it, both keys.</summary>
    internal static bool IsUnder(string path, string root)
    {
        if (!path.StartsWith(root, StringComparison.Ordinal))
        {
            return false;
        }
        var rest = path.AsSpan(root.Length);
        return rest.IsEmpty || IsSeparator(root[^1]) || IsSeparator(rest[0]);
    }

    /// <summary>Two spellings of one folder give one key: separators folded, then Unicode lowercase as
    /// the core's string lowercasing does it (full mapping, final sigma by context).</summary>
    public static string FolderKey(string path) => CoreLowercase(path.Replace('\\', '/'));

    private static bool IsSeparator(char c) => c is '\\' or '/';

    // "C:\" stays a root; any other trailing separators go.
    private static string TrimEndSeparators(string path)
    {
        var p = path;
        while (p.Length > 1 && IsSeparator(p[^1]) && !p[..^1].EndsWith(':'))
        {
            p = p[..^1];
        }
        return p;
    }

    // PathBuf::join on Windows: an absolute or prefixed tail replaces the home, a tail that starts at a
    // root keeps only the home's drive or share, a relative tail gets one separator when one is missing.
    private static string JoinLikeStd(string home, string tail)
    {
        if (PrefixLength(tail) > 0)
        {
            return tail;
        }
        if (tail.Length > 0 && IsSeparator(tail[0]))
        {
            return home[..PrefixLength(home)] + tail;
        }
        var prefix = PrefixLength(home);
        var bareDrive = prefix > 0 && prefix == home.Length && home.Length == 2 && home[1] == ':';
        var needSeparator = home.Length > 0 && !IsSeparator(home[^1]) && !bareDrive;
        return needSeparator ? home + "\\" + tail : home + tail;
    }

    // A drive ("C:") or a share ("\\server\share", either separator) at the start of a path.
    private static int PrefixLength(string path)
    {
        if (path.Length >= 2 && char.IsAsciiLetter(path[0]) && path[1] == ':')
        {
            return 2;
        }
        if (path.Length >= 2 && IsSeparator(path[0]) && IsSeparator(path[1]))
        {
            var end = 2;
            while (end < path.Length && !IsSeparator(path[end]))
            {
                end++;
            }
            if (end < path.Length)
            {
                end++;
                while (end < path.Length && !IsSeparator(path[end]))
                {
                    end++;
                }
            }
            return end;
        }
        return 0;
    }

    private static bool HasLoneSurrogate(string s)
    {
        for (var i = 0; i < s.Length; i++)
        {
            if (char.IsHighSurrogate(s[i]) && i + 1 < s.Length && char.IsLowSurrogate(s[i + 1]))
            {
                i++;
            }
            else if (char.IsSurrogate(s[i]))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>Lowercase as the core lowercases a string: each scalar's own lowercase, except that
    /// U+0130 becomes "i" with a combining dot above and a capital sigma at the end of a word becomes
    /// the final form. .NET's invariant lowercasing maps one scalar to one, so it differs on exactly those.</summary>
    internal static string CoreLowercase(string text)
    {
        var runes = new List<Rune>(text.Length);
        foreach (var r in text.EnumerateRunes())
        {
            runes.Add(r);
        }
        var s = new StringBuilder(text.Length);
        for (var i = 0; i < runes.Count; i++)
        {
            var r = runes[i];
            if (r.Value == 0x0130)
            {
                _ = s.Append('i').Append('\u0307');
            }
            else if (r.Value == 0x03A3)
            {
                _ = s.Append(IsWordFinal(runes, i) ? '\u03C2' : '\u03C3');
            }
            else
            {
                _ = s.Append(Rune.ToLowerInvariant(r).ToString());
            }
        }
        return s.ToString();
    }

    // Final_Sigma: a cased letter before (skipping case-ignorable ones) and none after.
    private static bool IsWordFinal(List<Rune> runes, int at)
    {
        bool CasedThen(int from, int step)
        {
            for (var i = from; i >= 0 && i < runes.Count; i += step)
            {
                if (!IsCaseIgnorable(runes[i]))
                {
                    return IsCased(runes[i]);
                }
            }
            return false;
        }
        return CasedThen(at - 1, -1) && !CasedThen(at + 1, 1);
    }

    private static bool IsCased(Rune r) =>
        Rune.GetUnicodeCategory(r) is UnicodeCategory.UppercaseLetter or UnicodeCategory.LowercaseLetter or UnicodeCategory.TitlecaseLetter
        || Rune.ToLowerInvariant(r) != r || Rune.ToUpperInvariant(r) != r;

    private static bool IsCaseIgnorable(Rune r) =>
        Rune.GetUnicodeCategory(r) is UnicodeCategory.NonSpacingMark or UnicodeCategory.EnclosingMark or UnicodeCategory.Format
            or UnicodeCategory.ModifierLetter or UnicodeCategory.ModifierSymbol
        || r.Value is '\'' or '.' or ':' or 0x00B7 or 0x0387 or 0x05F4 or 0x2018 or 0x2019 or 0x2024 or 0x2027
            or 0xFE13 or 0xFE52 or 0xFE55 or 0xFF07 or 0xFF0E or 0xFF1A;
}
