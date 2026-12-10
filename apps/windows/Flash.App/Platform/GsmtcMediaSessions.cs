using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Windows.Foundation;
using Windows.Media.Control;
using Windows.Storage.Streams;

namespace Flash.App.Platform;

/// <summary>
/// The system's media sessions through the global system media transport controls. Every call runs on
/// the thread pool; the manager and its sessions are agile, so a read on one pool thread and a command
/// on another share them. Events arrive on system threads and only raise <see cref="Changed"/>. Nothing
/// a session holds (titles, artists, albums, AUMIDs) reaches a log line: counts and HRESULTs only.
/// </summary>
internal sealed partial class GsmtcMediaSessions : IMediaSessions, IDisposable
{
    // Some players answer the metadata request slowly; a row without its title beats a stuck scope.
    private static readonly TimeSpan _propertiesLimit = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan _managerLimit = TimeSpan.FromSeconds(2);

    // A cover is a few hundred KB at most; a player that hands over more is not decoded on the UI's behalf.
    private const ulong MaxArtBytes = 8UL << 20;
    private static readonly TimeSpan _artLimit = TimeSpan.FromSeconds(2);

    // Browsers publish their position several times a second. One timeline read per window is enough,
    // since the controller's clock moves the position on between them; the window opens on the first
    // event, so a steady stream of them still gets read.
    private static readonly TimeSpan _timelineSettle = TimeSpan.FromSeconds(1);

    // _gate guards the flags, the chain and the manager request only. The one WinRT call under it starts
    // the manager request and returns at once, so the UI thread taking it in Watch never waits on the
    // system's media service.
    private readonly Lock _gate = new();
    // Read only by work on _chain, which runs one step at a time.
    private readonly List<GlobalSystemMediaTransportControlsSession> _watched = [];
    private readonly TypedEventHandler<GlobalSystemMediaTransportControlsSessionManager, SessionsChangedEventArgs> _onSessions;
    private readonly TypedEventHandler<GlobalSystemMediaTransportControlsSessionManager, CurrentSessionChangedEventArgs> _onCurrent;
    private readonly TypedEventHandler<GlobalSystemMediaTransportControlsSession, MediaPropertiesChangedEventArgs> _onProperties;
    private readonly TypedEventHandler<GlobalSystemMediaTransportControlsSession, PlaybackInfoChangedEventArgs> _onPlayback;
    private readonly TypedEventHandler<GlobalSystemMediaTransportControlsSession, TimelinePropertiesChangedEventArgs> _onTimeline;
    private Task<GlobalSystemMediaTransportControlsSessionManager>? _manager;
    private GlobalSystemMediaTransportControlsSessionManager? _watchedManager;
    // Every subscribe and unsubscribe runs here in order: a close then a quick reopen never removes the
    // handlers the reopen just added.
    private Task _chain = Task.CompletedTask;
    private bool _watching;
    private bool _disposed;
    // Under _gate: each watched session's last metadata change, numbered across all sessions.
    private readonly Dictionary<GlobalSystemMediaTransportControlsSession, long> _stamps = new(ReferenceEqualityComparer.Instance);
    private long _lastStamp;
    private int _timelinePending;

    public GsmtcMediaSessions()
    {
        // One instance of each handler, so a removal names the very delegate that was added.
        _onSessions = (_, _) => SessionsChangedNow();
        _onCurrent = (_, _) => Changed?.Invoke();
        _onProperties = (session, _) =>
        {
            Stamp(session);
            Changed?.Invoke();
        };
        _onPlayback = (_, _) => Changed?.Invoke();
        _onTimeline = (_, _) => TimelineChangedNow();
    }

    public event Action? Changed;

    public event Action? TimelineChanged;

    public Task<MediaRead> ReadAsync() => Task.Run(ReadCoreAsync);

    public Task<MediaSendOutcome> SendAsync(MediaTarget target, MediaCommand command) =>
        Task.Run(async () =>
        {
            try
            {
                var manager = await ManagerAsync().ConfigureAwait(false);
                var session = Find(manager.GetSessions(), target);
                return session is null ? MediaSendOutcome.Gone : await RunAsync(session, command).ConfigureAwait(false);
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing command failed kind={(int)command} hr=0x{e.HResult:X8}");
                return MediaSendOutcome.Gone;
            }
        });

    public Task<MediaSendOutcome> SendToCurrentAsync(MediaCommand command) =>
        Task.Run(async () =>
        {
            try
            {
                var manager = await ManagerAsync().ConfigureAwait(false);
                return manager.GetCurrentSession() is { } session
                    ? await RunAsync(session, command).ConfigureAwait(false)
                    : MediaSendOutcome.Gone;
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing command failed kind={(int)command} hr=0x{e.HResult:X8}");
                return MediaSendOutcome.Gone;
            }
        });

    public void Watch(bool on)
    {
        lock (_gate)
        {
            if (on == _watching || _disposed)
            {
                return;
            }
            _watching = on;
        }
        Enqueue(on ? SubscribeAsync : Unsubscribe);
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed)
            {
                return;
            }
            _disposed = true;
            _watching = false;
        }
        Enqueue(Unsubscribe);
    }

    public Task<IReadOnlyList<MediaTimelineRead>> ReadTimelinesAsync() =>
        Task.Run(async () =>
        {
            IReadOnlyList<GlobalSystemMediaTransportControlsSession> sessions;
            try
            {
                sessions = (await ManagerAsync().ConfigureAwait(false)).GetSessions();
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing timelines failed hr=0x{e.HResult:X8}");
                return (IReadOnlyList<MediaTimelineRead>)Array.Empty<MediaTimelineRead>();
            }
            var ordinals = new Dictionary<string, int>(StringComparer.Ordinal);
            var reads = new List<MediaTimelineRead>(sessions.Count);
            foreach (var session in sessions)
            {
                try
                {
                    var appId = session.SourceAppUserModelId ?? "";
                    var ordinal = ordinals.GetValueOrDefault(appId);
                    ordinals[appId] = ordinal + 1;
                    reads.Add(new MediaTimelineRead(new MediaTarget(appId, ordinal), TimelineOf(session, session.GetPlaybackInfo())));
                }
                catch (Exception)
                {
                    // A session that closes during the read keeps its last timeline until the next full read.
                }
            }
            return reads;
        });

    private async Task<MediaRead> ReadCoreAsync()
    {
        GlobalSystemMediaTransportControlsSessionManager manager;
        IReadOnlyList<GlobalSystemMediaTransportControlsSession> sessions;
        GlobalSystemMediaTransportControlsSession? current;
        try
        {
            manager = await ManagerAsync().ConfigureAwait(false);
            sessions = manager.GetSessions();
            current = manager.GetCurrentSession();
        }
        catch (Exception e)
        {
            AppLog.Info($"now playing read failed hr=0x{e.HResult:X8}");
            return new MediaRead([], e.HResult == 0 ? -1 : e.HResult);
        }
        var currentIndex = CurrentIndex(sessions, current);
        var ordinals = new Dictionary<string, int>(StringComparer.Ordinal);
        var infos = new List<MediaSessionInfo>(sessions.Count);
        var skipped = 0;
        for (var i = 0; i < sessions.Count; i++)
        {
            try
            {
                var session = sessions[i];
                var appId = session.SourceAppUserModelId ?? "";
                var ordinal = ordinals.GetValueOrDefault(appId);
                ordinals[appId] = ordinal + 1;
                infos.Add(await ReadOneAsync(session, appId, ordinal, i == currentIndex).ConfigureAwait(false));
            }
            catch (Exception)
            {
                // A session that closes during the read is dropped; the others still count.
                skipped++;
            }
        }
        if (skipped > 0)
        {
            AppLog.Info($"now playing read skipped={skipped} of={sessions.Count}");
        }
        return new MediaRead(infos);
    }

    private async Task<MediaSessionInfo> ReadOneAsync(GlobalSystemMediaTransportControlsSession session, string appId, int ordinal, bool isCurrent)
    {
        var playback = session.GetPlaybackInfo();
        var controls = playback?.Controls;
        var status = playback?.PlaybackStatus is { } s && Enum.IsDefined((MediaPlaybackState)(int)s)
            ? (MediaPlaybackState)(int)s
            : MediaPlaybackState.Closed;
        string title = "", artist = "", album = "";
        try
        {
            var properties = await session.TryGetMediaPropertiesAsync().AsTask().WaitAsync(_propertiesLimit).ConfigureAwait(false);
            if (properties is not null)
            {
                title = properties.Title ?? "";
                artist = properties.Artist ?? "";
                album = properties.AlbumTitle ?? "";
            }
        }
        catch (TimeoutException)
        {
            AppLog.Info("now playing properties timed out");
        }
        return new MediaSessionInfo(
            appId,
            ordinal,
            title,
            artist,
            album,
            status,
            CanPlay: controls?.IsPlayEnabled ?? false,
            CanPause: controls?.IsPauseEnabled ?? false,
            CanNext: controls?.IsNextEnabled ?? false,
            CanPrevious: controls?.IsPreviousEnabled ?? false,
            IsCurrent: isCurrent,
            Timeline: TimelineOf(session, playback),
            PropertiesStamp: StampOf(session));
    }

    private static MediaTimeline? TimelineOf(GlobalSystemMediaTransportControlsSession session, GlobalSystemMediaTransportControlsSessionPlaybackInfo? playback) =>
        session.GetTimelineProperties() is { } t
            ? MediaTimeline.From(new PublishedTimeline(
                t.StartTime,
                t.EndTime,
                t.Position,
                t.LastUpdatedTime,
                playback?.Controls?.IsPlaybackPositionEnabled ?? false,
                playback?.PlaybackRate))
            : null;

    private void Stamp(GlobalSystemMediaTransportControlsSession session)
    {
        lock (_gate)
        {
            _stamps[session] = ++_lastStamp;
        }
    }

    private long StampOf(GlobalSystemMediaTransportControlsSession session)
    {
        lock (_gate)
        {
            return _stamps.GetValueOrDefault(session);
        }
    }

    // The first event of a burst opens the window; the rest of the burst rides along with it. Nothing is
    // raised once the watch has ended.
    private void TimelineChangedNow()
    {
        if (Interlocked.Exchange(ref _timelinePending, 1) == 1)
        {
            return;
        }
        _ = Task.Delay(_timelineSettle).ContinueWith(
            _ =>
            {
                Volatile.Write(ref _timelinePending, 0);
                bool watching;
                lock (_gate)
                {
                    watching = _watching;
                }
                if (watching)
                {
                    TimelineChanged?.Invoke();
                }
            },
            CancellationToken.None,
            TaskContinuationOptions.None,
            TaskScheduler.Default);
    }

    public Task<MediaSendOutcome> SeekAsync(MediaTarget target, TimeSpan position) =>
        Task.Run(async () =>
        {
            try
            {
                var manager = await ManagerAsync().ConfigureAwait(false);
                if (Find(manager.GetSessions(), target) is not { } session)
                {
                    return MediaSendOutcome.Gone;
                }
                // The request is in ticks on the player's own timeline, which starts at its start time.
                var start = session.GetTimelineProperties()?.StartTime ?? TimeSpan.Zero;
                var moved = await session.TryChangePlaybackPositionAsync((start + position).Ticks).AsTask().ConfigureAwait(false);
                return moved ? MediaSendOutcome.Sent : MediaSendOutcome.Refused;
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing seek failed hr=0x{e.HResult:X8}");
                return MediaSendOutcome.Gone;
            }
        });

    public Task<byte[]?> ReadArtAsync(MediaTarget target) =>
        Task.Run(async () =>
        {
            try
            {
                var manager = await ManagerAsync().ConfigureAwait(false);
                if (Find(manager.GetSessions(), target) is not { } session)
                {
                    return null;
                }
                var properties = await session.TryGetMediaPropertiesAsync().AsTask().WaitAsync(_propertiesLimit).ConfigureAwait(false);
                if (properties?.Thumbnail is not { } thumbnail)
                {
                    return null;
                }
                using var stream = await thumbnail.OpenReadAsync().AsTask().WaitAsync(_artLimit).ConfigureAwait(false);
                if (stream.Size == 0 || stream.Size > MaxArtBytes)
                {
                    AppLog.Info($"now playing art skipped size={SizeBuckets.Of((long)stream.Size)}");
                    return null;
                }
                using var input = stream.GetInputStreamAt(0);
                using var reader = new DataReader(input);
                var loaded = await reader.LoadAsync((uint)stream.Size).AsTask().WaitAsync(_artLimit).ConfigureAwait(false);
                var bytes = new byte[loaded];
                reader.ReadBytes(bytes);
                return bytes;
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing art not read hr=0x{e.HResult:X8}");
                return (byte[]?)null;
            }
        });

    private static async Task<MediaSendOutcome> RunAsync(GlobalSystemMediaTransportControlsSession session, MediaCommand command)
    {
        var operation = command switch
        {
            MediaCommand.Toggle => ToggleOperation(session),
            MediaCommand.Play => session.TryPlayAsync(),
            MediaCommand.Pause => session.TryPauseAsync(),
            MediaCommand.Next => session.TrySkipNextAsync(),
            MediaCommand.Previous => session.TrySkipPreviousAsync(),
            _ => null,
        };
        if (operation is null)
        {
            return MediaSendOutcome.Refused;
        }
        return await operation.AsTask().ConfigureAwait(false) ? MediaSendOutcome.Sent : MediaSendOutcome.Refused;
    }

    // A player may offer play and pause but not the toggle; then its state picks the one it takes.
    private static IAsyncOperation<bool> ToggleOperation(GlobalSystemMediaTransportControlsSession session)
    {
        var playback = session.GetPlaybackInfo();
        if (playback?.Controls is not { IsPlayPauseToggleEnabled: false } controls)
        {
            return session.TryTogglePlayPauseAsync();
        }
        var playing = playback.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
        return playing || !controls.IsPlayEnabled ? session.TryPauseAsync() : session.TryPlayAsync();
    }

    // The same walk as a read: the ordinal counts the sessions of one app in the system's order.
    private static GlobalSystemMediaTransportControlsSession? Find(IReadOnlyList<GlobalSystemMediaTransportControlsSession> sessions, MediaTarget target)
    {
        var seen = 0;
        foreach (var session in sessions)
        {
            if (!string.Equals(session.SourceAppUserModelId ?? "", target.AppId, StringComparison.Ordinal))
            {
                continue;
            }
            if (seen == target.Ordinal)
            {
                return session;
            }
            seen++;
        }
        return null;
    }

    // The projection hands back one wrapper per native session, so identity finds the current one; a
    // fresh wrapper would still match its app's first session.
    private static int CurrentIndex(IReadOnlyList<GlobalSystemMediaTransportControlsSession> sessions, GlobalSystemMediaTransportControlsSession? current)
    {
        if (current is null)
        {
            return -1;
        }
        for (var i = 0; i < sessions.Count; i++)
        {
            if (ReferenceEquals(sessions[i], current))
            {
                return i;
            }
        }
        var id = current.SourceAppUserModelId ?? "";
        for (var i = 0; i < sessions.Count; i++)
        {
            if (string.Equals(sessions[i].SourceAppUserModelId ?? "", id, StringComparison.Ordinal))
            {
                return i;
            }
        }
        return -1;
    }

    private Task<GlobalSystemMediaTransportControlsSessionManager> ManagerAsync()
    {
        lock (_gate)
        {
            if (_manager is { IsFaulted: false, IsCanceled: false } cached)
            {
                return cached;
            }
            // A failed request is asked again next time instead of being kept; one that never answers fails
            // after the limit, so it is not kept either and a plugin's read still gets its reply.
            _manager = GlobalSystemMediaTransportControlsSessionManager.RequestAsync().AsTask().WaitAsync(_managerLimit);
            return _manager;
        }
    }

    private void SessionsChangedNow()
    {
        Enqueue(() =>
        {
            if (_watchedManager is { } manager)
            {
                WatchSessions(manager);
            }
            return Task.CompletedTask;
        });
        Changed?.Invoke();
    }

    private void Enqueue(Func<Task> work)
    {
        lock (_gate)
        {
            _chain = _chain.ContinueWith(
                async _ =>
                {
                    try
                    {
                        await work().ConfigureAwait(false);
                    }
                    catch (Exception e)
                    {
                        AppLog.Info($"now playing watch failed hr=0x{e.HResult:X8}");
                    }
                },
                CancellationToken.None,
                TaskContinuationOptions.None,
                TaskScheduler.Default).Unwrap();
        }
    }

    // On _chain.
    private async Task SubscribeAsync()
    {
        var manager = await ManagerAsync().ConfigureAwait(false);
        lock (_gate)
        {
            if (!_watching)
            {
                return;
            }
        }
        if (_watchedManager is not null)
        {
            return;
        }
        _watchedManager = manager;
        manager.SessionsChanged += _onSessions;
        manager.CurrentSessionChanged += _onCurrent;
        WatchSessions(manager);
    }

    // On _chain: the per-session handlers follow the session list.
    private void WatchSessions(GlobalSystemMediaTransportControlsSessionManager manager)
    {
        UnwatchSessions();
        IReadOnlyList<GlobalSystemMediaTransportControlsSession> sessions;
        try
        {
            sessions = manager.GetSessions();
        }
        catch (Exception e)
        {
            AppLog.Info($"now playing sessions not read hr=0x{e.HResult:X8}");
            return;
        }
        lock (_gate)
        {
            // Stamps of sessions that went away are dropped; the ones still there keep theirs.
            foreach (var gone in _stamps.Keys.Where(s => !sessions.Any(live => ReferenceEquals(live, s))).ToList())
            {
                _ = _stamps.Remove(gone);
            }
        }
        foreach (var session in sessions)
        {
            try
            {
                session.MediaPropertiesChanged += _onProperties;
                session.PlaybackInfoChanged += _onPlayback;
                session.TimelinePropertiesChanged += _onTimeline;
                _watched.Add(session);
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing session not watched hr=0x{e.HResult:X8}");
            }
        }
    }

    // On _chain.
    private void UnwatchSessions()
    {
        foreach (var session in _watched)
        {
            try
            {
                session.MediaPropertiesChanged -= _onProperties;
                session.PlaybackInfoChanged -= _onPlayback;
                session.TimelinePropertiesChanged -= _onTimeline;
            }
            catch (Exception)
            {
                // A session that already closed has nothing left to remove.
            }
        }
        _watched.Clear();
    }

    // On _chain.
    private Task Unsubscribe()
    {
        UnwatchSessions();
        lock (_gate)
        {
            _stamps.Clear();
        }
        if (_watchedManager is { } manager)
        {
            try
            {
                manager.SessionsChanged -= _onSessions;
                manager.CurrentSessionChanged -= _onCurrent;
            }
            catch (Exception e)
            {
                AppLog.Info($"now playing unwatch failed hr=0x{e.HResult:X8}");
            }
            _watchedManager = null;
        }
        return Task.CompletedTask;
    }
}
