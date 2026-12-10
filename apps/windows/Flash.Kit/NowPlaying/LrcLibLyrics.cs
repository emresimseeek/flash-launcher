using System.Globalization;
using System.Net;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.NowPlaying;

/// <summary>The track a lyrics lookup is for. Titles, artists and albums are user data: never logged.</summary>
/// <param name="Title">Track title.</param>
/// <param name="Artist">Artist; may be empty.</param>
/// <param name="Album">Album; may be empty.</param>
/// <param name="Duration">The track's length; zero when unknown.</param>
public sealed record LyricsQuery(string Title, string Artist, string Album, TimeSpan Duration)
{
    /// <summary>The cache key: the same track under any casing is one lookup.</summary>
    public string Key => string.Join('|', Artist.ToLowerInvariant(), Title.ToLowerInvariant(), Album.ToLowerInvariant());
}

/// <summary>How a lyrics lookup ended.</summary>
public enum LyricsOutcome
{
    /// <summary>The service had lyrics (or knows the track is instrumental).</summary>
    Found,
    /// <summary>The service answered and has none.</summary>
    Miss,
    /// <summary>The service could not be asked or did not answer: offline, refused, too slow.</summary>
    Failed,
}

/// <summary>A lookup's answer: the lyrics, or why there are none.</summary>
/// <param name="Outcome">How the lookup ended.</param>
/// <param name="Lyrics">The lyrics; <see cref="LyricsResult.Unavailable"/> unless found.</param>
public sealed record LyricsLookup(LyricsOutcome Outcome, LyricsResult Lyrics)
{
    /// <summary>The service has no lyrics for the track.</summary>
    public static LyricsLookup Miss { get; } = new(LyricsOutcome.Miss, LyricsResult.Unavailable);

    /// <summary>The service could not be reached or did not answer.</summary>
    public static LyricsLookup Failed { get; } = new(LyricsOutcome.Failed, LyricsResult.Unavailable);

    /// <summary>The service had <paramref name="lyrics"/>.</summary>
    public static LyricsLookup Found(LyricsResult lyrics) => new(LyricsOutcome.Found, lyrics);
}

/// <summary>Finds a track's lyrics; the app's source asks lrclib.net and the tests fake it.</summary>
public interface ILyricsSource
{
    /// <summary>The lyrics for <paramref name="query"/>, a miss, or a failure. Runs off the UI thread.</summary>
    Task<LyricsLookup> LoadAsync(LyricsQuery query, CancellationToken cancel);
}

/// <summary>
/// Lyrics from lrclib.net, the free lyrics database the Mac app reads, with no account. An exact lookup
/// (title, artist, album, length) goes first, a text search second. Lyrics and misses are kept for the rest
/// of the run so a track played again costs no request; a failure is not kept, so a lookup made offline is
/// asked again once the track is shown again. Log lines carry status codes and counts only.
/// </summary>
public sealed class LrcLibLyrics : ILyricsSource, IDisposable
{
    /// <summary>The service root.</summary>
    public const string Origin = "https://lrclib.net";

    /// <summary>The largest answer read: a search answer carries whole lyrics for a few dozen records, well
    /// under this; a bigger one is no answer this client expects.</summary>
    public const long MaxResponseBytes = 1L << 20;

    // The service asks every client to name itself with a link; the product name and link are the Mac's.
    private const string Product = "FlashLauncher";
    private const string Link = "(https://github.com/emresimseeek/flash-launcher)";

    // Kept answers: a long listening session revisits a few dozen tracks at most.
    private const int CacheCapacity = 48;

    // One limit over both requests of a lookup: past it the pane says the lookup failed instead of never
    // settling.
    private static readonly TimeSpan _lookupLimit = TimeSpan.FromSeconds(6);

    private readonly HttpClient _http;
    private readonly Lock _gate = new();
    private readonly Dictionary<string, LyricsLookup> _cache = new(StringComparer.Ordinal);
    private readonly Queue<string> _order = new();

    /// <summary>Creates the source over <paramref name="handler"/> (the tests pass a scripted one).</summary>
    /// <param name="version">The app's version, sent in the User-Agent.</param>
    /// <param name="handler">The HTTP handler, or null for the default.</param>
    public LrcLibLyrics(string version, HttpMessageHandler? handler = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(version);
        _http = handler is null ? new HttpClient() : new HttpClient(handler, disposeHandler: false);
        _http.MaxResponseContentBufferSize = MaxResponseBytes;
        _http.DefaultRequestHeaders.UserAgent.ParseAdd(UserAgentFor(version));
    }

    /// <summary>The User-Agent this client sends for app <paramref name="version"/>.</summary>
    public static string UserAgentFor(string version) => $"{Product}/{version} {Link}";

    /// <inheritdoc />
    public async Task<LyricsLookup> LoadAsync(LyricsQuery query, CancellationToken cancel)
    {
        ArgumentNullException.ThrowIfNull(query);
        if (query.Title.Trim().Length == 0)
        {
            return LyricsLookup.Miss;
        }
        lock (_gate)
        {
            if (_cache.TryGetValue(query.Key, out var kept))
            {
                return kept;
            }
        }
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(cancel);
        limit.CancelAfter(_lookupLimit);
        var exact = await GetAsync(ExactUri(query), cancel, limit.Token).ConfigureAwait(false);
        var answer = exact.Outcome == LyricsOutcome.Found
            ? exact
            : Worse(exact, await SearchAsync(SearchUri(query), cancel, limit.Token).ConfigureAwait(false));
        if (answer.Outcome != LyricsOutcome.Failed)
        {
            Keep(query.Key, answer);
        }
        return answer;
    }

    /// <inheritdoc />
    public void Dispose() => _http.Dispose();

    /// <summary>The exact lookup's address.</summary>
    public static Uri ExactUri(LyricsQuery query)
    {
        ArgumentNullException.ThrowIfNull(query);
        var parts = new List<string> { Pair("track_name", query.Title), Pair("artist_name", query.Artist) };
        if (query.Album.Length > 0)
        {
            parts.Add(Pair("album_name", query.Album));
        }
        if (query.Duration > TimeSpan.Zero)
        {
            parts.Add(Pair("duration", Math.Round(query.Duration.TotalSeconds).ToString(CultureInfo.InvariantCulture)));
        }
        return new Uri($"{Origin}/api/get?{string.Join('&', parts)}");
    }

    /// <summary>The search's address: the artist and title as one query.</summary>
    public static Uri SearchUri(LyricsQuery query)
    {
        ArgumentNullException.ThrowIfNull(query);
        var text = query.Artist.Length > 0 ? $"{query.Artist} {query.Title}" : query.Title;
        return new Uri($"{Origin}/api/search?{Pair("q", text)}");
    }

    /// <summary>The lyrics in one lrclib record, or null when it holds none.</summary>
    public static LyricsResult? FromRecord(JsonElement record) =>
        record.ValueKind != JsonValueKind.Object
            ? null
            : SyncedLyrics.From(Text(record, "syncedLyrics"), Text(record, "plainLyrics"),
                record.TryGetProperty("instrumental", out var flag) && flag.ValueKind == JsonValueKind.True);

    // Found wins; otherwise a failure on either request stands, since the one that failed might have found
    // the lyrics, and only two answered misses make a miss.
    private static LyricsLookup Worse(LyricsLookup exact, LyricsLookup search) =>
        search.Outcome == LyricsOutcome.Found ? search
            : exact.Outcome == LyricsOutcome.Failed || search.Outcome == LyricsOutcome.Failed ? LyricsLookup.Failed
            : LyricsLookup.Miss;

    private async Task<LyricsLookup> GetAsync(Uri uri, CancellationToken cancel, CancellationToken limit)
    {
        var (doc, outcome) = await FetchAsync(uri, cancel, limit).ConfigureAwait(false);
        using (doc)
        {
            return doc is not null && FromRecord(doc.RootElement) is { } found ? LyricsLookup.Found(found) : Answer(outcome);
        }
    }

    private async Task<LyricsLookup> SearchAsync(Uri uri, CancellationToken cancel, CancellationToken limit)
    {
        var (doc, outcome) = await FetchAsync(uri, cancel, limit).ConfigureAwait(false);
        using (doc)
        {
            if (doc is not { RootElement.ValueKind: JsonValueKind.Array })
            {
                return Answer(outcome);
            }
            foreach (var record in doc.RootElement.EnumerateArray())
            {
                if (FromRecord(record) is { } found)
                {
                    return LyricsLookup.Found(found);
                }
            }
            return LyricsLookup.Miss;
        }
    }

    private static LyricsLookup Answer(LyricsOutcome outcome) =>
        outcome == LyricsOutcome.Failed ? LyricsLookup.Failed : LyricsLookup.Miss;

    // A 200 with JSON is a document. A refusal of this request itself (404, 400 and the other 4xx) is an
    // answered miss: asking again gets the same answer. A busy or failing service (408, 429, 5xx), a
    // network failure, the lookup limit or a body that is no JSON is a failure. A cancel by the caller
    // goes back to it.
    private async Task<(JsonDocument? Doc, LyricsOutcome Outcome)> FetchAsync(Uri uri, CancellationToken cancel, CancellationToken limit)
    {
        try
        {
            using var response = await _http.GetAsync(uri, limit).ConfigureAwait(false);
            if (response.StatusCode == HttpStatusCode.NotFound)
            {
                return (null, LyricsOutcome.Miss);
            }
            if (response.StatusCode != HttpStatusCode.OK)
            {
                AppLog.Info($"lyrics lookup status={(int)response.StatusCode}");
                return (null, IsPassing(response.StatusCode) ? LyricsOutcome.Failed : LyricsOutcome.Miss);
            }
            var body = await response.Content.ReadAsByteArrayAsync(limit).ConfigureAwait(false);
            return (JsonDocument.Parse(body), LyricsOutcome.Found);
        }
        catch (Exception e) when (!cancel.IsCancellationRequested && e is HttpRequestException or OperationCanceledException or JsonException)
        {
            AppLog.Info($"lyrics lookup failed kind={e.GetType().Name}");
            return (null, LyricsOutcome.Failed);
        }
    }

    /// <summary>Whether <paramref name="status"/> says the service could not answer now, rather than that
    /// the request will never be answered.</summary>
    public static bool IsPassing(HttpStatusCode status) =>
        status is HttpStatusCode.RequestTimeout or HttpStatusCode.TooManyRequests || (int)status >= 500;

    private void Keep(string key, LyricsLookup result)
    {
        lock (_gate)
        {
            if (_cache.TryAdd(key, result))
            {
                _order.Enqueue(key);
                if (_order.Count > CacheCapacity)
                {
                    _ = _cache.Remove(_order.Dequeue());
                }
            }
        }
    }

    private static string? Text(JsonElement record, string name) =>
        record.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    private static string Pair(string name, string value) => $"{name}={Uri.EscapeDataString(value)}";
}
