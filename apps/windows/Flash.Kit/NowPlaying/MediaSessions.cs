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
    bool IsCurrent = false)
{
    /// <summary>Which session this is, for a command sent later.</summary>
    public MediaTarget Target => new(AppId, Ordinal);
}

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

    /// <summary>Raised on any thread when sessions come or go or one's track or state changes, while watched.</summary>
    event Action? Changed;

    /// <summary>Starts or stops raising <see cref="Changed"/>.</summary>
    void Watch(bool on);
}
