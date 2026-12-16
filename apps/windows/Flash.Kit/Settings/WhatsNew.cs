using Flash.Kit.Support;

namespace Flash.Kit.Settings;

/// <summary>What one line of the release notes is.</summary>
public enum NotesLineKind
{
    /// <summary>"## " a release heading.</summary>
    Heading,
    /// <summary>"### " a group heading.</summary>
    Subheading,
    /// <summary>"- " a bullet.</summary>
    Bullet,
    /// <summary>An empty line.</summary>
    Blank,
    /// <summary>Plain text.</summary>
    Text,
}

/// <summary>One classified line; inline Markdown stays as plain text.</summary>
public sealed record NotesLine(NotesLineKind Kind, string Text);

/// <summary>
/// The What's New state over the data-folder store, which a cleared cache does not touch: a fresh install
/// stores the version and shows no row; a different stored version raises the row, unless the bundled
/// notes are only the placeholder; opening the window stores the version.
/// </summary>
public sealed class WhatsNew(IKeyValueStore state, string version, string? notes)
{
    /// <summary>The key of the last version seen.</summary>
    public const string LastSeenKey = "lastSeenVersion";

    /// <summary>The bundled line when a build has no section in the change log.</summary>
    public const string Placeholder = "No release notes for this build.";

    /// <summary>Whether the home shows the What's-new row.</summary>
    public bool RowWanted { get; private set; }

    /// <summary>The bundled notes.</summary>
    public string Notes => notes ?? Placeholder;

    /// <summary>Reads the state at start.</summary>
    public void Start()
    {
        var seen = state.Get(LastSeenKey);
        if (seen is null || IsPlaceholder(notes))
        {
            RowWanted = false;
            if (seen != version)
            {
                state.Set(LastSeenKey, version);
            }
            return;
        }
        RowWanted = seen != version;
    }

    /// <summary>The window was opened: the row goes at the next home.</summary>
    public void MarkSeen()
    {
        state.Set(LastSeenKey, version);
        RowWanted = false;
    }

    /// <summary>Whether <paramref name="text"/> is the placeholder (or missing).</summary>
    public static bool IsPlaceholder(string? text) => string.IsNullOrWhiteSpace(text) || text.Trim() == Placeholder;

    /// <summary>The section of <paramref name="changelog"/> for <paramref name="version"/>: from its "## version"
    /// heading to the next "## " heading, or the placeholder when there is none.</summary>
    public static string SectionFor(string? changelog, string version)
    {
        if (changelog is null)
        {
            return Placeholder;
        }
        var lines = changelog.Replace("\r\n", "\n", StringComparison.Ordinal).Split('\n');
        var start = Array.FindIndex(lines, l => l.StartsWith("## ", StringComparison.Ordinal)
            && (l[3..].Trim() == version || l[3..].StartsWith(version + " ", StringComparison.Ordinal)));
        if (start < 0)
        {
            return Placeholder;
        }
        var end = Array.FindIndex(lines, start + 1, l => l.StartsWith("## ", StringComparison.Ordinal));
        return string.Join("\n", lines[start..(end < 0 ? lines.Length : end)]).TrimEnd();
    }

    /// <summary>The lines of the notes, classified for the window.</summary>
    public static IReadOnlyList<NotesLine> Lines(string text) =>
        text.Replace("\r\n", "\n", StringComparison.Ordinal).Split('\n').Select(Classify).ToList();

    /// <summary>Parses inline Markdown spans (<c>**bold**</c>, <c>*italic*</c>, <c>`code`</c>, links) for release-note text.</summary>
    public static IReadOnlyList<Flash.Kit.Notes.InlineSpan> InlineSpans(string text) =>
        Flash.Kit.Notes.InlineMarkdown.Parse(text);

    /// <summary>Splits a release heading such as <c>"0.3.3 — 2026-12-16"</c> into version and optional date.</summary>
    public static (string Version, string Date) SplitHeading(string heading)
    {
        var trimmed = heading.Trim();
        foreach (var sep in new[] { " \u2014 ", " - " })
        {
            var idx = trimmed.IndexOf(sep, StringComparison.Ordinal);
            if (idx > 0)
            {
                return (trimmed[..idx].Trim(), trimmed[(idx + sep.Length)..].Trim());
            }
        }
        return (trimmed, "");
    }

    private static NotesLine Classify(string line) => line switch
    {
        _ when line.StartsWith("### ", StringComparison.Ordinal) => new(NotesLineKind.Subheading, line[4..].Trim()),
        _ when line.StartsWith("## ", StringComparison.Ordinal) => new(NotesLineKind.Heading, line[3..].Trim()),
        _ when line.StartsWith("- ", StringComparison.Ordinal) => new(NotesLineKind.Bullet, line[2..].Trim()),
        _ when line.Trim().Length == 0 => new(NotesLineKind.Blank, ""),
        _ => new(NotesLineKind.Text, line.Trim()),
    };
}
