using System.Net;
using System.Net.Http.Headers;

namespace Flash.Kit.Update;

/// <summary>One answer of the release feed.</summary>
/// <param name="Status">The HTTP status.</param>
/// <param name="ETag">The ETag, when the server sent one.</param>
/// <param name="Body">The body.</param>
public sealed record UpdateHttpResponse(int Status, string? ETag, byte[] Body);

/// <summary>The network side of the updater (faked in the tests).</summary>
public interface IUpdateTransport
{
    /// <summary>GETs <paramref name="url"/> with <c>If-None-Match: etag</c> when one is given.</summary>
    Task<UpdateHttpResponse> GetAsync(Uri url, string? etag, CancellationToken cancel);

    /// <summary>Downloads <paramref name="url"/> to <paramref name="path"/>, reporting the fraction done when the size is known.</summary>
    Task DownloadAsync(Uri url, string path, IProgress<double>? progress, CancellationToken cancel);
}

/// <summary>Thrown when a request or one of its redirects leaves <see cref="UpdateUrlGuard"/>'s list.</summary>
public sealed class UpdateUrlRefusedException(Uri url) : Exception("update address refused")
{
    /// <summary>The address refused.</summary>
    public Uri Url { get; } = url;
}

/// <summary>
/// The live transport: no cookies, no proxy credentials, automatic redirects off. A GitHub asset download
/// answers 302 to a CDN host, so redirects are followed here, a few hops at most, and every hop must pass
/// <see cref="UpdateUrlGuard"/>; a hop to any other host stops the request before anything is fetched from it.
/// </summary>
public sealed class HttpUpdateTransport : IUpdateTransport, IDisposable
{
    /// <summary>The most redirects one request follows.</summary>
    public const int MaxRedirects = 5;

    private readonly HttpClient _http;
    private readonly string _userAgent;

    /// <summary>A transport over <paramref name="handler"/> (a SocketsHttpHandler by default).</summary>
    public HttpUpdateTransport(string userAgent, HttpMessageHandler? handler = null)
    {
        _userAgent = userAgent;
        _http = new HttpClient(handler ?? new SocketsHttpHandler
        {
            AllowAutoRedirect = false,
            UseCookies = false,
            AutomaticDecompression = DecompressionMethods.All,
            ConnectTimeout = TimeSpan.FromSeconds(15),
        })
        {
            Timeout = TimeSpan.FromMinutes(5),
        };
    }

    /// <inheritdoc />
    public async Task<UpdateHttpResponse> GetAsync(Uri url, string? etag, CancellationToken cancel)
    {
        using var response = await SendAsync(url, etag, json: true, cancel).ConfigureAwait(false);
        var body = await response.Content.ReadAsByteArrayAsync(cancel).ConfigureAwait(false);
        var tag = response.Headers.ETag?.ToString();
        return new UpdateHttpResponse((int)response.StatusCode, tag, body);
    }

    /// <inheritdoc />
    public async Task DownloadAsync(Uri url, string path, IProgress<double>? progress, CancellationToken cancel)
    {
        using var response = await SendAsync(url, null, json: false, cancel).ConfigureAwait(false);
        if (!response.IsSuccessStatusCode)
        {
            throw new HttpRequestException($"download status {(int)response.StatusCode}", null, response.StatusCode);
        }
        var total = response.Content.Headers.ContentLength;
        await using var source = await response.Content.ReadAsStreamAsync(cancel).ConfigureAwait(false);
        await using var target = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None, 81920, useAsync: true);
        var buffer = new byte[81920];
        long written = 0;
        var lastPercent = -1;
        int read;
        while ((read = await source.ReadAsync(buffer, cancel).ConfigureAwait(false)) > 0)
        {
            await target.WriteAsync(buffer.AsMemory(0, read), cancel).ConfigureAwait(false);
            written += read;
            if (total is > 0 && progress is not null)
            {
                // One report per whole percent: one per buffer would redraw the page thousands of times.
                var percent = (int)(written * 100 / total.Value);
                if (percent != lastPercent)
                {
                    lastPercent = percent;
                    progress.Report(Math.Min(1.0, (double)written / total.Value));
                }
            }
        }
        if (written == 0 || (total is > 0 && written != total.Value))
        {
            throw new IOException("download incomplete");
        }
    }

    /// <inheritdoc />
    public void Dispose() => _http.Dispose();

    private async Task<HttpResponseMessage> SendAsync(Uri url, string? etag, bool json, CancellationToken cancel)
    {
        var current = url;
        for (var hop = 0; ; hop++)
        {
            if (!UpdateUrlGuard.IsAllowed(current))
            {
                throw new UpdateUrlRefusedException(current);
            }
            using var request = new HttpRequestMessage(HttpMethod.Get, current);
            request.Headers.UserAgent.ParseAdd(_userAgent);
            request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue(json ? "application/vnd.github+json" : "application/octet-stream"));
            // The ETag only belongs to the feed itself, never to a redirect target.
            if (hop == 0 && etag is { Length: > 0 } && EntityTagHeaderValue.TryParse(etag, out var tag))
            {
                request.Headers.IfNoneMatch.Add(tag);
            }
            var response = await _http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, cancel).ConfigureAwait(false);
            if (!IsRedirect(response.StatusCode))
            {
                return response;
            }
            var location = response.Headers.Location;
            response.Dispose();
            if (location is null || hop >= MaxRedirects)
            {
                throw new HttpRequestException("redirect without a usable location");
            }
            current = location.IsAbsoluteUri ? location : new Uri(current, location);
        }
    }

    private static bool IsRedirect(HttpStatusCode status) => status is HttpStatusCode.MovedPermanently or HttpStatusCode.Found
        or HttpStatusCode.SeeOther or HttpStatusCode.TemporaryRedirect or HttpStatusCode.PermanentRedirect;
}
