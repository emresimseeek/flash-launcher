namespace Flash.Kit.Clipboard;

/// <summary>The tags a clip can carry. The core only adds tags on capture (the per-app rules, plus <c>json</c> on
/// a valid JSON text clip) and has no listing call, so the clipboard filter offers what those rules can produce.</summary>
public static class ClipTagFilter
{
    /// <summary>The setting that holds the per-app tag rules.</summary>
    public const string SettingKey = "clipboard_history.app_tags";

    /// <summary>The tag the core puts on every valid JSON text clip.</summary>
    public const string JsonTag = "json";

    /// <summary>The tags from the rules' comma-separated values plus <see cref="JsonTag"/>, deduplicated
    /// case-insensitively as the core matches them, and sorted for a stable picker.</summary>
    public static IReadOnlyList<string> Tags(IReadOnlyDictionary<string, string>? rules)
    {
        var candidates = (rules?.Values ?? []).SelectMany(v => v.Split(',')).Append(JsonTag);
        var tags = new List<string>();
        foreach (var raw in candidates)
        {
            var tag = raw.Trim();
            if (tag.Length > 0 && !tags.Contains(tag, StringComparer.OrdinalIgnoreCase))
            {
                tags.Add(tag);
            }
        }
        return tags.Order(StringComparer.OrdinalIgnoreCase).ToList();
    }

    /// <summary>The picker's words for a tag entry.</summary>
    public static string Title(string tag) => "#" + tag;

    /// <summary>The picker's entries: every kind at its <see cref="ClipKindFilters.All"/> index, so Tab and the
    /// kind indexes keep working, then one entry per tag.</summary>
    public static IReadOnlyList<string> PickerEntries(IReadOnlyList<string> tags)
    {
        ArgumentNullException.ThrowIfNull(tags);
        return ClipKindFilters.All.Select(ClipKindFilters.Title).Concat(tags.Select(Title)).ToList();
    }

    /// <summary>The picker entry that shows the session's filter: the tag's entry while a tag is picked and still
    /// offered, else the kind's.</summary>
    public static int PickerIndex(ClipKindFilter kind, string tag, IReadOnlyList<string> tags)
    {
        ArgumentNullException.ThrowIfNull(tags);
        var at = tag.Length == 0 ? -1 : IndexOf(tags, tag);
        return at >= 0 ? ClipKindFilters.All.Count + at : ClipKindFilters.IndexOf(kind);
    }

    /// <summary>The tag a picker entry stands for, or null for a kind entry or an index outside the picker.</summary>
    public static string? TagAt(int index, IReadOnlyList<string> tags)
    {
        ArgumentNullException.ThrowIfNull(tags);
        var at = index - ClipKindFilters.All.Count;
        return at >= 0 && at < tags.Count ? tags[at] : null;
    }

    private static int IndexOf(IReadOnlyList<string> tags, string tag)
    {
        for (var i = 0; i < tags.Count; i++)
        {
            if (string.Equals(tags[i], tag, StringComparison.Ordinal))
            {
                return i;
            }
        }
        return -1;
    }
}
