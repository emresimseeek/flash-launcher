using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.NowPlaying;

/// <summary>The current session as a plugin's <c>nowPlaying.get</c> reads it.</summary>
public sealed record NowPlayingInfo(string Title, string Artist, string Album, string AppName, bool IsPlaying);

/// <summary>
/// Feeds the core's Now Playing scope from the system's media sessions and runs the scope's track
/// commands. The core holds tracks only while the scope is open: entering it reads the sessions and
/// feeds a snapshot, every session change while it stays open feeds a fresh one, and leaving it (a hide
/// leaves it too) clears the feed. A read that finishes after its scope closed feeds nothing.
/// Every member except <see cref="CurrentAsync"/> and <see cref="CommandCurrentAsync"/> runs on the UI
/// thread; work on the sessions runs off it and comes back through <c>post</c>.
/// </summary>
public sealed class NowPlayingFeed
{
    /// <summary>The scope's empty line while the first read runs.</summary>
    public const string ReadingLine = "Reading players\u2026";

    /// <summary>The scope's empty line when no session plays or pauses anything.</summary>
    public const string NothingLine = "Nothing is playing";

    /// <summary>The line a command leaves when the player refused it.</summary>
    public const string RefusedLine = "The player did not respond";

    private readonly IMediaSessions _sessions;
    private readonly Action<IReadOnlyList<TrackRecord>> _feed;
    private readonly Func<string, string?> _appName;
    private readonly Func<Action, bool> _post;
    private readonly Action<string> _mediaKey;
    private readonly Action<string>? _record;
    private Dictionary<string, MediaTarget> _targets = new(StringComparer.Ordinal);
    private bool _open;
    private bool _background;
    private bool _fed;
    private IReadOnlyList<NowPlayingEntry> _entries = [];
    private bool _reading;
    private bool _readAgain;
    private bool _readingTimelines;
    private ulong _generation;
    private ulong _applied;
    private (int Sessions, int Items) _logged = (-1, -1);

    /// <summary>Creates the feed.</summary>
    /// <param name="sessions">The system's media sessions.</param>
    /// <param name="feed">Hands a snapshot to the core (an empty one clears it).</param>
    /// <param name="appName">An app's display name from its AUMID, or null when unknown; UI thread.</param>
    /// <param name="post">Runs work on the UI thread; false once the app is quitting.</param>
    /// <param name="mediaKey">Sends a media key by system command name (<c>play_pause</c>,
    /// <c>next_track</c>, <c>previous_track</c>) when the session a command names is gone.</param>
    /// <param name="record">Set in a recording launch: commands write this line instead of reaching a player.</param>
    public NowPlayingFeed(
        IMediaSessions sessions,
        Action<IReadOnlyList<TrackRecord>> feed,
        Func<string, string?> appName,
        Func<Action, bool> post,
        Action<string> mediaKey,
        Action<string>? record = null)
    {
        ArgumentNullException.ThrowIfNull(sessions);
        ArgumentNullException.ThrowIfNull(feed);
        ArgumentNullException.ThrowIfNull(appName);
        ArgumentNullException.ThrowIfNull(post);
        ArgumentNullException.ThrowIfNull(mediaKey);
        _sessions = sessions;
        _feed = feed;
        _appName = appName;
        _post = post;
        _mediaKey = mediaKey;
        _record = record;
        _sessions.Changed += OnSessionsChanged;
        _sessions.TimelineChanged += OnTimelineChanged;
    }

    /// <summary>The scope's line while it lists no track.</summary>
    public string EmptyLine { get; private set; } = ReadingLine;

    /// <summary>Whether the Now Playing scope is open.</summary>
    public bool IsOpen => _open;

    /// <summary>The tracks of the last read while the scope is open or the background watch is on, playing
    /// ones first; empty otherwise.</summary>
    public IReadOnlyList<NowPlayingEntry> Entries => _entries;

    /// <summary>Whether the first read is still running: no track yet and no answer.</summary>
    public bool IsReading => _entries.Count == 0 && EmptyLine == ReadingLine;

    /// <summary>What went wrong with the last read, for the controller's idle hint; null when the read
    /// answered (with tracks or none) or is still running.</summary>
    public string? StatusLine => EmptyLine is ReadingLine or NothingLine ? null : EmptyLine;

    /// <summary>Raised after <see cref="EmptyLine"/> changed or a snapshot was fed.</summary>
    public event Action? Updated;

    /// <summary>The panel's scope now; entering or leaving Now Playing starts or ends the feed.</summary>
    public void ScopeChanged(SearchScope scope)
    {
        var open = scope == SearchScope.NowPlaying;
        if (open == _open)
        {
            return;
        }
        _open = open;
        _generation++;
        if (open)
        {
            EmptyLine = ReadingLine;
            if (!_background)
            {
                _sessions.Watch(true);
            }
            StartRead();
            return;
        }
        if (!_background)
        {
            _readAgain = false;
            _sessions.Watch(false);
            _entries = [];
        }
        // The token map stays: a hide leaves the scope before the action that caused it runs.
        if (_fed)
        {
            _fed = false;
            Feed([]);
        }
    }

    /// <summary>
    /// Keeps the tracks read while the scope is closed, for the notification-area player: the sessions are
    /// watched and read on every change, and nothing is fed to the core until the scope opens.
    /// </summary>
    public void SetBackground(bool on)
    {
        if (on == _background)
        {
            return;
        }
        _background = on;
        if (_open)
        {
            return;
        }
        _generation++;
        if (on)
        {
            _sessions.Watch(true);
            StartRead();
            return;
        }
        _readAgain = false;
        _sessions.Watch(false);
        _entries = [];
        Updated?.Invoke();
    }

    /// <summary>Reads the sessions again now, while the scope is open or the background watch is on.</summary>
    public void Refresh()
    {
        if (_open || _background)
        {
            StartRead();
        }
    }

    /// <summary>
    /// Moves the session <paramref name="token"/> stands for to <paramref name="position"/>.
    /// <paramref name="done"/> gets the failure line or null, on the UI thread. A gone session has no
    /// media key to stand in, so it fails like a refusal.
    /// </summary>
    public void Seek(string token, TimeSpan position, Action<string?> done)
    {
        ArgumentNullException.ThrowIfNull(token);
        ArgumentNullException.ThrowIfNull(done);
        if (_record is not null)
        {
            _record("app_object seek items=1");
            done(null);
            return;
        }
        if (!_targets.TryGetValue(token, out var target))
        {
            AppLog.Info("now playing seek target=gone");
            done(RefusedLine);
            return;
        }
        _ = _sessions.SeekAsync(target, position).ContinueWith(
            t => Post(() =>
            {
                var sent = OutcomeOf(t) == MediaSendOutcome.Sent;
                if (!sent)
                {
                    AppLog.Info("now playing seek refused");
                }
                done(sent ? null : RefusedLine);
            }, "seek"),
            CancellationToken.None,
            TaskContinuationOptions.None,
            TaskScheduler.Default);
    }

    /// <summary>The encoded cover of the track <paramref name="token"/> stands for, or null; called on the UI
    /// thread, completes anywhere.</summary>
    public Task<byte[]?> ReadArtAsync(string token) =>
        _targets.TryGetValue(token, out var target) ? _sessions.ReadArtAsync(target) : Task.FromResult<byte[]?>(null);

    /// <summary>
    /// Runs <paramref name="command"/> on the session <paramref name="token"/> stands for; a token whose
    /// session is gone sends the media key instead. <paramref name="done"/> gets the failure line or null,
    /// on the UI thread.
    /// </summary>
    public void Perform(string token, MediaCommand command, Action<string?> done)
    {
        ArgumentNullException.ThrowIfNull(token);
        ArgumentNullException.ThrowIfNull(done);
        if (_record is not null)
        {
            _record($"app_object {RecordName(command)} items=1");
            done(null);
            return;
        }
        if (!_targets.TryGetValue(token, out var target))
        {
            AppLog.Info($"now playing command kind={(int)command} target=gone");
            _mediaKey(KeyName(command));
            done(null);
            return;
        }
        _ = _sessions.SendAsync(target, command).ContinueWith(
            t => Post(() => Finish(OutcomeOf(t), command, done), "command"),
            CancellationToken.None,
            TaskContinuationOptions.None,
            TaskScheduler.Default);
    }

    /// <summary>How long a plugin's read waits for the app name before it takes the AUMID's.</summary>
    public TimeSpan NameTimeout { get; set; } = TimeSpan.FromSeconds(1);

    /// <summary>
    /// The track a plugin reads, on any thread: the first playing track, else the first paused one, else
    /// null, as on the Mac. A closed or stopped session counts as no track, since the Mac's players report
    /// only playing or paused tracks.
    /// </summary>
    public async Task<NowPlayingInfo?> CurrentAsync()
    {
        var read = await _sessions.ReadAsync().ConfigureAwait(false);
        static bool HasTrack(MediaSessionInfo s) => s.State is MediaPlaybackState.Playing or MediaPlaybackState.Paused or MediaPlaybackState.Changing;
        var current = read.Sessions.FirstOrDefault(s => s.State == MediaPlaybackState.Playing)
            ?? read.Sessions.FirstOrDefault(HasTrack);
        if (current is null)
        {
            return null;
        }
        var name = await NameOnUiAsync(current.AppId).ConfigureAwait(false);
        return new NowPlayingInfo(
            NowPlayingTracks.Clean(current.Title),
            NowPlayingTracks.Clean(current.Artist),
            NowPlayingTracks.Clean(current.Album),
            NowPlayingTracks.Clean(name),
            current.State == MediaPlaybackState.Playing);
    }

    /// <summary>A plugin's command: the current session first, the media key when there is none; any
    /// thread. False when the session refused it.</summary>
    public async Task<bool> CommandCurrentAsync(MediaCommand command)
    {
        if (_record is not null)
        {
            return _post(() => _record($"app_object {RecordName(command)} items=1"));
        }
        var outcome = await _sessions.SendToCurrentAsync(command).ConfigureAwait(false);
        if (outcome == MediaSendOutcome.Gone)
        {
            return _post(() => _mediaKey(KeyName(command)));
        }
        return outcome == MediaSendOutcome.Sent;
    }

    /// <summary>The system command name of the media key that stands in for <paramref name="command"/>.</summary>
    public static string KeyName(MediaCommand command) => command switch
    {
        MediaCommand.Next => "next_track",
        MediaCommand.Previous => "previous_track",
        _ => "play_pause",
    };

    private static string RecordName(MediaCommand command) => command switch
    {
        MediaCommand.Next => "next_track",
        MediaCommand.Previous => "previous_track",
        _ => "toggle_playback",
    };

    private static MediaSendOutcome OutcomeOf(Task<MediaSendOutcome> task) =>
        task.IsCompletedSuccessfully ? task.Result : MediaSendOutcome.Gone;

    private void Finish(MediaSendOutcome outcome, MediaCommand command, Action<string?> done)
    {
        switch (outcome)
        {
            case MediaSendOutcome.Sent:
                done(null);
                break;
            case MediaSendOutcome.Gone:
                AppLog.Info($"now playing command kind={(int)command} target=gone");
                _mediaKey(KeyName(command));
                done(null);
                break;
            default:
                AppLog.Info($"now playing command kind={(int)command} refused");
                done(RefusedLine);
                break;
        }
    }

    // Reads already running take the next change with them: one more read follows, never a queue.
    private void StartRead()
    {
        if (_reading)
        {
            _readAgain = true;
            return;
        }
        _reading = true;
        var generation = _generation;
        _ = _sessions.ReadAsync().ContinueWith(
            t =>
            {
                var read = t.IsCompletedSuccessfully ? t.Result : new MediaRead([], t.Exception?.InnerException?.HResult ?? -1);
                Post(() => Apply(generation, read), "read");
            },
            CancellationToken.None,
            TaskContinuationOptions.None,
            TaskScheduler.Default);
    }

    private void Apply(ulong generation, MediaRead read)
    {
        _reading = false;
        _applied++;
        var again = _readAgain;
        _readAgain = false;
        if (!_open && !_background)
        {
            return;
        }
        if (generation != _generation)
        {
            StartRead();
            return;
        }
        if (read.Failed)
        {
            AppLog.Info($"now playing read items=0 hr=0x{read.HResult:X8}");
            EmptyLine = $"Could not read players (error 0x{read.HResult:X8})";
        }
        else
        {
            var entries = NowPlayingTracks.Build(read.Sessions, _appName);
            _targets = entries.ToDictionary(e => e.Record.Token, e => e.Target, StringComparer.Ordinal);
            _entries = entries;
            // Players re-publish often; a read that changes nothing leaves no line.
            var counts = (read.Sessions.Count, entries.Count);
            if (counts != _logged)
            {
                _logged = counts;
                AppLog.Info($"now playing read sessions={counts.Item1} items={counts.Item2}");
            }
            EmptyLine = NothingLine;
            if (_open && (entries.Count > 0 || _fed))
            {
                _fed = entries.Count > 0;
                Feed([.. entries.Select(e => e.Record)]);
            }
        }
        Updated?.Invoke();
        if (again)
        {
            StartRead();
        }
    }

    private void OnSessionsChanged() => Post(() =>
    {
        if (_open || _background)
        {
            StartRead();
        }
    }, "change");

    // A position change needs no new metadata: only the timelines are read, and only the tracks already
    // held take them. A full read running or due carries the timelines itself.
    private void OnTimelineChanged() => Post(() =>
    {
        if ((!_open && !_background) || _reading || _readingTimelines || _entries.Count == 0)
        {
            return;
        }
        _readingTimelines = true;
        var stamp = (_generation, _applied);
        _ = _sessions.ReadTimelinesAsync().ContinueWith(
            t =>
            {
                var read = t.IsCompletedSuccessfully ? t.Result : Array.Empty<MediaTimelineRead>();
                Post(() => ApplyTimelines(stamp, read), "timeline");
            },
            CancellationToken.None,
            TaskContinuationOptions.None,
            TaskScheduler.Default);
    }, "timeline change");

    private void ApplyTimelines((ulong Generation, ulong Applied) stamp, IReadOnlyList<MediaTimelineRead> read)
    {
        _readingTimelines = false;
        // A full read that ran or started meanwhile, or a scope change, holds newer state than this.
        if ((!_open && !_background) || stamp != (_generation, _applied) || _reading)
        {
            return;
        }
        var timelines = new Dictionary<MediaTarget, MediaTimeline?>();
        foreach (var one in read)
        {
            timelines[one.Target] = one.Timeline;
        }
        var changed = false;
        var entries = new List<NowPlayingEntry>(_entries.Count);
        foreach (var entry in _entries)
        {
            if (timelines.TryGetValue(entry.Target, out var timeline) && timeline != entry.Session.Timeline)
            {
                changed = true;
                entries.Add(entry with { Session = entry.Session with { Timeline = timeline } });
                continue;
            }
            entries.Add(entry);
        }
        if (changed)
        {
            _entries = entries;
            Updated?.Invoke();
        }
    }

    private void Feed(IReadOnlyList<TrackRecord> records)
    {
        try
        {
            _feed(records);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"now playing feed failed items={records.Count} kind={e.Kind}");
        }
    }

    private void Post(Action work, string what)
    {
        if (!_post(work))
        {
            AppLog.Info($"now playing {what} dropped: the app is quitting");
        }
    }

    private async Task<string> NameOnUiAsync(string appId)
    {
        var done = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!_post(() => done.TrySetResult(NameOf(appId))))
        {
            return NowPlayingTracks.NameFromAppId(appId);
        }
        try
        {
            return await done.Task.WaitAsync(NameTimeout).ConfigureAwait(false);
        }
        catch (TimeoutException)
        {
            // A busy or hung UI thread must not hold the plugin's reply; the AUMID still names the app.
            return NowPlayingTracks.NameFromAppId(appId);
        }
    }

    private string NameOf(string appId)
    {
        var name = _appName(appId);
        return string.IsNullOrWhiteSpace(name) ? NowPlayingTracks.NameFromAppId(appId) : name;
    }
}
