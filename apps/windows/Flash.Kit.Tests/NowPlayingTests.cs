using System.Collections.Concurrent;
using System.Text;
using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Launcher;
using Flash.Kit.NowPlaying;
using Flash.Kit.Settings;

namespace Flash.Kit.Tests;

/// <summary>Media sessions the tests script: reads answer from a queue (or stay pending), commands record
/// their target and answer a set outcome.</summary>
internal sealed class FakeMediaSessions : IMediaSessions
{
    private readonly ConcurrentQueue<TaskCompletionSource<MediaRead>> _pending = new();

    public List<MediaSessionInfo> Sessions { get; set; } = [];

    public bool HoldReads { get; set; }

    public int ReadHResult { get; set; }

    private int _reads;

    public int Reads => Volatile.Read(ref _reads);

    public ConcurrentQueue<(MediaTarget? Target, MediaCommand Command)> Sent { get; } = new();

    public MediaSendOutcome Outcome { get; set; } = MediaSendOutcome.Sent;

    public List<bool> Watched { get; } = [];

    public event Action? Changed;

    public Task<MediaRead> ReadAsync()
    {
        Interlocked.Increment(ref _reads);
        if (!HoldReads)
        {
            return Task.FromResult(new MediaRead([.. Sessions], ReadHResult));
        }
        var held = new TaskCompletionSource<MediaRead>(TaskCreationOptions.RunContinuationsAsynchronously);
        _pending.Enqueue(held);
        return held.Task;
    }

    public void ReleaseRead()
    {
        Assert.True(_pending.TryDequeue(out var held));
        held.SetResult(new MediaRead([.. Sessions]));
    }

    public Task<MediaSendOutcome> SendAsync(MediaTarget target, MediaCommand command)
    {
        Sent.Enqueue((target, command));
        return Task.FromResult(Outcome);
    }

    public Task<MediaSendOutcome> SendToCurrentAsync(MediaCommand command)
    {
        Sent.Enqueue((null, command));
        return Task.FromResult(Outcome);
    }

    public ConcurrentQueue<(MediaTarget Target, TimeSpan Position)> Seeks { get; } = new();

    public byte[]? Art { get; set; }

    public ConcurrentQueue<MediaTarget> ArtReads { get; } = new();

    public Task<MediaSendOutcome> SeekAsync(MediaTarget target, TimeSpan position)
    {
        Seeks.Enqueue((target, position));
        return Task.FromResult(Outcome);
    }

    public Task<byte[]?> ReadArtAsync(MediaTarget target)
    {
        ArtReads.Enqueue(target);
        return Task.FromResult(Art);
    }

    public void Watch(bool on) => Watched.Add(on);

    public void RaiseChanged() => Changed?.Invoke();

    public event Action? TimelineChanged;

    public List<MediaTimelineRead> Timelines { get; set; } = [];

    private int _timelineReads;

    public int TimelineReads => Volatile.Read(ref _timelineReads);

    public Task<IReadOnlyList<MediaTimelineRead>> ReadTimelinesAsync()
    {
        Interlocked.Increment(ref _timelineReads);
        return Task.FromResult<IReadOnlyList<MediaTimelineRead>>([.. Timelines]);
    }

    public void RaiseTimelineChanged() => TimelineChanged?.Invoke();
}

/// <summary>The UI thread for the feed: posted work waits here until a test pumps it.</summary>
internal sealed class FakeUi
{
    private readonly BlockingCollection<Action> _work = [];

    public bool Quitting { get; set; }

    public bool Post(Action work)
    {
        if (Quitting)
        {
            return false;
        }
        _work.Add(work);
        return true;
    }

    /// <summary>Runs posted work until <paramref name="done"/> holds; fails after five seconds.</summary>
    public void PumpUntil(Func<bool> done)
    {
        var limit = DateTime.UtcNow.AddSeconds(5);
        while (!done())
        {
            Assert.True(DateTime.UtcNow < limit, "the UI work never came");
            if (_work.TryTake(out var work, 10))
            {
                work();
            }
        }
    }

    /// <summary>Runs every piece of work already posted, and any it posts, without waiting for more.</summary>
    public void Drain()
    {
        while (_work.TryTake(out var work))
        {
            work();
        }
    }

    /// <summary>Runs whatever arrives within <paramref name="ms"/> milliseconds.</summary>
    public void PumpFor(int ms)
    {
        var limit = DateTime.UtcNow.AddMilliseconds(ms);
        while (DateTime.UtcNow < limit)
        {
            if (_work.TryTake(out var work, 10))
            {
                work();
            }
        }
    }
}

public sealed partial class NowPlayingTests
{

    private const string Spotify = "Spotify.exe";
    private const string Music = "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic";
    private const string Edge = "MSEdge";

    private readonly FakeMediaSessions _sessions = new();
    private readonly FakeUi _ui = new();
    private readonly List<IReadOnlyList<TrackRecord>> _fed = [];
    private readonly List<string> _keys = [];
    private readonly List<string> _recorded = [];

    private static MediaSessionInfo Session(string app, int ordinal, string title, MediaPlaybackState state, bool current = false) =>
        new(app, ordinal, title, "Artist", "Album", state, IsCurrent: current);

    private NowPlayingFeed Feed(bool record = false) => new(
        _sessions,
        _fed.Add,
        id => id == Spotify ? "Spotify" : null,
        _ui.Post,
        _keys.Add,
        record ? _recorded.Add : null);

    [Fact]
    public void SnapshotPutsPlayingFirstAndLeavesClosedAndStoppedOut()
    {
        var entries = NowPlayingTracks.Build(
            [
                Session(Music, 0, "Paused song", MediaPlaybackState.Paused),
                Session(Edge, 0, "Gone", MediaPlaybackState.Closed),
                Session(Spotify, 0, "Playing song", MediaPlaybackState.Playing),
                Session(Edge, 1, "Stopped", MediaPlaybackState.Stopped),
            ],
            id => id == Spotify ? "Spotify" : null);

        Assert.Equal(["Playing song", "Paused song"], entries.Select(e => e.Record.Title));
        var playing = entries[0].Record;
        Assert.Equal(TrackFlags.Playing, playing.Flags);
        Assert.Equal(TrackFlags.None, entries[1].Record.Flags);
        Assert.All(entries, e => Assert.False(e.Record.Flags.HasFlag(TrackFlags.CanFavorite)));
        Assert.Equal("Spotify", playing.AppName);
        Assert.Equal(Spotify, playing.IconKey);
        Assert.Equal("Artist", playing.Artist);
        Assert.Equal("Album", playing.Album);
        // An app the catalog does not know still gets a name a person can read.
        Assert.Equal("ZuneMusic", entries[1].Record.AppName);
        Assert.Equal(new MediaTarget(Spotify, 0), entries[0].Target);
    }

    [Fact]
    public void TokensFitTheCoreAndStayWithTheirSession()
    {
        var two = NowPlayingTracks.Build(
            [Session(Edge, 0, "Tab one", MediaPlaybackState.Playing), Session(Edge, 1, "Tab two", MediaPlaybackState.Playing), Session(Spotify, 0, "Song", MediaPlaybackState.Paused)],
            _ => null);
        Assert.All(two, e => Assert.Matches(TokenShape(), e.Record.Token));
        Assert.Equal(3, two.Select(e => e.Record.Token).Distinct().Count());

        // Another app's session going away leaves the token where it was, unlike a list index.
        var after = NowPlayingTracks.Build([Session(Spotify, 0, "Song", MediaPlaybackState.Paused)], _ => null);
        Assert.Equal(two[2].Record.Token, after[0].Record.Token);
        Assert.Equal(NowPlayingTracks.Token(Spotify, 0), after[0].Record.Token);
        Assert.NotEqual(NowPlayingTracks.Token(Spotify, 0), NowPlayingTracks.Token(Spotify, 1));
        Assert.Matches(TokenShape(), NowPlayingTracks.Token(new string('x', 5000), int.MaxValue));
    }

    [Fact]
    public void SnapshotKeepsToTheCoreLimits()
    {
        var huge = string.Concat(Enumerable.Repeat("\U0001F3B5\u00e9", 2000));
        var sessions = Enumerable.Range(0, 20)
            .Select(i => new MediaSessionInfo(Edge, i, huge + "\0x", huge, "", MediaPlaybackState.Playing))
            .ToList();
        var entries = NowPlayingTracks.Build(sessions, _ => " ");

        Assert.Equal(NowPlayingTracks.MaxTracks, entries.Count);
        foreach (var record in entries.Select(e => e.Record))
        {
            foreach (var text in new[] { record.Title, record.Artist, record.Album, record.AppName, record.IconKey })
            {
                Assert.True(Encoding.UTF8.GetByteCount(text) <= NowPlayingTracks.MaxStringBytes);
                Assert.DoesNotContain('\0', text);
                // Cut on a character boundary: the text survives a UTF-8 round trip unchanged.
                Assert.Equal(text, Encoding.UTF8.GetString(Encoding.UTF8.GetBytes(text)));
            }
            Assert.False(string.IsNullOrWhiteSpace(record.AppName));
            Assert.Equal("MSEdge", record.AppName);
        }
        Assert.Equal(NowPlayingTracks.MaxTracks, entries.Select(e => e.Record.Token).Distinct().Count());
    }

    [Theory]
    [InlineData("Spotify.exe", "Spotify")]
    [InlineData("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify")]
    [InlineData("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "ZuneMusic")]
    [InlineData("Chrome", "Chrome")]
    [InlineData(@"C:\Program Files\VLC\vlc.exe", "vlc")]
    [InlineData("", NowPlayingTracks.FallbackAppName)]
    [InlineData("!", NowPlayingTracks.FallbackAppName)]
    public void AppNameFromTheAumidIsNeverEmpty(string appId, string name) =>
        Assert.Equal(name, NowPlayingTracks.NameFromAppId(appId));

    [Fact]
    public void ItemKeyCarriesTheToken()
    {
        Assert.Equal("1a2b3c4d.0", NowPlayingTracks.TokenFromItemKey("now_playing:1a2b3c4d.0"));
        Assert.Null(NowPlayingTracks.TokenFromItemKey("now_playing:"));
        Assert.Null(NowPlayingTracks.TokenFromItemKey("apps:x"));
    }

    [Fact]
    public void EnteringFeedsASnapshotAndLeavingClearsIt()
    {
        _sessions.Sessions = [Session(Spotify, 0, "Song", MediaPlaybackState.Playing)];
        var feed = Feed();
        Assert.Equal(NowPlayingFeed.ReadingLine, feed.EmptyLine);

        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 1);
        Assert.Equal("Song", Assert.Single(_fed[0]).Title);
        Assert.Equal([true], _sessions.Watched);

        // The Root scope is also what a hide leaves behind.
        feed.ScopeChanged(SearchScope.Root);
        Assert.Empty(_fed[^1]);
        Assert.Equal([true, false], _sessions.Watched);
        Assert.False(feed.IsOpen);
    }

    [Fact]
    public void NothingPlayingFeedsNothingAndSaysSo()
    {
        var feed = Feed();
        var updates = 0;
        feed.Updated += () => updates++;
        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => updates == 1);
        Assert.Empty(_fed);
        Assert.Equal(NowPlayingFeed.NothingLine, feed.EmptyLine);
        feed.ScopeChanged(SearchScope.Root);
        Assert.Empty(_fed);
    }

    [Fact]
    public void AReadThatFinishesAfterTheScopeClosedFeedsNothing()
    {
        _sessions.Sessions = [Session(Spotify, 0, "Song", MediaPlaybackState.Playing)];
        _sessions.HoldReads = true;
        var feed = Feed();
        feed.ScopeChanged(SearchScope.NowPlaying);
        feed.ScopeChanged(SearchScope.Clipboard);
        _sessions.ReleaseRead();
        _ui.PumpFor(200);
        Assert.Empty(_fed);
        Assert.Equal(1, _sessions.Reads);
    }

    [Fact]
    public void ReopeningWhileAnOldReadRunsFeedsOnlyTheNewRead()
    {
        _sessions.Sessions = [Session(Spotify, 0, "Old", MediaPlaybackState.Playing)];
        _sessions.HoldReads = true;
        var feed = Feed();
        feed.ScopeChanged(SearchScope.NowPlaying);
        feed.ScopeChanged(SearchScope.Root);
        feed.ScopeChanged(SearchScope.NowPlaying);
        // The read the first opening started answers with the old track; only the reopened scope's read counts.
        _sessions.ReleaseRead();
        _ui.PumpUntil(() => _sessions.Reads == 2);
        _sessions.Sessions = [Session(Spotify, 0, "New", MediaPlaybackState.Playing)];
        _sessions.ReleaseRead();
        _ui.PumpUntil(() => _fed.Count == 1);
        Assert.Equal("New", Assert.Single(_fed[0]).Title);
    }

    [Fact]
    public void ChangesRefreshOnlyWhileOpenAndBurstsCoalesce()
    {
        _sessions.Sessions = [Session(Spotify, 0, "One", MediaPlaybackState.Playing)];
        var feed = Feed();
        _sessions.RaiseChanged();
        _ui.PumpFor(100);
        Assert.Equal(0, _sessions.Reads);

        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 1);
        _sessions.HoldReads = true;
        _sessions.Sessions = [Session(Spotify, 0, "Two", MediaPlaybackState.Paused)];
        for (var i = 0; i < 5; i++)
        {
            _sessions.RaiseChanged();
        }
        _ui.PumpUntil(() => _sessions.Reads == 2);
        _ui.PumpFor(100);
        // Five changes during one read make one read more, not five.
        Assert.Equal(2, _sessions.Reads);
        _sessions.ReleaseRead();
        _ui.PumpUntil(() => _sessions.Reads == 3);
        _sessions.ReleaseRead();
        _ui.PumpUntil(() => _fed.Count == 3);
        Assert.Equal("Two", _fed[^1][0].Title);
        Assert.Equal(TrackFlags.None, _fed[^1][0].Flags);
    }

    [Fact]
    public void ACommandAfterTheHideStillReachesItsSession()
    {
        _sessions.Sessions = [Session(Edge, 0, "Tab", MediaPlaybackState.Playing), Session(Spotify, 0, "Song", MediaPlaybackState.Paused)];
        var feed = Feed();
        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 1);
        var token = _fed[0][1].Token;
        feed.ScopeChanged(SearchScope.Root);

        string? line = "unset";
        feed.Perform(token, MediaCommand.Toggle, l => line = l);
        _ui.PumpUntil(() => line != "unset");
        Assert.Null(line);
        Assert.True(_sessions.Sent.TryDequeue(out var sent));
        Assert.Equal((new MediaTarget(Spotify, 0), MediaCommand.Toggle), (sent.Target!.Value, sent.Command));
        Assert.Empty(_keys);
    }

    [Theory]
    [InlineData(MediaSendOutcome.Sent, null, 0)]
    [InlineData(MediaSendOutcome.Gone, null, 1)]
    [InlineData(MediaSendOutcome.Refused, NowPlayingFeed.RefusedLine, 0)]
    public void CommandOutcomes(MediaSendOutcome outcome, string? expected, int keys)
    {
        _sessions.Sessions = [Session(Spotify, 0, "Song", MediaPlaybackState.Playing)];
        var feed = Feed();
        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 1);
        _sessions.Outcome = outcome;

        string? line = "unset";
        feed.Perform(_fed[0][0].Token, MediaCommand.Next, l => line = l);
        _ui.PumpUntil(() => line != "unset");
        Assert.Equal(expected, line);
        Assert.Equal(keys, _keys.Count);
        Assert.All(_keys, k => Assert.Equal("next_track", k));
    }

    [Fact]
    public void AnUnknownTokenFallsBackToTheMediaKey()
    {
        var feed = Feed();
        string? line = "unset";
        feed.Perform("deadbeef.0", MediaCommand.Previous, l => line = l);
        Assert.Null(line);
        Assert.Equal(["previous_track"], _keys);
        Assert.Empty(_sessions.Sent);
    }

    [Fact]
    public void ARecordingLaunchNeverReachesAPlayer()
    {
        var feed = Feed(record: true);
        string? line = "unset";
        feed.Perform("deadbeef.0", MediaCommand.Toggle, l => line = l);
        feed.Perform("deadbeef.0", MediaCommand.Next, _ => { });
        Assert.Null(line);
        Assert.Equal(["app_object toggle_playback items=1", "app_object next_track items=1"], _recorded);
        Assert.Empty(_sessions.Sent);
        Assert.Empty(_keys);
    }

    [Fact]
    public async Task PluginCommandUsesTheCurrentSessionThenTheMediaKey()
    {
        var feed = Feed();
        Assert.True(await feed.CommandCurrentAsync(MediaCommand.Toggle));
        Assert.True(_sessions.Sent.TryDequeue(out var sent));
        Assert.Null(sent.Target);
        Assert.Empty(_keys);

        _sessions.Outcome = MediaSendOutcome.Refused;
        Assert.False(await feed.CommandCurrentAsync(MediaCommand.Next));

        _sessions.Outcome = MediaSendOutcome.Gone;
        Assert.True(await feed.CommandCurrentAsync(MediaCommand.Previous));
        _ui.PumpUntil(() => _keys.Count == 1);
        Assert.Equal("previous_track", _keys[0]);
    }

    [Fact]
    public async Task PluginReadGetsThePlayingSessionOverAPausedCurrentOne()
    {
        var feed = Feed();
        Assert.Null(await feed.CurrentAsync());

        // As on the Mac, a playing track wins over the system's current session while that one is paused.
        _sessions.Sessions = [Session(Edge, 0, "Tab", MediaPlaybackState.Playing), Session(Spotify, 0, "Song", MediaPlaybackState.Paused, current: true)];
        var pending = feed.CurrentAsync();
        _ui.PumpUntil(() => pending.IsCompleted);
        var info = await pending;
        Assert.Equal(new NowPlayingInfo("Tab", "Artist", "Album", "MSEdge", true), info);

        // A stopped current session is nothing playing; a playing one elsewhere is read instead.
        _sessions.Sessions = [Session(Spotify, 0, "Old", MediaPlaybackState.Stopped, current: true)];
        Assert.Null(await feed.CurrentAsync());
        _sessions.Sessions = [Session(Spotify, 0, "Old", MediaPlaybackState.Stopped, current: true), Session(Edge, 0, "Tab", MediaPlaybackState.Playing)];
        pending = feed.CurrentAsync();
        _ui.PumpUntil(() => pending.IsCompleted);
        Assert.Equal("Tab", (await pending)!.Title);

        // Once the UI thread takes no more work the name still comes, from the AUMID.
        _ui.Quitting = true;
        _sessions.Sessions = [Session(Music, 0, "Song", MediaPlaybackState.Playing, current: true)];
        Assert.Equal("ZuneMusic", (await feed.CurrentAsync())!.AppName);
    }

    [Fact]
    public void NowPlayingJsonHasTheMacShape()
    {
        Assert.Equal("""{"playing":null}""", PluginHostCallHandler.NowPlayingJson(null));
        Assert.Equal(
            """{"playing":{"title":"Song","artist":"Artist","album":"Album","appName":"Spotify","isPlaying":true}}""",
            PluginHostCallHandler.NowPlayingJson(new NowPlayingInfo("Song", "Artist", "Album", "Spotify", true)));
    }

    [Fact]
    public async Task LiveNowPlayingGetUsesThePlatformAndNullWithoutIt()
    {
        var replies = new ConcurrentQueue<(ulong Id, PluginHostReplyStatus Status, string Payload)>();
        var handler = new PluginHostCallHandler((id, status, payload) => replies.Enqueue((id, status, payload)), recordMode: false,
            platform: new PluginHostCallPlatform { GetNowPlaying = () => Task.FromResult<NowPlayingInfo?>(new("T", "A", "B", "App", true)) });
        var bare = new PluginHostCallHandler((id, status, payload) => replies.Enqueue((id, status, payload)), recordMode: false);
        var failing = new PluginHostCallHandler((id, status, payload) => replies.Enqueue((id, status, payload)), recordMode: false,
            platform: new PluginHostCallPlatform { GetNowPlaying = () => Task.FromException<NowPlayingInfo?>(new InvalidOperationException()) });

        handler.Handle(new PluginHostCallEvent(1, PluginHostOp.NowPlayingGet, "test/p", "{}"));
        bare.Handle(new PluginHostCallEvent(2, PluginHostOp.NowPlayingGet, "test/p", "{}"));
        failing.Handle(new PluginHostCallEvent(3, PluginHostOp.NowPlayingGet, "test/p", "{}"));
        await WaitFor(() => replies.Count == 3);
        await Task.Delay(50, TestContext.Current.CancellationToken);

        var byId = replies.ToDictionary(r => r.Id);
        Assert.Equal(3, byId.Count);
        Assert.Equal(PluginHostReplyStatus.Ok, byId[1].Status);
        Assert.Contains("\"title\":\"T\"", byId[1].Payload, StringComparison.Ordinal);
        Assert.Contains("\"isPlaying\":true", byId[1].Payload, StringComparison.Ordinal);
        Assert.Equal((PluginHostReplyStatus.Ok, """{"playing":null}"""), (byId[2].Status, byId[2].Payload));
        Assert.Equal(PluginHostReplyStatus.Error, byId[3].Status);
    }

    [Fact]
    public async Task LiveNowPlayingCommandGoesToTheSessionSeam()
    {
        var replies = new ConcurrentQueue<(ulong Id, PluginHostReplyStatus Status, string Payload)>();
        var sent = new ConcurrentQueue<MediaCommand>();
        var keys = new ConcurrentQueue<string>();
        var handler = new PluginHostCallHandler((id, status, payload) => replies.Enqueue((id, status, payload)), recordMode: false,
            platform: new PluginHostCallPlatform
            {
                NowPlayingCommand = c =>
                {
                    sent.Enqueue(c);
                    return Task.FromResult(c != MediaCommand.Previous);
                },
                SendMediaCommand = k =>
                {
                    keys.Enqueue(k);
                    return true;
                },
            });

        handler.Handle(new PluginHostCallEvent(1, PluginHostOp.NowPlayingCommand, "test/p", """{"command":"playPause"}"""));
        handler.Handle(new PluginHostCallEvent(2, PluginHostOp.NowPlayingCommand, "test/p", """{"command":"previous"}"""));
        handler.Handle(new PluginHostCallEvent(3, PluginHostOp.NowPlayingCommand, "test/p", """{"command":"shuffle"}"""));
        await WaitFor(() => replies.Count == 3);

        var byId = replies.ToDictionary(r => r.Id, r => r.Status);
        Assert.Equal(PluginHostReplyStatus.Ok, byId[1]);
        Assert.Equal(PluginHostReplyStatus.Error, byId[2]);
        Assert.Equal(PluginHostReplyStatus.Unavailable, byId[3]);
        Assert.Equal([MediaCommand.Toggle, MediaCommand.Previous], sent.Order());
        Assert.Empty(keys);
    }

    [Fact]
    public void RecordModeStillAnswersNullForNowPlaying()
    {
        var replies = new List<string>();
        var handler = new PluginHostCallHandler((_, _, payload) => replies.Add(payload), recordMode: true,
            platform: new PluginHostCallPlatform { GetNowPlaying = () => throw new InvalidOperationException("never read in a recording") });
        handler.Handle(new PluginHostCallEvent(1, PluginHostOp.NowPlayingGet, "test/p", "{}"));
        Assert.Equal(["""{"playing":null}"""], replies);
    }

    [Fact]
    public void TogglePlaybackHidesThenGoesToThePerformerWithItsToken()
    {
        var host = new FakeActionHost();
        var performers = new TrackPerformers(host.Calls);
        new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers())
            .Perform(new FlashAction(FlashActionKind.TogglePlayback, "1a2b3c4d.0"), ActionOrigin.Panel);
        Assert.Equal(["hide", "toggle 1a2b3c4d.0"], host.Calls);
    }

    [Fact]
    public void NextPreviousAndShowEntriesRunOnTheRowsToken()
    {
        var core = new FakeCore { RowKeys = _ => "now_playing:1a2b3c4d.0" };
        var next = Entries.Other(RowActionKind.NextTrack, "Next");
        var previous = Entries.Other(RowActionKind.PreviousTrack, "Previous");
        var show = Entries.Other(RowActionKind.ShowTrackInApp, "Show in Spotify");
        core.RowActionsAnswer = (_, _, _) => [next, previous, show];
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.TextChanged("x");
        session.OnResults(new FakeBlock(1, 1, [("Song", RecordKinds.App)]));
        var host = new TrackRowHost();
        var runner = new RowActionRunner(core, session, host);

        runner.Run(next);
        runner.Run(previous);
        runner.Run(show);
        Assert.Equal(["close", "Next 1a2b3c4d.0", "close", "Previous 1a2b3c4d.0", "close", "show 1a2b3c4d.0"], host.Calls);
        Assert.Empty(core.Activated);
    }

    [Fact]
    public void TheSessionsOwnChangesOpenAndCloseTheFeed()
    {
        _sessions.Sessions = [Session(Spotify, 0, "Song", MediaPlaybackState.Playing)];
        var feed = Feed();
        var session = new SearchSession(new FakeCore(), new FakeTimers(), _ => { });
        session.Changed += () => feed.ScopeChanged(session.Scope);

        session.EnterScope(SearchScope.NowPlaying);
        Assert.True(feed.IsOpen);
        _ui.PumpUntil(() => _fed.Count == 1);
        session.LeaveScope();
        Assert.False(feed.IsOpen);
        Assert.Empty(_fed[^1]);

        session.EnterScope(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 3);
        Assert.True(session.Escape());
        Assert.False(feed.IsOpen);

        session.EnterScope(SearchScope.NowPlaying);
        _ui.PumpUntil(() => _fed.Count == 5);
        // Every hide clears the session.
        session.Clear();
        Assert.False(feed.IsOpen);
        Assert.Empty(_fed[^1]);
        Assert.Equal([true, false, true, false, true, false], _sessions.Watched);
    }

    [Fact]
    public void TheRealCoreTakesTheFullestSnapshot()
    {
        using var scratch = new Scratch("now-playing-feed");
        using var events = new EventQueue();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = events.Add, Features = CoreFeatures.NowPlaying });
        var huge = string.Concat(Enumerable.Repeat("\U0001F3B5\u00e9", 2000));
        var sessions = Enumerable.Range(0, 24)
            .Select(i => new MediaSessionInfo(huge, i, huge + "\0", huge, huge, i % 2 == 0 ? MediaPlaybackState.Playing : MediaPlaybackState.Paused))
            .ToList();
        var entries = NowPlayingTracks.Build(sessions, _ => huge);
        core.SetNowPlaying([.. entries.Select(e => e.Record)]);

        var queryNo = core.Search("", SearchScope.NowPlaying);
        using (var block = events.Block(queryNo))
        {
            Assert.Equal(NowPlayingTracks.MaxTracks, block.Count);
            var key = core.RowItemKey(block.QueryNo, block.BlockNo, 0);
            Assert.Equal(entries[0].Record.Token, NowPlayingTracks.TokenFromItemKey(key));
            var toggle = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.TogglePlayback, toggle.Kind);
            Assert.Equal(entries[0].Record.Token, toggle.Argument);
            var actions = core.RowActions(block.QueryNo, block.BlockNo, 0);
            Assert.Contains(actions, a => a.Kind == RowActionKind.NextTrack);
            Assert.Contains(actions, a => a.Kind == RowActionKind.ShowTrackInApp);
            Assert.DoesNotContain(actions, a => a.Kind == RowActionKind.FavoriteTrack);
        }
        core.SetNowPlaying([]);
    }

    [GeneratedRegex("^[a-z0-9.]{1,32}$", RegexOptions.CultureInvariant)]
    private static partial Regex TokenShape();

    private static async Task WaitFor(Func<bool> done)
    {
        var limit = DateTime.UtcNow.AddSeconds(5);
        while (!done())
        {
            Assert.True(DateTime.UtcNow < limit, "no reply within five seconds");
            await Task.Delay(10, TestContext.Current.CancellationToken);
        }
    }

    private sealed class TrackPerformers(List<string> calls) : IActionPerformers
    {
        public void TogglePlayback(string token, Action<string?> done)
        {
            calls.Add($"toggle {token}");
            done(null);
        }

        public void OpenApp(string id) => calls.Add("open-app");

        public string? OpenFile(string path) => null;

        public string? RevealFile(string path) => null;

        public bool OpenUrl(Uri url) => true;

        public void CopyText(string text, Action<string?> done) => done(null);

        public void CopyConcealed(string text, Action<string?> done) => done(null);

        public void PasteText(string text, Action<string?> done) => done(null);

        public void PasteCalcResult(string text, Action<string?> done) => done(null);

        public void PasteClip(string id, Action<string?> done) => done(null);

        public void CopyClip(string id, Action<string?> done) => done(null);

        public void OpenSettings()
        {
        }

        public void ShowWhatsNew()
        {
        }

        public void Quit()
        {
        }

        public void ReloadApps()
        {
        }
    }

    private sealed class TrackRowHost : IRowActionHost
    {
        public List<string> Calls { get; } = [];

        public void ClosePanel() => Calls.Add("close");

        public void CopyName(string title) => Calls.Add("copy");

        public void OpenSettingsAt(SettingsTarget target) => Calls.Add("settings");

        public void DismissWhatsNew() => Calls.Add("dismiss");

        public void SetActionStatus(string? line) => Calls.Add($"status {line}");

        public void PerformTrack(MediaCommand command, string token) => Calls.Add($"{command} {token}");

        public void ShowTrackInApp(string token) => Calls.Add($"show {token}");
    }
}
