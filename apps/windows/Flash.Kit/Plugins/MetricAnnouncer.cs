using Flash.Kit.Apps;

namespace Flash.Kit.Plugins;

/// <summary>
/// Paces the screen-reader announcements of live dashboard values (UI thread). A plugin may refresh many
/// times a second; reading each value would talk over itself, so at most one announcement goes out per
/// <see cref="IntervalMs"/> and changes inside the window are folded into the latest one, read when it ends.
/// </summary>
/// <param name="timers">UI-thread one-shot timers.</param>
/// <param name="nowMs">A monotonic clock in milliseconds.</param>
public sealed class MetricAnnouncer(IUiTimers timers, Func<long> nowMs)
{
    /// <summary>The shortest gap between two announcements: one second, so a reader finishes a short value.</summary>
    public const long IntervalMs = 1000;

    private long? _lastAt;
    private string _last = "";
    private string? _waiting;
    private IDisposable? _timer;

    /// <summary>Raised with the text to read now.</summary>
    public event Action<string>? Announce;

    /// <summary>A value changed to <paramref name="text"/>: read it now, or with the window's latest when it ends.</summary>
    public void Offer(string text)
    {
        if (_timer is null && string.Equals(text, _last, StringComparison.Ordinal))
        {
            return;
        }
        var now = nowMs();
        if (_timer is null && (_lastAt is not { } at || now - at >= IntervalMs))
        {
            Say(text, now);
            return;
        }
        _waiting = text;
        _timer ??= timers.Once(TimeSpan.FromMilliseconds(IntervalMs - (now - _lastAt!.Value)), Flush);
    }

    /// <summary>Forgets what was read and drops a pending announcement (the dashboard was left or replaced).</summary>
    public void Reset()
    {
        _timer?.Dispose();
        _timer = null;
        _waiting = null;
        _last = "";
        _lastAt = null;
    }

    private void Flush()
    {
        _timer = null;
        if (_waiting is { } text && !string.Equals(text, _last, StringComparison.Ordinal))
        {
            Say(text, nowMs());
        }
        _waiting = null;
    }

    private void Say(string text, long now)
    {
        _last = text;
        _lastAt = now;
        Announce?.Invoke(text);
    }
}
