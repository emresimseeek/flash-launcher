using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Flash.Core;

namespace Flash.Kit.NowPlaying;

/// <summary>One fed track and the session its token stands for, as read.</summary>
public sealed record NowPlayingEntry(TrackRecord Record, MediaSessionInfo Session)
{
    /// <summary>Which session a command for this track goes to.</summary>
    public MediaTarget Target => Session.Target;
}

/// <summary>
/// Turns a read of the media sessions into the core's now-playing feed. The core refuses a whole feed
/// over one bad record, so every limit it checks is met here: at most <see cref="MaxTracks"/> tracks,
/// unique tokens of <c>[a-z0-9.]</c> within <see cref="TokenMaxBytes"/>, no string over
/// <see cref="MaxStringBytes"/> UTF-8 bytes or holding a NUL, and a non-empty app name.
/// </summary>
public static class NowPlayingTracks
{
    /// <summary>Most tracks one feed may carry (<c>FLASH_NOW_PLAYING_MAX_TRACKS</c>).</summary>
    public const int MaxTracks = 16;

    /// <summary>Longest token in bytes (<c>NOW_PLAYING_TOKEN_MAX_BYTES</c>).</summary>
    public const int TokenMaxBytes = 32;

    /// <summary>Longest string in UTF-8 bytes (<c>FLASH_APP_MAX_STRING_BYTES</c>).</summary>
    public const int MaxStringBytes = 4096;

    /// <summary>The app name a session gets when nothing better is known.</summary>
    public const string FallbackAppName = "Media";

    /// <summary>The prefix of a now-playing row's item key; the token follows it.</summary>
    public const string ItemKeyPrefix = "now_playing:";

    /// <summary>
    /// The feed for <paramref name="sessions"/>: playing tracks first, then paused ones, each keeping the
    /// system's order, and closed or stopped sessions left out. <paramref name="appName"/> names an app
    /// from its AUMID and runs once per session.
    /// </summary>
    public static IReadOnlyList<NowPlayingEntry> Build(IReadOnlyList<MediaSessionInfo> sessions, Func<string, string?> appName)
    {
        ArgumentNullException.ThrowIfNull(sessions);
        ArgumentNullException.ThrowIfNull(appName);
        var shown = sessions.Where(s => s.State is MediaPlaybackState.Playing or MediaPlaybackState.Paused or MediaPlaybackState.Changing)
            .OrderBy(s => s.State == MediaPlaybackState.Playing ? 0 : 1)
            .Take(MaxTracks)
            .ToList();
        var taken = new HashSet<string>(StringComparer.Ordinal);
        var entries = new List<NowPlayingEntry>(shown.Count);
        foreach (var s in shown)
        {
            var token = UniqueToken(Token(s.AppId, s.Ordinal), taken);
            var name = Clean(NameOrFallback(s.AppId, appName));
            entries.Add(new NowPlayingEntry(
                new TrackRecord(
                    token,
                    Clean(s.Title),
                    Clean(s.Artist),
                    Clean(s.Album),
                    name.Length > 0 ? name : FallbackAppName,
                    Clean(s.AppId),
                    s.State == MediaPlaybackState.Playing ? TrackFlags.Playing : TrackFlags.None),
                s));
        }
        return entries;
    }

    /// <summary>
    /// A session's token: a hash of its AUMID and its ordinal among that app's sessions, so it stays the
    /// same across reads while the session lives and never moves to another app's session when one
    /// before it goes away, as a list index would.
    /// </summary>
    public static string Token(string appId, int ordinal)
    {
        ArgumentNullException.ThrowIfNull(appId);
        // FNV-1a over the UTF-16 code units: stable across processes, unlike string.GetHashCode.
        var hash = 2166136261u;
        foreach (var c in appId)
        {
            hash = (hash ^ c) * 16777619u;
        }
        return string.Create(CultureInfo.InvariantCulture, $"{hash:x8}.{Math.Max(ordinal, 0)}");
    }

    /// <summary>The first of <paramref name="count"/> rows whose item key carries <paramref name="token"/>,
    /// or -1.</summary>
    public static int RowOf(string token, int count, Func<int, string> itemKeyAt)
    {
        ArgumentNullException.ThrowIfNull(token);
        ArgumentNullException.ThrowIfNull(itemKeyAt);
        for (var row = 0; row < count; row++)
        {
            if (TokenFromItemKey(itemKeyAt(row)) == token)
            {
                return row;
            }
        }
        return -1;
    }

    /// <summary>
    /// A key that changes whenever the cover <paramref name="entry"/> shows may have: another player or
    /// track, or a metadata change the player reported (a cover that arrives after its title). Empty for
    /// no track. The Media Controller and the tray player share covers under it.
    /// </summary>
    public static string ArtKey(NowPlayingEntry? entry) =>
        entry is { Record: var r, Session: var s }
            ? string.Create(CultureInfo.InvariantCulture, $"{r.Token}|{r.Title}|{r.Album}|{s.PropertiesStamp}")
            : "";

    /// <summary>A digest of an encoded cover: the same bytes under a new key need no new decode.</summary>
    public static string ArtHash(byte[] encoded)
    {
        ArgumentNullException.ThrowIfNull(encoded);
        return Convert.ToHexString(SHA256.HashData(encoded));
    }

    /// <summary>The token inside a now-playing row's item key, or null for any other key.</summary>
    public static string? TokenFromItemKey(string itemKey) =>
        itemKey.StartsWith(ItemKeyPrefix, StringComparison.Ordinal) && itemKey.Length > ItemKeyPrefix.Length
            ? itemKey[ItemKeyPrefix.Length..]
            : null;

    /// <summary>A display name for an AUMID with no catalog entry: the part a person would recognise,
    /// never empty.</summary>
    public static string NameFromAppId(string appId)
    {
        var name = appId ?? "";
        // A packaged app's AUMID is <family>!<app id>: the app id is the readable half.
        var bang = name.LastIndexOf('!');
        if (bang >= 0)
        {
            name = name[(bang + 1)..];
        }
        if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            name = name[..^4];
        }
        // Reverse-domain ids (Microsoft.ZuneMusic) read best by their last part.
        var dot = name.LastIndexOf('.');
        if (dot >= 0 && dot < name.Length - 1)
        {
            name = name[(dot + 1)..];
        }
        var slash = name.LastIndexOfAny(['\\', '/']);
        if (slash >= 0)
        {
            name = name[(slash + 1)..];
        }
        name = name.Trim();
        return name.Length > 0 ? name : FallbackAppName;
    }

    /// <summary><paramref name="text"/> without NULs and cut to at most <see cref="MaxStringBytes"/>
    /// UTF-8 bytes, never inside a character.</summary>
    public static string Clean(string? text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return "";
        }
        var clean = text.Contains('\0', StringComparison.Ordinal) ? text.Replace("\0", "", StringComparison.Ordinal) : text;
        return TruncateUtf8(clean, MaxStringBytes);
    }

    /// <summary><paramref name="text"/> cut to at most <paramref name="maxBytes"/> UTF-8 bytes on a rune
    /// boundary.</summary>
    public static string TruncateUtf8(string text, int maxBytes)
    {
        if (Encoding.UTF8.GetByteCount(text) <= maxBytes)
        {
            return text;
        }
        var builder = new StringBuilder();
        var used = 0;
        foreach (var rune in text.EnumerateRunes())
        {
            var size = rune.Utf8SequenceLength;
            if (used + size > maxBytes)
            {
                break;
            }
            builder.Append(rune.ToString());
            used += size;
        }
        return builder.ToString();
    }

    private static string NameOrFallback(string appId, Func<string, string?> appName)
    {
        string? name = null;
        try
        {
            name = appName(appId);
        }
        catch (InvalidOperationException)
        {
            // A catalog changing under the lookup leaves the derived name.
        }
        return string.IsNullOrWhiteSpace(name) ? NameFromAppId(appId) : name;
    }

    // Two AUMIDs whose hashes meet would share a token, which the core refuses for the whole feed. The
    // longest result (8 hex digits, a 10-digit ordinal and a 2-digit suffix) stays within TokenMaxBytes.
    private static string UniqueToken(string token, HashSet<string> taken)
    {
        var candidate = token;
        for (var n = 1; !taken.Add(candidate); n++)
        {
            candidate = string.Create(CultureInfo.InvariantCulture, $"{token}.{n}");
        }
        return candidate;
    }
}
