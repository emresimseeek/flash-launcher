using System.Globalization;
using System.Net;
using System.Security.Cryptography;
using System.Text;

namespace Flash.Kit.Icons;

/// <summary>Where Quicklink favicons come from (<c>quicklinks.favicon_provider</c>).</summary>
public enum FaviconProvider
{
    /// <summary>No favicon is fetched or shown (the default).</summary>
    Off,
    /// <summary>DuckDuckGo's icon service.</summary>
    DuckDuckGo,
    /// <summary>Google's icon service.</summary>
    Google,
}

/// <summary>Reading and naming <see cref="FaviconProvider"/>.</summary>
public static class FaviconProviders
{
    /// <summary>The providers in the order the Settings picker lists them.</summary>
    public static IReadOnlyList<FaviconProvider> All { get; } = [FaviconProvider.Off, FaviconProvider.DuckDuckGo, FaviconProvider.Google];

    /// <summary>The provider a setting value names; anything unknown is off.</summary>
    public static FaviconProvider Parse(string? value) => value switch
    {
        "duckduckgo" => FaviconProvider.DuckDuckGo,
        "google" => FaviconProvider.Google,
        _ => FaviconProvider.Off,
    };

    /// <summary>The setting value.</summary>
    public static string Value(FaviconProvider provider) => provider switch
    {
        FaviconProvider.DuckDuckGo => "duckduckgo",
        FaviconProvider.Google => "google",
        _ => "off",
    };

    /// <summary>The label the picker shows.</summary>
    public static string Title(FaviconProvider provider) => provider switch
    {
        FaviconProvider.DuckDuckGo => "DuckDuckGo",
        FaviconProvider.Google => "Google",
        _ => "Off",
    };

    /// <summary>The icon request for <paramref name="host"/>, or null when the provider is off.</summary>
    public static Uri? RequestUri(FaviconProvider provider, string host) => provider switch
    {
        FaviconProvider.DuckDuckGo => new Uri($"https://icons.duckduckgo.com/ip3/{host}.ico"),
        FaviconProvider.Google => new Uri($"https://www.google.com/s2/favicons?domain={host}&sz=64"),
        _ => null,
    };
}

/// <summary>Host rules: only public DNS names leave the machine, never an address, a local name or a template.</summary>
public static class FaviconHost
{
    private static readonly string[] _localSuffixes = [".local", ".localhost", ".internal", ".lan", ".home", ".arpa", ".corp"];

    /// <summary>The lower-case host of an http(s) Quicklink template, or null when it is not a safe public name.</summary>
    public static string? FromTemplate(string template)
    {
        ArgumentNullException.ThrowIfNull(template);
        var text = template.Trim();
        var schemeEnd = text.IndexOf("://", StringComparison.Ordinal);
        if (schemeEnd < 0)
        {
            return null;
        }
        var scheme = text[..schemeEnd].ToLowerInvariant();
        if (scheme is not ("https" or "http"))
        {
            return null;
        }
        var rest = text[(schemeEnd + 3)..];
        var end = rest.IndexOfAny(['/', '?', '#']);
        var authority = end < 0 ? rest : rest[..end];
        var at = authority.LastIndexOf('@');
        if (at >= 0)
        {
            authority = authority[(at + 1)..];
        }
        if (authority.StartsWith('['))
        {
            return null;
        }
        var colon = authority.IndexOf(':');
        var host = (colon < 0 ? authority : authority[..colon]).ToLowerInvariant();
        return IsSafe(host) ? host : null;
    }

    /// <summary>Whether <paramref name="host"/> is a public DNS name a provider may be told.</summary>
    public static bool IsSafe(string host)
    {
        if (string.IsNullOrEmpty(host) || host.Length > 253 || !host.Contains('.') || host.StartsWith('.') || host.EndsWith('.')
            || !host.All(c => char.IsAsciiLetterOrDigit(c) || c is '.' or '-'))
        {
            return false;
        }
        // An all-numeric host is an IPv4 address: private ranges must never be named to a provider.
        if (host.All(c => char.IsAsciiDigit(c) || c == '.') || IPAddress.TryParse(host, out _))
        {
            return false;
        }
        if (host == "localhost" || _localSuffixes.Any(s => host.EndsWith(s, StringComparison.Ordinal)))
        {
            return false;
        }
        return true;
    }

    /// <summary>The file name of a host's cached icon; the host itself never appears on disk.</summary>
    public static string FileName(string host)
    {
        var hash = SHA256.HashData(Encoding.UTF8.GetBytes(host));
        var text = new StringBuilder(hash.Length * 2 + 4);
        foreach (var b in hash)
        {
            text.Append(b.ToString("x2", CultureInfo.InvariantCulture));
        }
        return text.Append(".png").ToString();
    }
}

/// <summary>The selected text a Quicklink's empty argument starts with (<c>quicklinks.pass_selected_text</c>).</summary>
public static class QuicklinkPrefill
{
    /// <summary>The core's limit for one argument value, in UTF-8 bytes.</summary>
    public const int MaxBytes = 1024;

    /// <summary>The first line of <paramref name="selection"/>, without control characters, trimmed and cut to the
    /// core's limit on a whole character; null when nothing is left.</summary>
    public static string? Clean(string? selection)
    {
        if (string.IsNullOrEmpty(selection))
        {
            return null;
        }
        var end = selection.IndexOfAny(['\r', '\n']);
        var line = new string((end < 0 ? selection : selection[..end]).Where(c => !char.IsControl(c)).ToArray()).Trim();
        var text = new StringBuilder();
        var bytes = 0;
        foreach (var rune in line.EnumerateRunes())
        {
            bytes += rune.Utf8SequenceLength;
            if (bytes > MaxBytes)
            {
                break;
            }
            text.Append(rune.ToString());
        }
        var result = text.ToString().Trim();
        return result.Length == 0 ? null : result;
    }
}

/// <summary>Fetches one favicon; HttpClient in the app, a fake in the tests.</summary>
public interface IFaviconFetcher
{
    /// <summary>The icon's bytes, or null for any failure.</summary>
    Task<byte[]?> FetchAsync(Uri uri);
}

/// <summary>Turns fetched icon bytes (ICO, PNG, ...) into PNG bytes, or null when they are not an image.</summary>
public interface IFaviconTranscoder
{
    /// <summary>The PNG, or null.</summary>
    Task<byte[]?> ToPngAsync(byte[] data);
}

/// <summary>An HttpClient with no cookies, no proxy credentials, no caching, a 5 s timeout and a 512 KiB cap.</summary>
public sealed class HttpFaviconFetcher : IFaviconFetcher, IDisposable
{
    /// <summary>A favicon is a few kilobytes; anything far larger is not one.</summary>
    public const int MaxIconBytes = 524_288;

    private readonly HttpClient _client;

    /// <summary>Creates the fetcher.</summary>
    public HttpFaviconFetcher()
    {
        var handler = new SocketsHttpHandler
        {
            UseCookies = false,
            AllowAutoRedirect = true,
            MaxAutomaticRedirections = 3,
            PreAuthenticate = false,
            UseProxy = true,
            Credentials = null,
        };
        _client = new HttpClient(handler)
        {
            Timeout = TimeSpan.FromSeconds(5),
            MaxResponseContentBufferSize = MaxIconBytes,
        };
    }

    /// <inheritdoc />
    public async Task<byte[]?> FetchAsync(Uri uri)
    {
        try
        {
            using var response = await _client.GetAsync(uri, HttpCompletionOption.ResponseContentRead).ConfigureAwait(false);
            if (response.StatusCode != HttpStatusCode.OK)
            {
                return null;
            }
            var data = await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
            return data.Length is > 0 and <= MaxIconBytes ? data : null;
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or InvalidOperationException)
        {
            return null;
        }
    }

    /// <inheritdoc />
    public void Dispose() => _client.Dispose();
}

/// <summary>
/// Quicklink favicons in memory and in <c>&lt;cache&gt;/favicons/</c>, as on the Mac. Lookups never wait: a miss
/// starts a background load and <see cref="ImageReady"/> asks the rows to draw again. With the provider off
/// nothing is fetched, read or shown. Used on the UI thread; <paramref name="post"/> brings a finished load back there.
/// </summary>
public sealed class FaviconCache(string folder, IFaviconFetcher fetcher, IFaviconTranscoder transcoder, Action<Action> post)
{
    private readonly Dictionary<string, byte[]> _memory = new(StringComparer.Ordinal);
    private readonly HashSet<string> _pending = new(StringComparer.Ordinal);
    private readonly HashSet<string> _failed = new(StringComparer.Ordinal);
    private readonly List<Task> _loads = [];
    private FaviconProvider _provider = FaviconProvider.Off;

    /// <summary>Raised on the UI thread when a new icon is ready.</summary>
    public event Action? ImageReady;

    /// <summary>How many loads were started.</summary>
    public int LoadCount { get; private set; }

    /// <summary>The provider in force; a change forgets past failures.</summary>
    public FaviconProvider Provider
    {
        get => _provider;
        set
        {
            if (_provider == value)
            {
                return;
            }
            _provider = value;
            _failed.Clear();
        }
    }

    /// <summary>The PNG bytes for a Quicklink template's host, or null (and a load starts) when not ready yet.</summary>
    public byte[]? PngFor(string template)
    {
        if (_provider == FaviconProvider.Off || FaviconHost.FromTemplate(template) is not { } host)
        {
            return null;
        }
        if (_memory.TryGetValue(host, out var png))
        {
            return png;
        }
        Load(host);
        return null;
    }

    /// <summary>The prefix a launcher row's icon key gets when it asks for a Quicklink's favicon by template.</summary>
    public const string KeyPrefix = "favicon:";

    /// <summary>The cached PNG file for a Quicklink template's host once it is loaded, or null (and a load starts).</summary>
    public string? FileFor(string template) =>
        PngFor(template) is not null && FaviconHost.FromTemplate(template) is { } host ? Path.Combine(folder, FaviconHost.FileName(host)) : null;

    /// <summary>Waits for every started load (tests).</summary>
    public Task SettleAsync() => Task.WhenAll(_loads.ToArray());

    private void Load(string host)
    {
        if (_pending.Contains(host) || _failed.Contains(host) || FaviconProviders.RequestUri(_provider, host) is not { } uri)
        {
            return;
        }
        _ = _pending.Add(host);
        LoadCount++;
        var file = Path.Combine(folder, FaviconHost.FileName(host));
        _loads.Add(Task.Run(async () =>
        {
            var png = await CachedOrFetchedAsync(file, uri).ConfigureAwait(false);
            post(() =>
            {
                _ = _pending.Remove(host);
                if (png is null)
                {
                    _ = _failed.Add(host);
                    return;
                }
                _memory[host] = png;
                ImageReady?.Invoke();
            });
        }));
    }

    private async Task<byte[]?> CachedOrFetchedAsync(string file, Uri uri)
    {
        try
        {
            if (File.Exists(file))
            {
                return await File.ReadAllBytesAsync(file).ConfigureAwait(false);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return null;
        }
        if (await fetcher.FetchAsync(uri).ConfigureAwait(false) is not { Length: > 0 } fetched
            || await transcoder.ToPngAsync(fetched).ConfigureAwait(false) is not { Length: > 0 } png)
        {
            return null;
        }
        try
        {
            Directory.CreateDirectory(folder);
            var temp = file + ".tmp";
            await File.WriteAllBytesAsync(temp, png).ConfigureAwait(false);
            File.Move(temp, file, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // The icon still shows this session; it is fetched again next time.
        }
        return png;
    }
}
