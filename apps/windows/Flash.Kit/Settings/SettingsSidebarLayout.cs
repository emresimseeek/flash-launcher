namespace Flash.Kit.Settings;

/// <summary>The groups the settings sidebar sorts its pages into, in the order it shows them.</summary>
public static class SettingsGroups
{
    /// <summary>The app's own setup: hotkeys, look and desktop.</summary>
    public const string General = "General";

    /// <summary>Dictation and the remaining extension pages.</summary>
    public const string Intelligence = "Intelligence";

    /// <summary>The everyday tools: clipboard, snippets, links and files.</summary>
    public const string Productivity = "Productivity";

    /// <summary>What extends Flash: plugins and the browser extension.</summary>
    public const string Ecosystem = "Ecosystem";

    /// <summary>Backup, sync and the advanced options.</summary>
    public const string System = "System";

    /// <summary>The known groups in sidebar order; a group not named here follows them.</summary>
    public static readonly IReadOnlyList<string> Order = [General, Intelligence, Productivity, Ecosystem, System];
}

/// <summary>One line of the settings sidebar: a group label (<see cref="Entry"/> null) or a page.</summary>
/// <param name="Group">The group the line belongs to; a label's text.</param>
/// <param name="Entry">The page, or null for the group's label.</param>
public sealed record SettingsSidebarSlot(string Group, SettingsPageEntry? Entry)
{
    /// <summary>Whether the line is a group label rather than a page.</summary>
    public bool IsHeader => Entry is null;
}

/// <summary>
/// Lays the registered pages out as the sidebar draws them: each group's label, then its pages in the
/// order they were registered. Known groups come first in <see cref="SettingsGroups.Order"/>, any other
/// group after them in the order its first page was registered, and a group without pages is left out.
/// </summary>
public static class SettingsSidebarLayout
{
    /// <summary>The sidebar's lines for <paramref name="entries"/>.</summary>
    public static IReadOnlyList<SettingsSidebarSlot> Build(IReadOnlyList<SettingsPageEntry> entries)
    {
        entries = entries.Where(e => e.InSidebar).ToList();
        var groups = new List<string>();
        foreach (var entry in entries)
        {
            if (!groups.Contains(entry.Group, StringComparer.Ordinal))
            {
                groups.Add(entry.Group);
            }
        }
        var ordered = SettingsGroups.Order.Where(g => groups.Contains(g, StringComparer.Ordinal))
            .Concat(groups.Where(g => !SettingsGroups.Order.Contains(g, StringComparer.Ordinal)));
        var slots = new List<SettingsSidebarSlot>();
        foreach (var group in ordered)
        {
            slots.Add(new SettingsSidebarSlot(group, null));
            slots.AddRange(entries.Where(e => e.Group == group).Select(e => new SettingsSidebarSlot(group, e)));
        }
        return slots;
    }

    /// <summary>The sidebar's lines for <paramref name="entries"/> matching <paramref name="query"/> across page
    /// titles, descriptions, groups and keywords; a blank query returns the full sidebar.</summary>
    public static IReadOnlyList<SettingsSidebarSlot> Filter(IReadOnlyList<SettingsPageEntry> entries, string? query)
    {
        var trimmed = query?.Trim() ?? "";
        if (trimmed.Length == 0)
        {
            return Build(entries);
        }
        var terms = trimmed.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var matched = entries.Where(e => e.InSidebar && MatchesAll(e, terms)).ToList();
        return Build(matched);
    }

    /// <summary>The first page slot in <paramref name="slots"/>, or null when nothing matched.</summary>
    public static SettingsPageEntry? FirstPage(IReadOnlyList<SettingsSidebarSlot> slots) =>
        slots.FirstOrDefault(s => s.Entry is not null)?.Entry;

    /// <summary>The pages alone, in the order the sidebar shows them.</summary>
    public static IReadOnlyList<SettingsPageEntry> Pages(IReadOnlyList<SettingsSidebarSlot> slots) =>
        slots.Where(s => s.Entry is not null).Select(s => s.Entry!).ToList();

    private static bool MatchesAll(SettingsPageEntry entry, string[] terms)
    {
        foreach (var term in terms)
        {
            if (!MatchesTerm(entry, term))
            {
                return false;
            }
        }
        return true;
    }

    private static bool MatchesTerm(SettingsPageEntry entry, string term) =>
        entry.Title.Contains(term, StringComparison.OrdinalIgnoreCase)
        || entry.Id.Contains(term, StringComparison.OrdinalIgnoreCase)
        || entry.Group.Contains(term, StringComparison.OrdinalIgnoreCase)
        || (entry.Description is { } desc && desc.Contains(term, StringComparison.OrdinalIgnoreCase))
        || entry.Keywords.Any(k => k.Contains(term, StringComparison.OrdinalIgnoreCase));
}
