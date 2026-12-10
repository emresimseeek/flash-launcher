namespace Flash.Kit.NowPlaying;

/// <summary>A media session's playback state, in the system's own order and values.</summary>
public enum MediaPlaybackState
{
    /// <summary>The media is closed.</summary>
    Closed = 0,
    /// <summary>The media is opened.</summary>
    Opened = 1,
    /// <summary>The media is changing (between items).</summary>
    Changing = 2,
    /// <summary>The media is stopped.</summary>
    Stopped = 3,
    /// <summary>The media is playing.</summary>
    Playing = 4,
    /// <summary>The media is paused.</summary>
    Paused = 5,
}

/// <summary>One media session another app publishes, read at one moment. Titles, artists, albums and
/// app ids are user data: they are never logged.</summary>
/// <param name="AppId">The source app's AUMID.</param>
/// <param name="Ordinal">Position among the sessions sharing <paramref name="AppId"/>, in the system's order.</param>
/// <param name="Title">Track title; may be empty.</param>
/// <param name="Artist">Artist; may be empty.</param>
/// <param name="Album">Album title; may be empty.</param>
/// <param name="State">Playback state.</param>
/// <param name="CanPlay">The session accepts play.</param>
/// <param name="CanPause">The session accepts pause.</param>
/// <param name="CanNext">The session accepts next.</param>
/// <param name="CanPrevious">The session accepts previous.</param>
/// <param name="IsCurrent">The system's current session: the one the user most likely wants to control.</param>
/// <param name="Timeline">Where the track stands, or null when the player publishes no timeline.</param>
/// <param name="PropertiesStamp">Moves on each metadata change the session reports while watched, so a new
/// cover under the same title and album still reads as a change.</param>
public sealed record MediaSessionInfo(
    string AppId,
    int Ordinal,
    string Title,
    string Artist,
    string Album,
    MediaPlaybackState State,
    bool CanPlay = true,
    bool CanPause = true,
    bool CanNext = true,
    bool CanPrevious = true,
    bool IsCurrent = false,
    MediaTimeline? Timeline = null,
    long PropertiesStamp = 0)
{
    /// <summary>Which session this is, for a command sent later.</summary>
    public MediaTarget Target => new(AppId, Ordinal);
}

/// <summary>
/// A track's timeline as the player last published it. The position is a snapshot taken at
/// <paramref name="UpdatedAt"/>, so a playing track's position now is later than it by the time since.
/// </summary>
/// <param name="Position">The position at <paramref name="UpdatedAt"/>, from the track's start.</param>
/// <param name="Duration">The track's length; zero when the player does not say.</param>
/// <param name="UpdatedAt">When the player published the position (UTC).</param>
/// <param name="CanSeek">The session accepts a new position.</param>
/// <param name="Rate">How fast the position moves while playing: 1 at normal speed.</param>
public sealed record MediaTimeline(TimeSpan Position, TimeSpan Duration, DateTimeOffset UpdatedAt, bool CanSeek, double Rate = 1)
{
    // A player that never set its timeline reports the zero file time (1601) or year 1; nothing real is older.
    private const int OldestYear = 2000;

    /// <summary>
    /// The timeline a player published, or null when it holds nothing: no end with no position (a player
    /// that never fills its timeline) or an update time that was never set, which would run the clock
    /// centuries ahead. A rate that is missing, zero or negative reads as normal speed.
    /// </summary>
    public static MediaTimeline? From(PublishedTimeline published)
    {
        ArgumentNullException.ThrowIfNull(published);
        var position = published.Position - published.Start;
        var length = published.End - published.Start;
        if ((length <= TimeSpan.Zero && position <= TimeSpan.Zero) || published.UpdatedAt.Year < OldestYear)
        {
            return null;
        }
        var rate = published.Rate is { } r && double.IsFinite(r) && r > 0 ? r : 1;
        return new MediaTimeline(
            position > TimeSpan.Zero ? position : TimeSpan.Zero,
            length > TimeSpan.Zero ? length : TimeSpan.Zero,
            published.UpdatedAt,
            published.CanSeek,
            rate);
    }
}

/// <summary>A timeline as the system hands it over: positions on the item's own scale, from its start time.</summary>
/// <param name="Start">The item's start time.</param>
/// <param name="End">The item's end time.</param>
/// <param name="Position">The position at <paramref name="UpdatedAt"/>.</param>
/// <param name="UpdatedAt">When the player published the position.</param>
/// <param name="CanSeek">The session accepts a new position.</param>
/// <param name="Rate">The playback rate, when the player publishes one.</param>
public sealed record PublishedTimeline(TimeSpan Start, TimeSpan End, TimeSpan Position, DateTimeOffset UpdatedAt, bool CanSeek, double? Rate);

/// <summary>One session's timeline from a timeline-only read.</summary>
/// <param name="Target">The session.</param>
/// <param name="Timeline">Its timeline, or null when it publishes none.</param>
public sealed record MediaTimelineRead(MediaTarget Target, MediaTimeline? Timeline);

/// <summary>A session by identity: its app and its position among that app's sessions.</summary>
public readonly record struct MediaTarget(string AppId, int Ordinal);

/// <summary>A transport command for one session.</summary>
public enum MediaCommand
{
    /// <summary>Play when paused, pause when playing.</summary>
    Toggle,
    /// <summary>Start playback.</summary>
    Play,
    /// <summary>Pause playback.</summary>
    Pause,
    /// <summary>Skip to the next item.</summary>
    Next,
    /// <summary>Skip to the previous item.</summary>
    Previous,
}

/// <summary>What became of a command.</summary>
public enum MediaSendOutcome
{
    /// <summary>The session accepted it.</summary>
    Sent,
    /// <summary>The session exists but refused it.</summary>
    Refused,
    /// <summary>No such session any more (or the system's session list could not be read).</summary>
    Gone,
}

/// <summary>One read of every session: the sessions, or the HRESULT that stopped the read.</summary>
public sealed record MediaRead(IReadOnlyList<MediaSessionInfo> Sessions, int HResult = 0)
{
    /// <summary>A read that found nothing.</summary>
    public static MediaRead Empty { get; } = new([]);

    /// <summary>Whether the read failed.</summary>
    public bool Failed => HResult != 0;
}

/// <summary>
/// The system's media sessions. Every method runs its work off the UI thread and completes there or
/// anywhere; callers hop back to the UI thread themselves.
/// </summary>
public interface IMediaSessions
{
    /// <summary>Reads every session with its metadata and controls.</summary>
    Task<MediaRead> ReadAsync();

    /// <summary>Sends <paramref name="command"/> to the session <paramref name="target"/> names.</summary>
    Task<MediaSendOutcome> SendAsync(MediaTarget target, MediaCommand command);

    /// <summary>Sends <paramref name="command"/> to the system's current session.</summary>
    Task<MediaSendOutcome> SendToCurrentAsync(MediaCommand command);

    /// <summary>Moves the session <paramref name="target"/> names to <paramref name="position"/>.</summary>
    Task<MediaSendOutcome> SeekAsync(MediaTarget target, TimeSpan position);

    /// <summary>The encoded cover image the session <paramref name="target"/> names publishes, or null
    /// when it has none or it could not be read.</summary>
    Task<byte[]?> ReadArtAsync(MediaTarget target);

    /// <summary>Reads every session's timeline and nothing else: cheap enough for players that publish their
    /// position many times a minute.</summary>
    Task<IReadOnlyList<MediaTimelineRead>> ReadTimelinesAsync();

    /// <summary>Raised on any thread when sessions come or go or one's track or state changes, while watched.</summary>
    event Action? Changed;

    /// <summary>Raised on any thread when a session's position moved, at most once per settle window, while
    /// watched.</summary>
    event Action? TimelineChanged;

    /// <summary>Starts or stops raising <see cref="Changed"/>.</summary>
    void Watch(bool on);
}
