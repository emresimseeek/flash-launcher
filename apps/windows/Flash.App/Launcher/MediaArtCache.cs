using Flash.Design;
using Flash.Kit.NowPlaying;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

/// <summary>A decoded cover and its blurred backdrop; either is null when the bytes were no image.</summary>
internal sealed record MediaArtImages(ImageSource? Art, ImageSource? Backdrop);

/// <summary>
/// The covers the Media Controller and the tray player show, decoded once and shared under the art key
/// (UI thread). A new key reads the cover again; the same bytes under it keep the decoded images, other
/// bytes are decoded anew. A cover the player has not published yet is not kept, so it is asked again.
/// </summary>
internal sealed class MediaArtCache
{
    // The surface and the flyout show at most two tracks; one more spares a decode when one switches back.
    private const int Capacity = 3;

    private readonly List<Entry> _entries = [];
    private readonly Dictionary<string, (Task<MediaArtImages?> Load, int PixelSide)> _loading = new(StringComparer.Ordinal);

    /// <summary>
    /// The images for <paramref name="key"/>, decoded with the cover's shorter side at least
    /// <paramref name="pixelSide"/> physical pixels; null when <paramref name="read"/> found no cover.
    /// </summary>
    public Task<MediaArtImages?> GetAsync(string key, Func<Task<byte[]?>> read, int pixelSide)
    {
        if (_entries.Find(e => e.Key == key && e.PixelSide >= pixelSide) is { } kept)
        {
            return Task.FromResult<MediaArtImages?>(kept.Images);
        }
        // The surface and the flyout asking for the same cover at once share one read and one decode,
        // unless the one running decodes it smaller than this request needs.
        if (_loading.TryGetValue(key, out var running) && running.PixelSide >= pixelSide)
        {
            return running.Load;
        }
        var load = LoadAsync(key, read, pixelSide);
        // A load that finished at once has already left the running set.
        if (!load.IsCompleted)
        {
            _loading[key] = (load, pixelSide);
        }
        return load;
    }

    private async Task<MediaArtImages?> LoadAsync(string key, Func<Task<byte[]?>> read, int pixelSide)
    {
        try
        {
            var encoded = await read();
            if (encoded is null)
            {
                return null;
            }
            var hash = NowPlayingTracks.ArtHash(encoded);
            if (_entries.Find(e => e.Hash == hash && e.PixelSide >= pixelSide) is { } same)
            {
                Keep(same with { Key = key });
                return same.Images;
            }
            var art = await MediaArt.ImageAsync(encoded, pixelSide);
            using var blurred = await Task.Run(() => MediaArt.BackdropAsync(encoded, (uint)FlashTokens.Media.BackdropThumbSize, (int)FlashTokens.Media.BackdropBlurRadius));
            var backdrop = blurred is null ? null : await MediaArt.SourceAsync(blurred);
            var images = new MediaArtImages(art, backdrop);
            Keep(new Entry(key, hash, pixelSide, images));
            return images;
        }
        finally
        {
            // A wider load that replaced this one in the running set stays there.
            if (_loading.TryGetValue(key, out var running) && running.PixelSide == pixelSide)
            {
                _ = _loading.Remove(key);
            }
        }
    }

    private void Keep(Entry entry)
    {
        _ = _entries.RemoveAll(e => e.Key == entry.Key);
        _entries.Add(entry);
        if (_entries.Count > Capacity)
        {
            _entries.RemoveAt(0);
        }
    }

    private sealed record Entry(string Key, string Hash, int PixelSide, MediaArtImages Images);
}
