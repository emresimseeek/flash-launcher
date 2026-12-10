namespace Flash.Kit.Plugins;

/// <summary>
/// When the one dashboard timer fires next. It runs only while a countdown on screen still counts, and it
/// fires when the soonest of them next changes its whole seconds, so no second is skipped or shown late.
/// </summary>
public static class CountdownClock
{
    /// <summary>
    /// The milliseconds until a countdown among <paramref name="shown"/> next changes its text, or null when
    /// none of them still runs and the timer should stop.
    /// </summary>
    public static long? NextDelayMs(IEnumerable<PluginCountdown> shown, long nowEpochMs)
    {
        long? next = null;
        foreach (var countdown in shown)
        {
            var remaining = countdown.RemainingMs(nowEpochMs);
            if (remaining == 0)
            {
                continue;
            }
            var delay = NextChangeMs(remaining);
            next = next is { } soonest ? Math.Min(soonest, delay) : delay;
        }
        return next;
    }

    /// <summary>
    /// The milliseconds until <paramref name="remainingMs"/> drops to the next whole second. The text rounds
    /// up, so it changes as the time left reaches a multiple of a second: 4001 ms waits 1, 4000 ms waits 1000.
    /// </summary>
    public static long NextChangeMs(long remainingMs) => remainingMs <= 0 ? 0 : ((remainingMs - 1) % 1000) + 1;
}

/// <summary>What an image preview does when its card is bound to a source.</summary>
public enum PreviewSourceKind
{
    /// <summary>No source: the preview is empty.</summary>
    None,

    /// <summary>Inline SVG markup, decoded from memory.</summary>
    Markup,

    /// <summary>An image reference the core resolves to a file.</summary>
    Reference,
}

/// <summary>One bind of a preview: the source, and whether it must be loaded again.</summary>
/// <param name="Kind">The kind of source bound.</param>
/// <param name="Source">The trimmed source.</param>
/// <param name="Reload">Whether the source changed since the last bind, so the shown image is stale.</param>
/// <param name="Generation">The load this bind owns; a decode that ends under another generation is dropped.</param>
public readonly record struct PreviewBind(PreviewSourceKind Kind, string Source, bool Reload, int Generation);

/// <summary>
/// The source an image preview card shows across rebinds. A live update or a theme change binds the card
/// again with the same source; it keeps the decoded image instead of blanking and decoding it again.
/// </summary>
public sealed class PreviewSource
{
    /// <summary>The kind of source shown.</summary>
    public PreviewSourceKind Kind { get; private set; }

    /// <summary>The trimmed source shown, empty when none is.</summary>
    public string Source { get; private set; } = "";

    /// <summary>The current load; it changes whenever the source does or the card is unbound.</summary>
    public int Generation { get; private set; }

    /// <summary>Binds <paramref name="src"/>; <see cref="PreviewBind.Reload"/> only when it differs from the one shown.</summary>
    public PreviewBind Bind(string src)
    {
        var trimmed = src.Trim();
        var kind = trimmed.Length == 0 ? PreviewSourceKind.None
            : trimmed.StartsWith("<svg", StringComparison.OrdinalIgnoreCase) ? PreviewSourceKind.Markup
            : PreviewSourceKind.Reference;
        if (kind == Kind && string.Equals(trimmed, Source, StringComparison.Ordinal))
        {
            return new PreviewBind(kind, trimmed, Reload: false, Generation);
        }
        Kind = kind;
        Source = trimmed;
        Generation++;
        return new PreviewBind(kind, trimmed, Reload: true, Generation);
    }

    /// <summary>The card left its row: the next bind loads again, and a decode still running is dropped.</summary>
    public void Unbind()
    {
        Kind = PreviewSourceKind.None;
        Source = "";
        Generation++;
    }

    /// <summary>Whether a load started under <paramref name="generation"/> is still the one to show.</summary>
    public bool IsCurrent(int generation) => generation == Generation;
}
