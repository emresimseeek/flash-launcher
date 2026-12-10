using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.NowPlaying;

/// <summary>How the status dot reads.</summary>
public enum MediaTone
{
    /// <summary>No track.</summary>
    Idle,
    /// <summary>The shown track plays.</summary>
    Playing,
    /// <summary>The shown track is paused.</summary>
    Paused,
}

/// <summary>The player half of the Media Controller as it should look now.</summary>
/// <param name="Tone">The status dot.</param>
/// <param name="Eyebrow">The small caps line over the stage: the player and its state.</param>
/// <param name="Title">The track title, or the idle headline.</param>
/// <param name="Subtitle">Artist and album, or the idle hint.</param>
/// <param name="Players">The players' names when more than one has a track, else empty.</param>
/// <param name="SelectedPlayer">Which of <paramref name="Players"/> is shown.</param>
/// <param name="HasTrack">Whether a track is shown (the transport and the art follow it).</param>
/// <param name="IsPlaying">Whether the shown track plays (the play button shows pause).</param>
/// <param name="CanPrevious">The player takes previous.</param>
/// <param name="CanNext">The player takes next.</param>
public sealed record MediaStage(
    MediaTone Tone,
    string Eyebrow,
    string Title,
    string Subtitle,
    IReadOnlyList<string> Players,
    int SelectedPlayer,
    bool HasTrack,
    bool IsPlaying,
    bool CanPrevious,
    bool CanNext);

/// <summary>The lyrics half as it should look now: timed lines, or one message under a badge.</summary>
public sealed record LyricsPane(string Badge, string Message, IReadOnlyList<LyricLine> Lines)
{
    /// <summary>Whether the lines follow the track (and a click on one seeks).</summary>
    public bool IsSynced => Lines.Count > 0;
}

/// <summary>What a key does on the Media Controller.</summary>
public enum MediaKeyIntent
{
    /// <summary>Not the controller's key.</summary>
    None,
    /// <summary>Play or pause the shown track.</summary>
    TogglePlay,
    /// <summary>The previous track.</summary>
    Previous,
    /// <summary>The next track.</summary>
    Next,
    /// <summary>Show the next player's track.</summary>
    NextPlayer,
    /// <summary>Show the previous player's track.</summary>
    PreviousPlayer,
    /// <summary>Show or hide the lyrics pane.</summary>
    ToggleLyrics,
    /// <summary>Read the players again.</summary>
    Refresh,
    /// <summary>Mute or unmute the output device.</summary>
    ToggleMute,
    /// <summary>Bring the shown track's player forward.</summary>
    ShowInPlayer,
    /// <summary>Show or hide the notification-area player.</summary>
    ToggleTrayPlayer,
}

/// <summary>The keys the Media Controller reads, by name, so the mapping is tested without a keyboard.</summary>
public enum MediaKeyName
{
    /// <summary>Any other key.</summary>
    Other,
    /// <summary>Enter.</summary>
    Enter,
    /// <summary>Left arrow.</summary>
    Left,
    /// <summary>Right arrow.</summary>
    Right,
    /// <summary>Up arrow.</summary>
    Up,
    /// <summary>Down arrow.</summary>
    Down,
    /// <summary>Tab.</summary>
    Tab,
    /// <summary>The L key.</summary>
    L,
    /// <summary>The R key.</summary>
    R,
    /// <summary>The M key.</summary>
    M,
    /// <summary>The O key.</summary>
    O,
    /// <summary>The B key.</summary>
    B,
}

/// <summary>How the controller's player and the panel's selected row become one selection again.</summary>
/// <param name="Row">The row the panel selects, or -1 to leave it.</param>
/// <param name="Token">The player the controller shows, or null to leave it.</param>
public readonly record struct MediaSelectionStep(int Row, string? Token)
{
    /// <summary>Nothing to do: both already name the same player, or there is none.</summary>
    public static MediaSelectionStep InStep => new(-1, null);
}

/// <summary>
/// The Media Controller surface's state (UI thread): which player's track is shown, the stage and lyrics
/// texts, the playback clock, and the lyrics lookup for the shown track. The app draws what it says and
/// sends the commands; no WinUI type reaches here.
/// </summary>
public sealed class MediaControllerModel
{
    /// <summary>The eyebrow while the first read runs.</summary>
    public const string ReadingEyebrow = "READING";

    /// <summary>The eyebrow with no track.</summary>
    public const string IdleEyebrow = "IDLE";

    /// <summary>The headline while the first read runs.</summary>
    public const string ReadingTitle = "Checking players…";

    /// <summary>The headline with no track.</summary>
    public const string IdleTitle = "Nothing Playing";

    /// <summary>The hint under the idle headline.</summary>
    public const string IdleHint = "Play something in any app that shows media controls";

    /// <summary>The lyrics pane with no track.</summary>
    public const string IdleLyricsMessage = "Start a track in any player to see its cover, synced lyrics and playback controls.";

    /// <summary>The title a track without one gets.</summary>
    public const string UnknownTitle = "Unknown Track";

    /// <summary>The lyrics message while a lookup runs.</summary>
    public const string LoadingMessage = "Fetching lyrics…";

    /// <summary>The lyrics message for a track without vocals.</summary>
    public const string InstrumentalMessage = "Instrumental track — no vocals.";

    /// <summary>The lyrics message when the service could not be asked.</summary>
    public const string FailedMessage = "Lyrics could not be loaded.\n\nRefresh to try again.";

    private const string Dash = "—";
    private const string Separator = " · ";

    private readonly ILyricsSource _lyrics;
    private readonly MediaPreferences _preferences;
    private readonly Func<Action, bool> _post;
    private IReadOnlyList<NowPlayingEntry> _entries = [];
    private bool _reading = true;
    private string? _status;
    private string? _lyricsKey;
    private bool _lyricsOn;
    private bool _lyricsFailed;
    private CancellationTokenSource? _lookup;

    /// <summary>Creates the model.</summary>
    /// <param name="lyrics">Where lyrics come from.</param>
    /// <param name="preferences">The lyrics switch.</param>
    /// <param name="post">Runs work on the UI thread; false once the app is quitting.</param>
    public MediaControllerModel(ILyricsSource lyrics, MediaPreferences preferences, Func<Action, bool> post)
    {
        ArgumentNullException.ThrowIfNull(lyrics);
        ArgumentNullException.ThrowIfNull(preferences);
        ArgumentNullException.ThrowIfNull(post);
        _lyrics = lyrics;
        _preferences = preferences;
        _post = post;
        _lyricsOn = preferences.ShowsLyrics;
        preferences.Changed += PreferencesChanged;
        Lyrics = Placeholder("", ReadingTitle);
    }

    /// <summary>Raised after the stage, the clock or the lyrics changed.</summary>
    public event Action? Changed;

    /// <summary>The shown player's position among the tracks.</summary>
    public int SelectedIndex { get; private set; }

    /// <summary>The shown track, or null.</summary>
    public NowPlayingEntry? Selected => SelectedIndex < _entries.Count ? _entries[SelectedIndex] : null;

    /// <summary>The shown track's clock.</summary>
    public PlaybackClock Clock { get; } = new();

    /// <summary>The lyrics pane's content.</summary>
    public LyricsPane Lyrics { get; private set; }

    /// <summary>Whether the lyrics pane shows.</summary>
    public bool ShowsLyrics => _preferences.ShowsLyrics;

    /// <summary>A key that changes only when the shown cover may.</summary>
    public string ArtKey => NowPlayingTracks.ArtKey(Selected);

    /// <summary>Whether the launch pills show: no track, and the players were read.</summary>
    public bool ShowsLaunchers => Selected is null && !_reading;

    /// <summary>The stage now.</summary>
    public MediaStage Stage => Selected is { } track ? TrackStage(track) : IdleStage();

    /// <summary>
    /// A new read of the players: the shown player stays shown while it still has a track, the clock
    /// re-anchors, and a new track starts its lyrics lookup.
    /// </summary>
    public void Update(IReadOnlyList<NowPlayingEntry> entries, bool reading, string? status)
    {
        ArgumentNullException.ThrowIfNull(entries);
        var shownToken = Selected?.Record.Token;
        _entries = entries;
        _reading = reading;
        _status = status;
        var kept = -1;
        for (var i = 0; i < entries.Count && shownToken is not null; i++)
        {
            if (entries[i].Record.Token == shownToken)
            {
                kept = i;
                break;
            }
        }
        SelectedIndex = Math.Max(kept, 0);
        Shown();
    }

    /// <summary>Shows the next player's track, wrapping; false with one player or none.</summary>
    public bool SelectNextPlayer() => _entries.Count > 1 && Select((SelectedIndex + 1) % _entries.Count);

    /// <summary>Shows the previous player's track, wrapping; false with one player or none.</summary>
    public bool SelectPreviousPlayer() => _entries.Count > 1 && Select((SelectedIndex + _entries.Count - 1) % _entries.Count);

    /// <summary>Shows the player <paramref name="token"/> stands for; false when it has no track or is shown.</summary>
    public bool SelectToken(string token)
    {
        for (var i = 0; i < _entries.Count; i++)
        {
            if (_entries[i].Record.Token == token)
            {
                return Select(i);
            }
        }
        return false;
    }

    /// <summary>
    /// What makes the shown player and the panel's selected row one selection, so Enter, the actions panel,
    /// the footer and the row shortcuts all act on the player the controller shows. The row follows the
    /// player; when typed text filtered the player's row out, the player follows the row instead.
    /// </summary>
    /// <param name="shownToken">The shown player's token, or null.</param>
    /// <param name="selectedRow">The panel's selected row.</param>
    /// <param name="rowCount">The rows the panel holds.</param>
    /// <param name="itemKeyAt">A row's item key.</param>
    public static MediaSelectionStep Reconcile(string? shownToken, int selectedRow, int rowCount, Func<int, string> itemKeyAt)
    {
        ArgumentNullException.ThrowIfNull(itemKeyAt);
        if (rowCount <= 0)
        {
            return MediaSelectionStep.InStep;
        }
        var row = shownToken is null ? -1 : NowPlayingTracks.RowOf(shownToken, rowCount, itemKeyAt);
        if (row >= 0)
        {
            return row == selectedRow ? MediaSelectionStep.InStep : new MediaSelectionStep(row, null);
        }
        var selected = selectedRow >= 0 && selectedRow < rowCount ? NowPlayingTracks.TokenFromItemKey(itemKeyAt(selectedRow)) : null;
        return selected is not null && selected != shownToken ? new MediaSelectionStep(-1, selected) : MediaSelectionStep.InStep;
    }

    /// <summary>Shows player <paramref name="index"/>; false when there is no such player or it is shown.</summary>
    public bool Select(int index)
    {
        if (index < 0 || index >= _entries.Count || index == SelectedIndex)
        {
            return false;
        }
        SelectedIndex = index;
        Shown();
        return true;
    }

    /// <summary>Turns the lyrics pane on or off (and remembers it).</summary>
    public void ToggleLyrics() => _preferences.ShowsLyrics = !_preferences.ShowsLyrics;

    // The switch moves here or in Settings; only a change of the lyrics switch touches the pane, and a pane
    // turned on looks the lyrics up.
    private void PreferencesChanged()
    {
        if (_preferences.ShowsLyrics == _lyricsOn)
        {
            return;
        }
        _lyricsOn = _preferences.ShowsLyrics;
        _lyricsKey = null;
        StartLyrics();
        Changed?.Invoke();
    }

    /// <summary>Looks the shown track's lyrics up again when the last lookup failed (a refresh); a found or
    /// missing answer stands.</summary>
    public void RetryLyrics()
    {
        if (!_lyricsFailed)
        {
            return;
        }
        _lyricsKey = null;
        StartLyrics();
        Changed?.Invoke();
    }

    /// <summary>A seek the user asked for: the clock jumps at once, before the player confirms it.</summary>
    public TimeSpan SeekTo(double fraction, DateTimeOffset now)
    {
        var position = Clock.PositionOf(fraction);
        Clock.MoveTo(position, now);
        return position;
    }

    /// <summary>A click on a synced line: the clock jumps to it. Null, and nothing moves, for a player that
    /// takes no new position.</summary>
    public TimeSpan? SeekToLine(int index, DateTimeOffset now)
    {
        if (!Clock.CanSeek || index < 0 || index >= Lyrics.Lines.Count)
        {
            return null;
        }
        var position = Lyrics.Lines[index].Time;
        Clock.MoveTo(position, now);
        return position;
    }

    /// <summary>The synced line the track stands on at <paramref name="now"/>, or -1.</summary>
    public int ActiveLine(DateTimeOffset now) => SyncedLyrics.ActiveIndex(Lyrics.Lines, Clock.PositionAt(now));

    /// <summary>What a key does while the controller shows: Up and Down step through the players always,
    /// Enter, Left, Right and Tab only with an empty field (else they edit the text), Ctrl+L, Ctrl+R,
    /// Ctrl+M, Ctrl+O and Ctrl+B always.</summary>
    public static MediaKeyIntent IntentOf(MediaKeyName key, bool control, bool fieldEmpty) => (key, control) switch
    {
        (MediaKeyName.Up, _) => MediaKeyIntent.PreviousPlayer,
        (MediaKeyName.Down, _) => MediaKeyIntent.NextPlayer,
        (MediaKeyName.L, true) => MediaKeyIntent.ToggleLyrics,
        (MediaKeyName.R, true) => MediaKeyIntent.Refresh,
        (MediaKeyName.M, true) => MediaKeyIntent.ToggleMute,
        (MediaKeyName.O, true) => MediaKeyIntent.ShowInPlayer,
        (MediaKeyName.B, true) => MediaKeyIntent.ToggleTrayPlayer,
        (_, true) => MediaKeyIntent.None,
        _ when !fieldEmpty => MediaKeyIntent.None,
        (MediaKeyName.Enter, _) => MediaKeyIntent.TogglePlay,
        (MediaKeyName.Left, _) => MediaKeyIntent.Previous,
        (MediaKeyName.Right, _) => MediaKeyIntent.Next,
        (MediaKeyName.Tab, _) => MediaKeyIntent.NextPlayer,
        _ => MediaKeyIntent.None,
    };

    /// <summary>
    /// Whether the controller keeps <paramref name="key"/> even when its intent does nothing: Up and Down
    /// would otherwise move the hidden rows to another player than the one shown.
    /// </summary>
    public static bool Holds(MediaKeyName key) => key is MediaKeyName.Up or MediaKeyName.Down;

    /// <summary>The lyrics pane's message when nothing was found: what is known about the track instead.</summary>
    public static string UnavailableMessage(NowPlayingEntry track, TimeSpan duration)
    {
        ArgumentNullException.ThrowIfNull(track);
        var r = track.Record;
        return string.Join('\n',
            "No lyrics found for this track.",
            "",
            $"Artist: {(r.Artist.Length > 0 ? r.Artist : Dash)}",
            $"Album: {(r.Album.Length > 0 ? r.Album : Dash)}",
            $"Duration: {(duration > TimeSpan.Zero ? PlaybackClock.Format(duration) : Dash)}",
            $"Source: {r.AppName}");
    }

    /// <summary>Ends a running lookup (the surface closed).</summary>
    public void Stop()
    {
        _lookup?.Cancel();
        _lookup?.Dispose();
        _lookup = null;
        _lyricsKey = null;
        _lyricsFailed = false;
    }

    private void Shown()
    {
        var track = Selected;
        Clock.Anchor(track?.Session.Timeline, track?.Record.Flags.HasFlag(TrackFlags.Playing) == true);
        StartLyrics();
        Changed?.Invoke();
    }

    private void StartLyrics()
    {
        if (Selected is not { } track)
        {
            Cancel();
            _lyricsKey = null;
            _lyricsFailed = false;
            Lyrics = Placeholder("", _reading ? ReadingTitle : IdleLyricsMessage);
            return;
        }
        if (!_preferences.ShowsLyrics)
        {
            // A hidden pane looks nothing up: the track never leaves the machine while lyrics are off.
            Cancel();
            _lyricsKey = null;
            _lyricsFailed = false;
            return;
        }
        var r = track.Record;
        var query = new LyricsQuery(r.Title, r.Artist, r.Album, Clock.Duration);
        var key = $"{r.Token}|{query.Key}";
        if (key == _lyricsKey)
        {
            return;
        }
        _lyricsKey = key;
        _lyricsFailed = false;
        Cancel();
        Lyrics = Placeholder("LOADING", LoadingMessage);
        var lookup = new CancellationTokenSource();
        _lookup = lookup;
        _ = _lyrics.LoadAsync(query, lookup.Token).ContinueWith(
            t =>
            {
                var result = t.IsCompletedSuccessfully ? t.Result : LyricsLookup.Failed;
                if (!_post(() => Arrived(key, track, result)))
                {
                    AppLog.Info("lyrics dropped: the app is quitting");
                }
            },
            CancellationToken.None,
            TaskContinuationOptions.NotOnCanceled,
            TaskScheduler.Default);
    }

    private void Arrived(string key, NowPlayingEntry track, LyricsLookup answer)
    {
        if (key != _lyricsKey)
        {
            return;
        }
        _lyricsFailed = answer.Outcome == LyricsOutcome.Failed;
        var result = answer.Lyrics;
        Lyrics = result.Kind switch
        {
            _ when _lyricsFailed => Placeholder("INFO", FailedMessage),
            LyricsKind.Synced => new LyricsPane("SYNCED", "", result.Lines),
            LyricsKind.Plain => Placeholder("PLAIN", result.Text),
            LyricsKind.Instrumental => Placeholder("INSTRUMENTAL", InstrumentalMessage),
            _ => Placeholder("INFO", UnavailableMessage(track, Clock.Duration)),
        };
        Changed?.Invoke();
    }

    private void Cancel()
    {
        _lookup?.Cancel();
        _lookup?.Dispose();
        _lookup = null;
    }

    private MediaStage TrackStage(NowPlayingEntry track)
    {
        var r = track.Record;
        var playing = r.Flags.HasFlag(TrackFlags.Playing);
        var parts = new[] { r.Artist, r.Album }.Where(p => p.Length > 0).ToList();
        return new MediaStage(
            playing ? MediaTone.Playing : MediaTone.Paused,
            $"{r.AppName.ToUpperInvariant()}{Separator}{(playing ? "PLAYING" : "PAUSED")}",
            r.Title.Length > 0 ? r.Title : UnknownTitle,
            parts.Count > 0 ? string.Join(Separator, parts) : r.AppName,
            _entries.Count > 1 ? [.. _entries.Select(e => e.Record.AppName)] : [],
            SelectedIndex,
            HasTrack: true,
            IsPlaying: playing,
            CanPrevious: track.Session.CanPrevious,
            CanNext: track.Session.CanNext);
    }

    private MediaStage IdleStage() => new(
        MediaTone.Idle,
        _reading ? ReadingEyebrow : IdleEyebrow,
        _reading ? ReadingTitle : IdleTitle,
        _status ?? IdleHint,
        [],
        0,
        HasTrack: false,
        IsPlaying: false,
        CanPrevious: false,
        CanNext: false);

    private static LyricsPane Placeholder(string badge, string message) => new(badge, message, []);
}
