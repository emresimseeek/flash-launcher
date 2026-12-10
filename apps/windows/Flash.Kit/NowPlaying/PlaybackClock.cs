using System.Globalization;

namespace Flash.Kit.NowPlaying;

/// <summary>
/// The position of the shown track between the player's own updates. Players publish a position only when
/// something changes (play, pause, seek, a new track), so the scrubber and the synced lyrics run on a local
/// clock anchored at the last published position, with no polling of the player.
/// </summary>
public sealed class PlaybackClock
{
    private TimeSpan _anchor;
    private DateTimeOffset _anchoredAt;
    private double _rate = 1;

    /// <summary>The track's length; zero when unknown, which hides the scrubber.</summary>
    public TimeSpan Duration { get; private set; }

    /// <summary>Whether the clock advances: a playing track with a length. Without one there is nothing to
    /// stop the position at, so it stays where the player put it.</summary>
    public bool IsRunning { get; private set; }

    /// <summary>Whether the session takes a new position.</summary>
    public bool CanSeek { get; private set; }

    /// <summary>Whether there is a length to show a scrubber against.</summary>
    public bool HasDuration => Duration > TimeSpan.Zero;

    /// <summary>Anchors the clock at a published timeline; null (no timeline) stops it at zero.</summary>
    public void Anchor(MediaTimeline? timeline, bool playing)
    {
        if (timeline is null)
        {
            _anchor = TimeSpan.Zero;
            _anchoredAt = default;
            _rate = 1;
            Duration = TimeSpan.Zero;
            IsRunning = false;
            CanSeek = false;
            return;
        }
        _anchor = timeline.Position;
        _anchoredAt = timeline.UpdatedAt;
        _rate = double.IsFinite(timeline.Rate) && timeline.Rate > 0 ? timeline.Rate : 1;
        Duration = timeline.Duration > TimeSpan.Zero ? timeline.Duration : TimeSpan.Zero;
        IsRunning = playing && HasDuration;
        CanSeek = timeline.CanSeek && HasDuration;
    }

    /// <summary>Moves the anchor to <paramref name="position"/> at <paramref name="now"/>: a seek shows at
    /// once, before the player publishes it.</summary>
    public void MoveTo(TimeSpan position, DateTimeOffset now)
    {
        _anchor = Clamp(position);
        _anchoredAt = now;
    }

    /// <summary>The position at <paramref name="now"/> at the player's rate, never before the start or past the end.</summary>
    public TimeSpan PositionAt(DateTimeOffset now)
    {
        var elapsed = IsRunning && _anchoredAt != default && now > _anchoredAt ? now - _anchoredAt : TimeSpan.Zero;
        return Clamp(_anchor + (elapsed * _rate));
    }

    /// <summary>The share of the track played at <paramref name="now"/>, 0 to 1; 0 without a length.</summary>
    public double FractionAt(DateTimeOffset now) =>
        HasDuration ? PositionAt(now).TotalSeconds / Duration.TotalSeconds : 0;

    /// <summary>The position a scrubber share <paramref name="fraction"/> stands for.</summary>
    public TimeSpan PositionOf(double fraction) =>
        HasDuration ? TimeSpan.FromSeconds(Math.Clamp(fraction, 0, 1) * Duration.TotalSeconds) : TimeSpan.Zero;

    /// <summary>A time as m:ss, whole seconds rounded down; hours stay in the minutes (75:02).</summary>
    public static string Format(TimeSpan time)
    {
        var seconds = Math.Max(0, (long)Math.Floor(time.TotalSeconds));
        return string.Create(CultureInfo.InvariantCulture, $"{seconds / 60}:{seconds % 60:00}");
    }

    private TimeSpan Clamp(TimeSpan position)
    {
        if (position < TimeSpan.Zero)
        {
            return TimeSpan.Zero;
        }
        return HasDuration && position > Duration ? Duration : position;
    }
}
