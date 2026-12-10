using System.Collections.Concurrent;
using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.NowPlaying;

namespace Flash.Kit.Tests;

/// <summary>
/// A plugin's <c>nowPlaying.get</c>: the track it picks matches the Mac, and a read or a name lookup that
/// never answers still ends in exactly one reply.
/// </summary>
public sealed partial class NowPlayingTests
{
    [Fact]
    public async Task PluginReadPicksTheFirstPlayingTrackLikeTheMac()
    {
        var feed = Feed();
        _sessions.Sessions =
        [
            Session(Spotify, 0, "Paused current", MediaPlaybackState.Paused, current: true),
            Session(Edge, 0, "First playing", MediaPlaybackState.Playing),
            Session(Music, 0, "Second playing", MediaPlaybackState.Playing),
        ];

        var pending = feed.CurrentAsync();
        _ui.PumpUntil(() => pending.IsCompleted);

        Assert.Equal("First playing", (await pending)!.Title);
    }

    [Fact]
    public async Task PluginReadWithNothingPlayingPicksTheFirstPausedTrack()
    {
        var feed = Feed();
        _sessions.Sessions =
        [
            Session(Edge, 0, "Stopped", MediaPlaybackState.Stopped, current: true),
            Session(Spotify, 0, "First paused", MediaPlaybackState.Paused),
            Session(Music, 0, "Second paused", MediaPlaybackState.Paused),
        ];

        var pending = feed.CurrentAsync();
        _ui.PumpUntil(() => pending.IsCompleted);
        var info = await pending;

        Assert.Equal("First paused", info!.Title);
        Assert.False(info.IsPlaying);
    }

    [Fact]
    public async Task ANameLookupTheUiNeverRunsFallsBackToTheAumid()
    {
        var feed = Feed();
        feed.NameTimeout = TimeSpan.FromMilliseconds(50);
        _sessions.Sessions = [Session(Music, 0, "Song", MediaPlaybackState.Playing)];

        // The posted lookup is never pumped, as when the UI thread is stuck.
        var info = await feed.CurrentAsync().WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.Equal("ZuneMusic", info!.AppName);
    }

    [Fact]
    public async Task AReadThatNeverAnswersStillGetsExactlyOneNullReply()
    {
        var replies = new ConcurrentQueue<(ulong Id, PluginHostReplyStatus Status, string Payload)>();
        var never = new TaskCompletionSource<NowPlayingInfo?>();
        var handler = new PluginHostCallHandler((id, status, payload) => replies.Enqueue((id, status, payload)), recordMode: false,
            platform: new PluginHostCallPlatform { GetNowPlaying = () => never.Task })
        {
            NowPlayingTimeout = TimeSpan.FromMilliseconds(50),
        };

        handler.Handle(new PluginHostCallEvent(7, PluginHostOp.NowPlayingGet, "test/p", "{}"));
        await WaitFor(() => !replies.IsEmpty);
        never.SetResult(new NowPlayingInfo("Late", "A", "B", "App", true));
        await Task.Delay(100, TestContext.Current.CancellationToken);

        var reply = Assert.Single(replies);
        Assert.Equal((7ul, PluginHostReplyStatus.Ok, """{"playing":null}"""), reply);
    }
}
