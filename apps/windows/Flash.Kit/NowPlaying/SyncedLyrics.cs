using System.Globalization;

namespace Flash.Kit.NowPlaying;

/// <summary>One timed line of synced lyrics.</summary>
/// <param name="Time">When the line starts, from the track's start.</param>
/// <param name="Text">The line; never empty.</param>
public sealed record LyricLine(TimeSpan Time, string Text);

/// <summary>What became of a lyrics lookup.</summary>
public enum LyricsKind
{
    /// <summary>Timed lines that follow the track.</summary>
    Synced,
    /// <summary>Untimed text.</summary>
    Plain,
    /// <summary>The track has no vocals.</summary>
    Instrumental,
    /// <summary>Nothing was found, or the lookup failed.</summary>
    Unavailable,
}

/// <summary>A track's lyrics: timed lines, plain text, or neither.</summary>
public sealed record LyricsResult(LyricsKind Kind, IReadOnlyList<LyricLine> Lines, string Text)
{
    /// <summary>No lyrics.</summary>
    public static LyricsResult Unavailable { get; } = new(LyricsKind.Unavailable, [], "");

    /// <summary>A track without vocals.</summary>
    public static LyricsResult Instrumental { get; } = new(LyricsKind.Instrumental, [], "");

    /// <summary>Timed lines.</summary>
    public static LyricsResult Synced(IReadOnlyList<LyricLine> lines) => new(LyricsKind.Synced, lines, "");

    /// <summary>Untimed text.</summary>
    public static LyricsResult Plain(string text) => new(LyricsKind.Plain, [], text);
}

/// <summary>Reads LRC synced lyrics (<c>[mm:ss.xx] line</c>) and finds the line a position stands on.</summary>
public static class SyncedLyrics
{
    // A line lights up a little before its stamp: the eye reads ahead of the voice, and a line lit late
    // reads as lagging.
    private static readonly TimeSpan _lead = TimeSpan.FromMilliseconds(350);

    /// <summary>
    /// The timed lines of <paramref name="lrc"/> in time order. A line may carry several stamps (a chorus
    /// sung twice); tags such as <c>[ar:Artist]</c>, stamps without text and lines without a stamp are left out.
    /// </summary>
    public static IReadOnlyList<LyricLine> Parse(string? lrc)
    {
        if (string.IsNullOrEmpty(lrc))
        {
            return [];
        }
        var lines = new List<LyricLine>();
        foreach (var raw in lrc.Split('\n'))
        {
            var rest = raw.Trim();
            var stamps = new List<TimeSpan>();
            while (rest.StartsWith('[') && rest.IndexOf(']', StringComparison.Ordinal) is var close and > 0)
            {
                if (Stamp(rest[1..close]) is not { } time)
                {
                    break;
                }
                stamps.Add(time);
                rest = rest[(close + 1)..].TrimStart();
            }
            var text = rest.Trim();
            if (stamps.Count == 0 || text.Length == 0)
            {
                continue;
            }
            lines.AddRange(stamps.Select(t => new LyricLine(t, text)));
        }
        // A stable sort: two lines on one stamp keep the file's order.
        return [.. lines.OrderBy(l => l.Time)];
    }

    /// <summary>The line <paramref name="position"/> stands on: the last one started (with the lead), or the
    /// first line before any has; -1 without lines.</summary>
    public static int ActiveIndex(IReadOnlyList<LyricLine> lines, TimeSpan position)
    {
        ArgumentNullException.ThrowIfNull(lines);
        if (lines.Count == 0)
        {
            return -1;
        }
        var active = 0;
        for (var i = 0; i < lines.Count; i++)
        {
            if (lines[i].Time > position + _lead)
            {
                break;
            }
            active = i;
        }
        return active;
    }

    /// <summary>The result for an LRC string and a plain one as a lyrics source answers them: synced lines
    /// first, then plain text, then the instrumental flag; null when it holds none of them.</summary>
    public static LyricsResult? From(string? synced, string? plain, bool instrumental)
    {
        var lines = Parse(synced);
        if (lines.Count > 0)
        {
            return LyricsResult.Synced(lines);
        }
        if (plain?.Trim() is { Length: > 0 } text)
        {
            return LyricsResult.Plain(text);
        }
        return instrumental ? LyricsResult.Instrumental : null;
    }

    private static TimeSpan? Stamp(string stamp)
    {
        var colon = stamp.IndexOf(':', StringComparison.Ordinal);
        if (colon <= 0
            || !int.TryParse(stamp.AsSpan(0, colon), NumberStyles.None, CultureInfo.InvariantCulture, out var minutes)
            || !double.TryParse(stamp.AsSpan(colon + 1), NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var seconds))
        {
            return null;
        }
        return TimeSpan.FromMinutes(minutes) + TimeSpan.FromSeconds(seconds);
    }
}
