using System.Net;
using System.Text;
using Flash.Core;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>A lyrics source the tests script: every lookup is recorded and answers the set result.</summary>
internal sealed class FakeLyrics : ILyricsSource
{
    public List<LyricsQuery> Queries { get; } = [];

    public LyricsLookup Answer { get; set; } = LyricsLookup.Miss;

    public Task<LyricsLookup> LoadAsync(LyricsQuery query, CancellationToken cancel)
    {
        lock (Queries)
        {
            Queries.Add(query);
        }
        return Task.FromResult(Answer);
    }
}

/// <summary>An HTTP handler that answers by path from a script and records every request.</summary>
internal sealed class ScriptedHttp : HttpMessageHandler
{
    public Dictionary<string, (HttpStatusCode Status, string Body)> Routes { get; } = new(StringComparer.Ordinal);

    public List<Uri> Requests { get; } = [];

    public List<string> Agents { get; } = [];

    public bool Fail { get; set; }

    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
    {
        Requests.Add(request.RequestUri!);
        Agents.Add(request.Headers.UserAgent.ToString());
        if (Fail)
        {
            throw new HttpRequestException("offline");
        }
        var (status, body) = Routes.GetValueOrDefault(request.RequestUri!.AbsolutePath, (HttpStatusCode.NotFound, "{}"));
        return Task.FromResult(new HttpResponseMessage(status) { Content = new StringContent(body, Encoding.UTF8, "application/json") });
    }
}

public sealed class MediaControllerTests
{
    private static readonly DateTimeOffset _t0 = new(2026, 12, 10, 12, 0, 0, TimeSpan.Zero);

    private const string Spotify = "Spotify.exe";
    private const string Edge = "MSEdge";

    private readonly FakeMediaSessions _sessions = new();
    private readonly FakeUi _ui = new();
    private readonly FakeLyrics _lyrics = new();
    private readonly MemoryStore _store = new();

    private static MediaTimeline Timeline(double positionSeconds, double durationSeconds, bool canSeek = true) =>
        new(TimeSpan.FromSeconds(positionSeconds), TimeSpan.FromSeconds(durationSeconds), _t0, canSeek);

    private static MediaSessionInfo Session(string app, string title, MediaPlaybackState state, MediaTimeline? timeline = null, string artist = "Artist", string album = "Album") =>
        new(app, 0, title, artist, album, state, Timeline: timeline);

    private static IReadOnlyList<NowPlayingEntry> Entries(params MediaSessionInfo[] sessions) =>
        NowPlayingTracks.Build(sessions, id => id == Spotify ? "Spotify" : "Edge");

    private MediaControllerModel Model() => new(_lyrics, new MediaPreferences(_store), _ui.Post);

    [Fact]
    public void ClockRunsFromThePublishedSnapshotAndStopsAtTheEnd()
    {
        var clock = new PlaybackClock();
        clock.Anchor(Timeline(10, 200), playing: true);

        Assert.Equal(TimeSpan.FromSeconds(10), clock.PositionAt(_t0));
        Assert.Equal(TimeSpan.FromSeconds(15), clock.PositionAt(_t0.AddSeconds(5)));
        Assert.Equal(TimeSpan.FromSeconds(200), clock.PositionAt(_t0.AddHours(1)));
        Assert.Equal(0.05, clock.FractionAt(_t0), 6);
        Assert.True(clock.CanSeek);
    }

    [Fact]
    public void PausedClockHoldsItsPosition()
    {
        var clock = new PlaybackClock();
        clock.Anchor(Timeline(42, 200), playing: false);

        Assert.Equal(TimeSpan.FromSeconds(42), clock.PositionAt(_t0.AddMinutes(3)));
    }

    [Fact]
    public void NoTimelineMeansNoScrubberAndNoSeek()
    {
        var clock = new PlaybackClock();
        clock.Anchor(null, playing: true);

        Assert.False(clock.HasDuration);
        Assert.False(clock.CanSeek);
        Assert.Equal(TimeSpan.Zero, clock.PositionAt(_t0.AddSeconds(30)));
        Assert.Equal(0, clock.FractionAt(_t0));
    }

    [Fact]
    public void SeekWithoutLengthOrRightIsRefused()
    {
        var clock = new PlaybackClock();
        clock.Anchor(Timeline(0, 0), playing: true);
        Assert.False(clock.CanSeek);
        clock.Anchor(Timeline(0, 100, canSeek: false), playing: true);
        Assert.False(clock.CanSeek);
    }

    [Fact]
    public void MoveToJumpsAndClamps()
    {
        var clock = new PlaybackClock();
        clock.Anchor(Timeline(0, 100), playing: true);
        clock.MoveTo(TimeSpan.FromSeconds(60), _t0.AddSeconds(30));

        Assert.Equal(TimeSpan.FromSeconds(62), clock.PositionAt(_t0.AddSeconds(32)));
        clock.MoveTo(TimeSpan.FromSeconds(-5), _t0);
        Assert.Equal(TimeSpan.Zero, clock.PositionAt(_t0));
        Assert.Equal(TimeSpan.FromSeconds(100), clock.PositionOf(1.5));
        Assert.Equal(TimeSpan.FromSeconds(25), clock.PositionOf(0.25));
    }

    [Theory]
    [InlineData(0, "0:00")]
    [InlineData(5.9, "0:05")]
    [InlineData(65, "1:05")]
    [InlineData(4502, "75:02")]
    [InlineData(-3, "0:00")]
    public void ClockFormatsAsMinutesAndSeconds(double seconds, string expected) =>
        Assert.Equal(expected, PlaybackClock.Format(TimeSpan.FromSeconds(seconds)));

    [Fact]
    public void LrcParsesInTimeOrderAndSkipsTagsAndEmptyLines()
    {
        var lines = SyncedLyrics.Parse("[ar:Someone]\n[00:12.50] Second\r\n[00:01.00]First\n[00:30.00]\nno stamp\n[01:02.25][00:20.00] Chorus\n");

        Assert.Equal(
            [
                new LyricLine(TimeSpan.FromSeconds(1), "First"),
                new LyricLine(TimeSpan.FromSeconds(12.5), "Second"),
                new LyricLine(TimeSpan.FromSeconds(20), "Chorus"),
                new LyricLine(TimeSpan.FromSeconds(62.25), "Chorus"),
            ],
            lines);
        Assert.Empty(SyncedLyrics.Parse(null));
        Assert.Empty(SyncedLyrics.Parse("just words"));
    }

    [Fact]
    public void ActiveLineLeadsTheVoiceSlightly()
    {
        var lines = SyncedLyrics.Parse("[00:05.00]a\n[00:10.00]b\n[00:15.00]c");

        Assert.Equal(0, SyncedLyrics.ActiveIndex(lines, TimeSpan.Zero));
        Assert.Equal(0, SyncedLyrics.ActiveIndex(lines, TimeSpan.FromSeconds(9.6)));
        Assert.Equal(1, SyncedLyrics.ActiveIndex(lines, TimeSpan.FromSeconds(9.7)));
        Assert.Equal(2, SyncedLyrics.ActiveIndex(lines, TimeSpan.FromMinutes(9)));
        Assert.Equal(-1, SyncedLyrics.ActiveIndex([], TimeSpan.Zero));
    }

    [Fact]
    public void SourceAnswerPrefersSyncedThenPlainThenInstrumental()
    {
        Assert.Equal(LyricsKind.Synced, SyncedLyrics.From("[00:01.00]x", "plain", instrumental: true)!.Kind);
        Assert.Equal(LyricsResult.Plain("plain"), SyncedLyrics.From("   ", "  plain \n", instrumental: true));
        Assert.Same(LyricsResult.Instrumental, SyncedLyrics.From(null, null, instrumental: true));
        Assert.Null(SyncedLyrics.From(null, " ", instrumental: false));
    }

    [Fact]
    public void ExactLookupNamesTheTrackAndRoundsTheLength()
    {
        var uri = LrcLibLyrics.ExactUri(new LyricsQuery("Song & Dance", "A/B", "", TimeSpan.FromSeconds(181.6)));

        Assert.Equal("https://lrclib.net/api/get?track_name=Song%20%26%20Dance&artist_name=A%2FB&duration=182", uri.AbsoluteUri);
        Assert.Equal(
            "https://lrclib.net/api/search?q=A%2FB%20Song%20%26%20Dance",
            LrcLibLyrics.SearchUri(new LyricsQuery("Song & Dance", "A/B", "", TimeSpan.Zero)).AbsoluteUri);
        Assert.Contains("album_name=Album", LrcLibLyrics.ExactUri(new LyricsQuery("t", "a", "Album", TimeSpan.Zero)).Query, StringComparison.Ordinal);
    }

    [Fact]
    public async Task ExactHitReturnsSyncedLines()
    {
        var http = new ScriptedHttp();
        http.Routes["/api/get"] = (HttpStatusCode.OK, """{"instrumental":false,"syncedLyrics":"[00:01.00]Hello","plainLyrics":"Hello"}""");
        using var source = new LrcLibLyrics("1.2.3", http);

        var answer = await source.LoadAsync(new LyricsQuery("Song", "Artist", "Album", TimeSpan.FromSeconds(100)), CancellationToken.None);

        Assert.Equal(LyricsOutcome.Found, answer.Outcome);
        Assert.Equal(LyricsKind.Synced, answer.Lyrics.Kind);
        Assert.Equal([new LyricLine(TimeSpan.FromSeconds(1), "Hello")], answer.Lyrics.Lines);
        Assert.Single(http.Requests);
        Assert.Equal(["FlashLauncher/1.2.3 (https://github.com/emresimseeek/flash-launcher)"], http.Agents);
    }

    [Fact]
    public async Task MissFallsBackToTheFirstSearchRecordWithLyrics()
    {
        var http = new ScriptedHttp();
        http.Routes["/api/search"] = (HttpStatusCode.OK, """[{"instrumental":false,"syncedLyrics":null,"plainLyrics":null},{"plainLyrics":"Words"}]""");
        using var source = new LrcLibLyrics("1.2.3", http);

        var answer = await source.LoadAsync(new LyricsQuery("Song", "Artist", "", TimeSpan.Zero), CancellationToken.None);

        Assert.Equal(LyricsLookup.Found(LyricsResult.Plain("Words")), answer);
        Assert.Equal(["/api/get", "/api/search"], http.Requests.Select(u => u.AbsolutePath));
    }

    [Fact]
    public async Task MissesAreKeptForTheRun()
    {
        var http = new ScriptedHttp();
        using var source = new LrcLibLyrics("1.2.3", http);
        var query = new LyricsQuery("Song", "Artist", "", TimeSpan.Zero);

        Assert.Same(LyricsLookup.Miss, await source.LoadAsync(query, CancellationToken.None));
        Assert.Same(LyricsLookup.Miss, await source.LoadAsync(query with { Title = "SONG" }, CancellationToken.None));
        Assert.Equal(2, http.Requests.Count);
    }

    [Fact]
    public async Task FailuresAreNotKeptAndNoTitleAsksNothing()
    {
        var http = new ScriptedHttp { Fail = true };
        using var source = new LrcLibLyrics("1.2.3", http);
        var query = new LyricsQuery("Song", "", "", TimeSpan.Zero);

        Assert.Same(LyricsLookup.Failed, await source.LoadAsync(query, CancellationToken.None));
        Assert.Equal(2, http.Requests.Count);
        // Back online, the same track is asked again instead of reading the outage as "no lyrics".
        http.Fail = false;
        http.Routes["/api/get"] = (HttpStatusCode.OK, """{"plainLyrics":"Words"}""");
        Assert.Equal(LyricsLookup.Found(LyricsResult.Plain("Words")), await source.LoadAsync(query, CancellationToken.None));
        Assert.Equal(3, http.Requests.Count);

        Assert.Same(LyricsLookup.Miss, await source.LoadAsync(new LyricsQuery("  ", "Artist", "", TimeSpan.Zero), CancellationToken.None));
        Assert.Equal(3, http.Requests.Count);
    }

    [Fact]
    public async Task ARefusalOrAnOversizedAnswerFails()
    {
        var http = new ScriptedHttp();
        http.Routes["/api/get"] = (HttpStatusCode.TooManyRequests, "{}");
        using var source = new LrcLibLyrics("1.2.3", http);
        var query = new LyricsQuery("Song", "Artist", "", TimeSpan.Zero);

        // The search answered with a miss, but the refused exact lookup might have found the lyrics.
        Assert.Same(LyricsLookup.Failed, await source.LoadAsync(query, CancellationToken.None));

        http.Routes["/api/get"] = (HttpStatusCode.OK, $"{{\"plainLyrics\":\"{new string('a', (int)LrcLibLyrics.MaxResponseBytes)}\"}}");
        Assert.Same(LyricsLookup.Failed, await source.LoadAsync(query, CancellationToken.None));
        Assert.Equal(4, http.Requests.Count);

        // A request the service rejects outright is answered: it reads as a miss and is kept.
        http.Routes["/api/get"] = (HttpStatusCode.BadRequest, "{}");
        Assert.Same(LyricsLookup.Miss, await source.LoadAsync(query, CancellationToken.None));
        Assert.Same(LyricsLookup.Miss, await source.LoadAsync(query, CancellationToken.None));
        Assert.Equal(6, http.Requests.Count);
    }

    [Theory]
    [InlineData(HttpStatusCode.RequestTimeout, true)]
    [InlineData(HttpStatusCode.TooManyRequests, true)]
    [InlineData(HttpStatusCode.ServiceUnavailable, true)]
    [InlineData(HttpStatusCode.BadRequest, false)]
    [InlineData(HttpStatusCode.Forbidden, false)]
    public void OnlyABusyOrFailingServiceIsAFailure(HttpStatusCode status, bool passing) =>
        Assert.Equal(passing, LrcLibLyrics.IsPassing(status));

    [Fact]
    public void BlurKeepsAFlatGreyFlatAndLiftsIt()
    {
        var grey = Image(8, 8, (_, _) => (100, 100, 100, 255));

        var blurred = AmbientBlur.Apply(grey, 3);

        // Grey has no colour to push, so only the lift shows: 100 + 0.08 × 255 = 120.4.
        Assert.All(Chunks(blurred.Pixels), p => Assert.Equal((120, 120, 120, 255), p));
        Assert.All(Chunks(grey.Pixels), p => Assert.Equal((100, 100, 100, 255), p));
    }

    [Fact]
    public void BlurSpreadsAPointEvenlyAndLeavesAlpha()
    {
        var dot = Image(9, 9, (x, y) => x == 4 && y == 4 ? ((byte)255, (byte)255, (byte)255, (byte)255) : ((byte)0, (byte)0, (byte)0, (byte)255));

        var blurred = AmbientBlur.Apply(dot, 2);
        byte At(int x, int y) => blurred.Pixels[((y * 9) + x) * 4];

        Assert.True(At(4, 4) < 255 && At(4, 4) >= At(3, 4) && At(3, 4) > At(0, 0));
        Assert.Equal(At(3, 4), At(5, 4));
        Assert.Equal(At(4, 3), At(4, 5));
        Assert.Equal(At(3, 4), At(4, 3));
        Assert.All(Chunks(blurred.Pixels), p => Assert.Equal(255, p.A));
    }

    [Fact]
    public void BoxRadiusMatchesTheGaussianSpread()
    {
        Assert.Equal(0, AmbientBlur.BoxRadius(0));
        Assert.Equal(1, AmbientBlur.BoxRadius(1));
        Assert.Equal(16, AmbientBlur.BoxRadius(16));
        Assert.Throws<ArgumentException>(() => AmbientBlur.Apply(new BgraImage(2, 2, new byte[3]), 1));
    }

    [Fact]
    public void PreferencesStartOnAndRememberAChange()
    {
        var preferences = new MediaPreferences(_store);
        var changes = 0;
        preferences.Changed += () => changes++;

        Assert.True(preferences.ShowsLyrics);
        Assert.True(preferences.IsTrayEnabled);
        preferences.ShowsLyrics = true;
        preferences.IsTrayEnabled = false;

        Assert.Equal(1, changes);
        Assert.Equal("off", _store.Get(MediaPreferences.TrayEnabledKey));
        Assert.False(new MediaPreferences(_store).IsTrayEnabled);
    }

    [Fact]
    public void BackgroundWatchReadsWithoutFeedingTheCore()
    {
        var fed = new List<IReadOnlyList<TrackRecord>>();
        var feed = new NowPlayingFeed(_sessions, fed.Add, _ => "Spotify", _ui.Post, _ => { });
        _sessions.Sessions = [Session(Spotify, "Song", MediaPlaybackState.Playing)];

        feed.SetBackground(true);
        _ui.PumpUntil(() => feed.Entries.Count == 1);

        Assert.Empty(fed);
        Assert.Equal([true], _sessions.Watched);
        _sessions.Sessions = [];
        _sessions.RaiseChanged();
        _ui.PumpUntil(() => feed.Entries.Count == 0);

        feed.SetBackground(false);
        Assert.Equal([true, false], _sessions.Watched);
    }

    [Fact]
    public void ScopeClosingKeepsTheBackgroundWatch()
    {
        var feed = new NowPlayingFeed(_sessions, _ => { }, _ => "Spotify", _ui.Post, _ => { });
        _sessions.Sessions = [Session(Spotify, "Song", MediaPlaybackState.Playing)];
        feed.SetBackground(true);
        feed.ScopeChanged(SearchScope.NowPlaying);
        feed.ScopeChanged(SearchScope.Root);
        _ui.PumpUntil(() => feed.Entries.Count == 1);

        Assert.Equal([true], _sessions.Watched);
    }

    [Fact]
    public void SeekGoesToTheTokensSessionOrIsRecorded()
    {
        var feed = new NowPlayingFeed(_sessions, _ => { }, _ => "Spotify", _ui.Post, _ => { });
        _sessions.Sessions = [Session(Spotify, "Song", MediaPlaybackState.Playing)];
        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => feed.Entries.Count == 1);
        var token = feed.Entries[0].Record.Token;
        string? line = "pending";

        feed.Seek(token, TimeSpan.FromSeconds(30), l => line = l);
        _ui.PumpUntil(() => line != "pending");
        Assert.Null(line);
        Assert.True(_sessions.Seeks.TryDequeue(out var seek));
        Assert.Equal((new MediaTarget(Spotify, 0), TimeSpan.FromSeconds(30)), seek);

        feed.Seek("gone.0", TimeSpan.Zero, l => line = l);
        Assert.Equal(NowPlayingFeed.RefusedLine, line);

        var recorded = new List<string>();
        var recording = new NowPlayingFeed(_sessions, _ => { }, _ => null, _ui.Post, _ => { }, recorded.Add);
        recording.Seek(token, TimeSpan.FromSeconds(5), _ => { });
        Assert.Equal(["app_object seek items=1"], recorded);
        Assert.Empty(_sessions.Seeks);
    }

    [Fact]
    public async Task ArtIsReadFromTheTokensSession()
    {
        var feed = new NowPlayingFeed(_sessions, _ => { }, _ => "Spotify", _ui.Post, _ => { });
        _sessions.Sessions = [Session(Spotify, "Song", MediaPlaybackState.Playing)];
        _sessions.Art = new byte[] { 1, 2, 3 };
        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => feed.Entries.Count == 1);

        Assert.Equal(new byte[] { 1, 2, 3 }, await feed.ReadArtAsync(feed.Entries[0].Record.Token));
        Assert.Null(await feed.ReadArtAsync("gone.0"));
        Assert.Equal([new MediaTarget(Spotify, 0)], _sessions.ArtReads);
    }

    [Fact]
    public void IdleStageSaysWhatIsGoingOn()
    {
        var model = Model();

        Assert.Equal((MediaTone.Idle, "READING", MediaControllerModel.ReadingTitle), (model.Stage.Tone, model.Stage.Eyebrow, model.Stage.Title));
        model.Update([], reading: false, status: null);
        Assert.Equal(("IDLE", MediaControllerModel.IdleTitle, MediaControllerModel.IdleHint), (model.Stage.Eyebrow, model.Stage.Title, model.Stage.Subtitle));
        Assert.False(model.Stage.HasTrack);
        Assert.Equal(MediaControllerModel.IdleLyricsMessage, model.Lyrics.Message);
        model.Update([], reading: false, status: "Could not read players");
        Assert.Equal("Could not read players", model.Stage.Subtitle);
    }

    [Fact]
    public void TrackStageNamesThePlayerAndTheTrack()
    {
        var model = Model();
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Paused, Timeline(3, 90))), reading: false, status: null);

        var stage = model.Stage;
        Assert.Equal((MediaTone.Paused, "SPOTIFY · PAUSED", "Song", "Artist · Album"), (stage.Tone, stage.Eyebrow, stage.Title, stage.Subtitle));
        Assert.Empty(stage.Players);
        Assert.True(stage.HasTrack);
        Assert.False(stage.IsPlaying);
        Assert.Equal(TimeSpan.FromSeconds(90), model.Clock.Duration);

        model.Update(Entries(Session(Spotify, "", MediaPlaybackState.Playing, artist: "", album: "")), reading: false, status: null);
        Assert.Equal((MediaControllerModel.UnknownTitle, "Spotify"), (model.Stage.Title, model.Stage.Subtitle));
    }

    [Fact]
    public void ShownPlayerStaysAcrossReadsAndTabCycles()
    {
        var model = Model();
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing), Session(Edge, "Video", MediaPlaybackState.Paused)), reading: false, status: null);
        Assert.Equal(["Spotify", "Edge"], model.Stage.Players);

        Assert.True(model.SelectNextPlayer());
        Assert.Equal("Video", model.Selected!.Record.Title);
        // The video starts playing and moves first; the controller keeps showing it.
        model.Update(Entries(Session(Edge, "Video", MediaPlaybackState.Playing), Session(Spotify, "Song", MediaPlaybackState.Paused)), reading: false, status: null);
        Assert.Equal(("Video", 0), (model.Selected!.Record.Title, model.SelectedIndex));
        Assert.True(model.SelectNextPlayer());
        Assert.True(model.SelectNextPlayer());
        Assert.Equal("Video", model.Selected!.Record.Title);

        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Paused)), reading: false, status: null);
        Assert.False(model.SelectNextPlayer());
    }

    [Fact]
    public void LyricsAreLookedUpOncePerTrackAndShownSynced()
    {
        _lyrics.Answer = LyricsLookup.Found(LyricsResult.Synced(SyncedLyrics.Parse("[00:01.00]a\n[00:20.00]b")));
        var model = Model();
        var entries = Entries(Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(25, 100)));

        model.Update(entries, reading: false, status: null);
        Assert.Equal(("LOADING", MediaControllerModel.LoadingMessage), (model.Lyrics.Badge, model.Lyrics.Message));
        _ui.PumpUntil(() => model.Lyrics.IsSynced);
        model.Update(entries, reading: false, status: null);

        Assert.Equal("SYNCED", model.Lyrics.Badge);
        Assert.Equal(1, model.ActiveLine(_t0));
        Assert.Equal([new LyricsQuery("Song", "Artist", "Album", TimeSpan.FromSeconds(100))], _lyrics.Queries);
        Assert.Equal(TimeSpan.FromSeconds(1), model.SeekToLine(0, _t0));
        Assert.Equal(0, model.ActiveLine(_t0));
        Assert.Null(model.SeekToLine(5, _t0));
    }

    [Fact]
    public void HiddenLyricsPaneLooksNothingUpUntilTurnedOn()
    {
        var preferences = new MediaPreferences(_store) { ShowsLyrics = false };
        var model = new MediaControllerModel(_lyrics, preferences, _ui.Post);
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing)), reading: false, status: null);
        Assert.Empty(_lyrics.Queries);
        Assert.False(model.ShowsLyrics);

        model.ToggleLyrics();

        Assert.True(model.ShowsLyrics);
        Assert.Single(_lyrics.Queries);

        // The tray switch is not the lyrics switch; Settings turning lyrics off and on again looks up once more.
        preferences.IsTrayEnabled = false;
        Assert.Single(_lyrics.Queries);
        preferences.ShowsLyrics = false;
        Assert.False(model.ShowsLyrics);
        preferences.ShowsLyrics = true;
        Assert.Equal(2, _lyrics.Queries.Count);
    }

    [Fact]
    public void NoLyricsShowsWhatIsKnown()
    {
        var model = Model();
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(0, 125), album: "")), reading: false, status: null);
        _ui.PumpUntil(() => model.Lyrics.Badge == "INFO");

        Assert.Equal("No lyrics found for this track.\n\nArtist: Artist\nAlbum: —\nDuration: 2:05\nSource: Spotify", model.Lyrics.Message);
    }

    [Theory]
    [InlineData(MediaKeyName.Enter, false, true, MediaKeyIntent.TogglePlay)]
    [InlineData(MediaKeyName.Left, false, true, MediaKeyIntent.Previous)]
    [InlineData(MediaKeyName.Right, false, true, MediaKeyIntent.Next)]
    [InlineData(MediaKeyName.Tab, false, true, MediaKeyIntent.NextPlayer)]
    [InlineData(MediaKeyName.Enter, false, false, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.Left, false, false, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.L, true, false, MediaKeyIntent.ToggleLyrics)]
    [InlineData(MediaKeyName.R, true, true, MediaKeyIntent.Refresh)]
    [InlineData(MediaKeyName.Enter, true, true, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.L, false, true, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.Up, false, true, MediaKeyIntent.PreviousPlayer)]
    [InlineData(MediaKeyName.Down, false, true, MediaKeyIntent.NextPlayer)]
    [InlineData(MediaKeyName.Up, false, false, MediaKeyIntent.PreviousPlayer)]
    [InlineData(MediaKeyName.Down, true, false, MediaKeyIntent.NextPlayer)]
    [InlineData(MediaKeyName.M, true, false, MediaKeyIntent.ToggleMute)]
    [InlineData(MediaKeyName.O, true, true, MediaKeyIntent.ShowInPlayer)]
    [InlineData(MediaKeyName.M, false, true, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.O, false, true, MediaKeyIntent.None)]
    [InlineData(MediaKeyName.B, true, false, MediaKeyIntent.ToggleTrayPlayer)]
    [InlineData(MediaKeyName.B, false, true, MediaKeyIntent.None)]
    public void KeysMapToTheirIntent(MediaKeyName key, bool control, bool fieldEmpty, MediaKeyIntent expected) =>
        Assert.Equal(expected, MediaControllerModel.IntentOf(key, control, fieldEmpty));

    [Fact]
    public void TrayFollowsTheFirstTrackOnlyWhileOn()
    {
        var tray = new NowPlayingTray();
        var entries = Entries(Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(30, 90)));

        Assert.True(tray.Update(enabled: true, entries));
        Assert.Equal(new TrayPlayerView(true, "Song · Artist · Spotify", "Song", "Artist · Album", true), tray.View);
        Assert.Equal("-1:00", tray.Remaining(_t0));
        Assert.False(tray.Update(enabled: true, entries));

        Assert.True(tray.Update(enabled: false, entries));
        Assert.False(tray.View.IsVisible);
        Assert.Null(tray.Track);
        tray.Update(enabled: true, []);
        Assert.False(tray.View.IsVisible);
        Assert.Equal("", tray.Remaining(_t0));
    }

    [Fact]
    public void TrayTipFitsTheNotificationArea()
    {
        Assert.Equal(NowPlayingTray.Fallback, NowPlayingTray.Tip(" ", "", ""));
        Assert.Equal("Song · App", NowPlayingTray.Tip("Song", "", "App"));
        var tip = NowPlayingTray.Tip(new string('a', 200), "Artist", "App");
        Assert.Equal(NowPlayingTray.MaxTipChars, tip.Length);
        Assert.EndsWith("a…", tip, StringComparison.Ordinal);
        var emoji = NowPlayingTray.Tip(new string('a', 125) + "\U0001F3B5\U0001F3B5", "", "");
        Assert.False(char.IsHighSurrogate(emoji[^2]));
    }

    [Fact]
    public void FlyoutSitsOverTheIconInsideTheWorkArea()
    {
        // A taskbar at the bottom: the work area ends at 1040 and the icon sits below it.
        var bottom = new ScreenRect(0, 0, 1920, 1040);
        Assert.Equal((1325, 860), NowPlayingTray.FlyoutAt(1500, 1060, bottom, (350, 160), 20));
        // Near the right edge the flyout stops at the margin instead of leaving the screen.
        Assert.Equal((1550, 860), NowPlayingTray.FlyoutAt(1910, 1060, bottom, (350, 160), 20));
        // A taskbar at the top: the work area starts at 40 and the flyout hangs below it.
        var top = new ScreenRect(0, 40, 1920, 1040);
        Assert.Equal((1325, 60), NowPlayingTray.FlyoutAt(1500, 20, top, (350, 160), 20));
        // A second monitor left of the first keeps its own negative coordinates.
        var left = new ScreenRect(-1280, 0, 1280, 984);
        Assert.Equal((-1260, 804), NowPlayingTray.FlyoutAt(-1270, 1000, left, (350, 160), 20));
    }

    [Fact]
    public void AClickRightAfterTheFlyoutClosedDoesNotReopenIt()
    {
        Assert.False(NowPlayingTray.ClosedByThisClick(null, _t0));
        Assert.True(NowPlayingTray.ClosedByThisClick(_t0, _t0.AddMilliseconds(100)));
        Assert.False(NowPlayingTray.ClosedByThisClick(_t0, _t0 + NowPlayingTray.ReopenGuard));
        Assert.False(NowPlayingTray.ClosedByThisClick(_t0, _t0.AddMilliseconds(-5)));
    }

    [Fact]
    public void AnUnsetTimelineIsNoTimeline()
    {
        var zeroEpoch = DateTimeOffset.FromFileTime(0);
        // A player that registered but never filled its timeline: zero everything, update time at 1601.
        Assert.Null(MediaTimeline.From(new PublishedTimeline(TimeSpan.Zero, TimeSpan.Zero, TimeSpan.Zero, zeroEpoch, true, null)));
        // A real length with an update time that was never set would run the clock centuries ahead.
        Assert.Null(MediaTimeline.From(new PublishedTimeline(TimeSpan.Zero, TimeSpan.FromSeconds(200), TimeSpan.FromSeconds(10), zeroEpoch, true, 1)));
        Assert.Null(MediaTimeline.From(new PublishedTimeline(TimeSpan.FromSeconds(5), TimeSpan.FromSeconds(5), TimeSpan.FromSeconds(5), _t0, true, 1)));

        var stream = MediaTimeline.From(new PublishedTimeline(TimeSpan.Zero, TimeSpan.Zero, TimeSpan.FromSeconds(42), _t0, false, null));
        Assert.Equal(new MediaTimeline(TimeSpan.FromSeconds(42), TimeSpan.Zero, _t0, false, 1), stream);
        var track = MediaTimeline.From(new PublishedTimeline(TimeSpan.FromSeconds(2), TimeSpan.FromSeconds(102), TimeSpan.FromSeconds(12), _t0, true, 0));
        Assert.Equal(new MediaTimeline(TimeSpan.FromSeconds(10), TimeSpan.FromSeconds(100), _t0, true, 1), track);

        var clock = new PlaybackClock();
        clock.Anchor(MediaTimeline.From(new PublishedTimeline(TimeSpan.Zero, TimeSpan.Zero, TimeSpan.Zero, zeroEpoch, true, null)), playing: true);
        Assert.False(clock.IsRunning);
        Assert.Equal(TimeSpan.Zero, clock.PositionAt(_t0));
    }

    [Fact]
    public void ClockWithoutALengthStandsAndOneWithARateRunsAtIt()
    {
        var clock = new PlaybackClock();
        clock.Anchor(new MediaTimeline(TimeSpan.FromSeconds(42), TimeSpan.Zero, _t0, false), playing: true);
        Assert.False(clock.IsRunning);
        Assert.Equal(TimeSpan.FromSeconds(42), clock.PositionAt(_t0.AddSeconds(30)));

        clock.Anchor(new MediaTimeline(TimeSpan.FromSeconds(10), TimeSpan.FromSeconds(200), _t0, true, 1.5), playing: true);
        Assert.Equal(TimeSpan.FromSeconds(25), clock.PositionAt(_t0.AddSeconds(10)));
        clock.MoveTo(TimeSpan.FromSeconds(100), _t0.AddSeconds(10));
        Assert.Equal(TimeSpan.FromSeconds(115), clock.PositionAt(_t0.AddSeconds(20)));
    }

    [Fact]
    public void ALineSeeksOnlyAPlayerThatTakesAPosition()
    {
        _lyrics.Answer = LyricsLookup.Found(LyricsResult.Synced(SyncedLyrics.Parse("[00:01.00]a\n[00:20.00]b")));
        var model = Model();
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(25, 100, canSeek: false))), reading: false, status: null);
        _ui.PumpUntil(() => model.Lyrics.IsSynced);

        Assert.Null(model.SeekToLine(0, _t0));
        Assert.Equal(TimeSpan.FromSeconds(25), model.Clock.PositionAt(_t0));
    }

    [Fact]
    public void AFailedLookupSaysSoAndIsAskedAgainOnRefresh()
    {
        _lyrics.Answer = LyricsLookup.Failed;
        var model = Model();
        var entries = Entries(Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(0, 100)));
        model.Update(entries, reading: false, status: null);
        _ui.PumpUntil(() => model.Lyrics.Message == MediaControllerModel.FailedMessage);

        // A read of the same track does not hammer the service while it is unreachable.
        model.Update(entries, reading: false, status: null);
        Assert.Single(_lyrics.Queries);

        _lyrics.Answer = LyricsLookup.Miss;
        model.RetryLyrics();
        _ui.PumpUntil(() => model.Lyrics.Message.StartsWith("No lyrics found", StringComparison.Ordinal));
        Assert.Equal(2, _lyrics.Queries.Count);
        // A miss is an answer: a refresh does not ask again.
        model.RetryLyrics();
        Assert.Equal(2, _lyrics.Queries.Count);
    }

    [Fact]
    public void PlayersStepBothWaysAndByToken()
    {
        var model = Model();
        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing), Session(Edge, "Video", MediaPlaybackState.Paused)), reading: false, status: null);

        Assert.True(model.SelectPreviousPlayer());
        Assert.Equal("Video", model.Selected!.Record.Title);
        Assert.True(model.SelectToken(NowPlayingTracks.Token(Spotify, 0)));
        Assert.Equal("Song", model.Selected!.Record.Title);
        Assert.False(model.SelectToken(NowPlayingTracks.Token(Spotify, 0)));
        Assert.False(model.SelectToken("gone.0"));
        Assert.True(MediaControllerModel.Holds(MediaKeyName.Up) && MediaControllerModel.Holds(MediaKeyName.Down));
        Assert.False(MediaControllerModel.Holds(MediaKeyName.Tab));

        model.Update(Entries(Session(Spotify, "Song", MediaPlaybackState.Playing)), reading: false, status: null);
        Assert.False(model.SelectPreviousPlayer());
    }

    [Fact]
    public void ThePanelRowFollowsTheShownPlayer()
    {
        var spotify = NowPlayingTracks.Token(Spotify, 0);
        var edge = NowPlayingTracks.Token(Edge, 0);
        string[] keys = [NowPlayingTracks.ItemKeyPrefix + spotify, NowPlayingTracks.ItemKeyPrefix + edge];
        string KeyAt(int row) => keys[row];

        Assert.Equal(1, NowPlayingTracks.RowOf(edge, keys.Length, KeyAt));
        Assert.Equal(-1, NowPlayingTracks.RowOf("gone.0", keys.Length, KeyAt));
        Assert.Equal(new MediaSelectionStep(1, null), MediaControllerModel.Reconcile(edge, 0, keys.Length, KeyAt));
        Assert.Equal(MediaSelectionStep.InStep, MediaControllerModel.Reconcile(edge, 1, keys.Length, KeyAt));
        Assert.Equal(MediaSelectionStep.InStep, MediaControllerModel.Reconcile(edge, 0, 0, KeyAt));

        // Typed text filtered the shown player's row out: the player follows the row the panel kept.
        string[] filtered = [NowPlayingTracks.ItemKeyPrefix + spotify];
        Assert.Equal(new MediaSelectionStep(-1, spotify), MediaControllerModel.Reconcile(edge, 0, filtered.Length, row => filtered[row]));
        Assert.Equal(new MediaSelectionStep(-1, spotify), MediaControllerModel.Reconcile(null, 0, filtered.Length, row => filtered[row]));
    }

    [Fact]
    public void ArtKeyMovesWithAMetadataChangeAndTheHashWithTheBytes()
    {
        var first = Entries(Session(Spotify, "Song", MediaPlaybackState.Playing))[0];
        var later = Entries(Session(Spotify, "Song", MediaPlaybackState.Playing) with { PropertiesStamp = 7 })[0];

        Assert.Equal("", NowPlayingTracks.ArtKey(null));
        Assert.NotEqual(NowPlayingTracks.ArtKey(first), NowPlayingTracks.ArtKey(later));
        Assert.Equal(NowPlayingTracks.ArtHash([1, 2, 3]), NowPlayingTracks.ArtHash([1, 2, 3]));
        Assert.NotEqual(NowPlayingTracks.ArtHash([1, 2, 3]), NowPlayingTracks.ArtHash([1, 2, 4]));
    }

    [Fact]
    public void FeedSaysWhetherItIsReadingAndWhatWentWrong()
    {
        var feed = new NowPlayingFeed(_sessions, _ => { }, _ => "Spotify", _ui.Post, _ => { });
        Assert.True(feed.IsReading);
        Assert.Null(feed.StatusLine);

        feed.ScopeChanged(SearchScope.NowPlaying);
        _ui.PumpUntil(() => feed.EmptyLine == NowPlayingFeed.NothingLine);
        Assert.False(feed.IsReading);
        Assert.Null(feed.StatusLine);

        _sessions.ReadHResult = unchecked((int)0x80070005);
        feed.Refresh();
        _ui.PumpUntil(() => feed.StatusLine is not null);
        Assert.Equal("Could not read players (error 0x80070005)", feed.StatusLine);
        Assert.False(feed.IsReading);
    }

    [Fact]
    public void APositionChangeReadsOnlyTheTimelines()
    {
        var feed = new NowPlayingFeed(_sessions, _ => { }, _ => "Spotify", _ui.Post, _ => { });
        _sessions.Sessions = [Session(Spotify, "Song", MediaPlaybackState.Playing, Timeline(10, 100))];
        feed.SetBackground(true);
        _ui.PumpUntil(() => feed.Entries.Count == 1);
        var reads = _sessions.Reads;
        var updates = 0;
        feed.Updated += () => updates++;

        _sessions.Timelines = [new MediaTimelineRead(new MediaTarget(Spotify, 0), Timeline(40, 100))];
        _sessions.RaiseTimelineChanged();
        _ui.PumpUntil(() => updates == 1);

        Assert.Equal(reads, _sessions.Reads);
        Assert.Equal(1, _sessions.TimelineReads);
        Assert.Equal(TimeSpan.FromSeconds(40), feed.Entries[0].Session.Timeline!.Position);
        Assert.Equal("Song", feed.Entries[0].Record.Title);

        // The same timeline again changes nothing, and a closed feed reads nothing.
        _sessions.RaiseTimelineChanged();
        _ui.PumpFor(100);
        Assert.Equal((1, 2), (updates, _sessions.TimelineReads));
        feed.SetBackground(false);
        _sessions.RaiseTimelineChanged();
        _ui.PumpFor(100);
        Assert.Equal(2, _sessions.TimelineReads);
    }

    private static BgraImage Image(int width, int height, Func<int, int, (byte B, byte G, byte R, byte A)> pixel)
    {
        var bytes = new byte[width * height * 4];
        for (var y = 0; y < height; y++)
        {
            for (var x = 0; x < width; x++)
            {
                var (b, g, r, a) = pixel(x, y);
                var i = ((y * width) + x) * 4;
                (bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]) = (b, g, r, a);
            }
        }
        return new BgraImage(width, height, bytes);
    }

    private static IEnumerable<(int B, int G, int R, int A)> Chunks(byte[] pixels) =>
        pixels.Chunk(4).Select(p => ((int)p[0], (int)p[1], (int)p[2], (int)p[3]));
}
