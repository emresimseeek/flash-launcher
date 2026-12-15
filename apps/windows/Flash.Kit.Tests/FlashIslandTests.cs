using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Display;
using Flash.Kit.NowPlaying;

namespace Flash.Kit.Tests;

public sealed class FlashIslandTests
{
    private static readonly ShellMedia _playing = new(true, true, "Track", "Artist", "Player", "tok.1", "art-1");
    private static readonly ShellTimer _focus = new(true, true, 1_500_000, ShellTimerMode.Focus);
    private static readonly ShellRect _monitor = new(0, 0, 1920, 1080);

    private static ShellInputs On(
        ShellDictationPhase dictation = ShellDictationPhase.Idle,
        ShellTimer timer = default,
        ShellMedia? media = null,
        bool autoHide = true,
        bool gameMode = false,
        bool enabled = true) =>
        new(enabled, autoHide, gameMode, dictation, timer, media ?? ShellMedia.None);

    [Fact]
    public void ActivityPriorityIsDictationThenTimerThenMedia()
    {
        Assert.Equal(IslandActivity.Dictation, On(ShellDictationPhase.Listening, _focus, _playing).Activity);
        Assert.Equal(IslandActivity.Dictation, On(ShellDictationPhase.Transcribing, _focus, _playing).Activity);
        Assert.Equal(IslandActivity.Timer, On(timer: _focus, media: _playing).Activity);
        Assert.Equal(IslandActivity.Media, On(media: _playing).Activity);
        Assert.Equal(IslandActivity.None, On().Activity);
        // A paused track is not a live activity; a paused timer still is.
        Assert.Equal(IslandActivity.None, On(media: _playing with { IsPlaying = false }).Activity);
        Assert.Equal(IslandActivity.Timer, On(timer: _focus with { IsRunning = false }).Activity);
    }

    [Fact]
    public void PriorityOrderMatchesTheEnumOrder()
    {
        Assert.True(IslandActivity.Dictation > IslandActivity.Timer);
        Assert.True(IslandActivity.Timer > IslandActivity.Media);
        Assert.True(IslandActivity.Media > IslandActivity.None);
    }

    [Fact]
    public void OffByDefaultAndHiddenWhenOff()
    {
        Assert.False(DesktopShellSettings.Default.IslandEnabled);
        Assert.False(DesktopShellSettings.Default.IslandAutoHide);
        var model = new IslandModel();
        Assert.False(model.Update(On(ShellDictationPhase.Listening, enabled: false)));
        Assert.False(model.View.Visible);
    }

    [Fact]
    public void IdleHidesWithAutoHideAndRestsAsPillWithout()
    {
        var model = new IslandModel();
        _ = model.Update(On(autoHide: true));
        Assert.False(model.View.Visible);
        Assert.True(model.Update(On(autoHide: false)));
        Assert.True(model.View.Visible);
        Assert.Equal(IslandActivity.None, model.View.Activity);
        Assert.Equal(IslandModel.IdleText, model.View.Primary);
    }

    [Fact]
    public void DictationReadsListeningThenTranscribing()
    {
        var model = new IslandModel();
        _ = model.Update(On(ShellDictationPhase.Listening));
        Assert.Equal(IslandModel.ListeningText, model.View.Primary);
        _ = model.Update(On(ShellDictationPhase.Transcribing));
        Assert.Equal(IslandModel.TranscribingText, model.View.Primary);
    }

    [Fact]
    public void TimerShowsClockModeAndPause()
    {
        var model = new IslandModel();
        _ = model.Update(On(timer: new ShellTimer(true, true, 754_000, ShellTimerMode.Break)));
        Assert.Equal("12:34", model.View.Primary);
        Assert.Equal("Break", model.View.Secondary);
        Assert.False(model.View.IsPaused);
        _ = model.Update(On(timer: new ShellTimer(true, false, 754_000, ShellTimerMode.Break)));
        Assert.True(model.View.IsPaused);
        Assert.Equal("Paused", model.View.Detail);
    }

    [Fact]
    public void MediaShowsTitleArtistAndPlayer()
    {
        var model = new IslandModel();
        _ = model.Update(On(media: _playing));
        Assert.Equal(("Track", "Artist", "Player"), (model.View.Primary, model.View.Secondary, model.View.Detail));
    }

    [Theory]
    [InlineData(0, "00:00")]
    [InlineData(999, "00:00")]
    [InlineData(59_000, "00:59")]
    [InlineData(61_000, "01:01")]
    [InlineData(1_500_000, "25:00")]
    [InlineData(3_661_000, "1:01:01")]
    [InlineData(-5, "00:00")]
    public void ClockFormatsMinutesAndSeconds(long ms, string expected) => Assert.Equal(expected, ShellTimer.Clock(ms));

    [Theory]
    [InlineData(FloatingTimerMode.Countdown, "Focus 25m", ShellTimerMode.Focus)]
    [InlineData(FloatingTimerMode.Countdown, "Deep 45m", ShellTimerMode.Focus)]
    [InlineData(FloatingTimerMode.Countdown, "Sprint 15m", ShellTimerMode.Focus)]
    [InlineData(FloatingTimerMode.Countdown, "Break 5m", ShellTimerMode.Break)]
    [InlineData(FloatingTimerMode.Countdown, "Tea", ShellTimerMode.Timer)]
    [InlineData(FloatingTimerMode.Countdown, null, ShellTimerMode.Timer)]
    [InlineData(FloatingTimerMode.Stopwatch, "Focus 25m", ShellTimerMode.Stopwatch)]
    public void TimerModeComesFromThePreset(FloatingTimerMode mode, string? label, ShellTimerMode expected) =>
        Assert.Equal(expected, ShellTimer.ModeOf(mode, label));

    [Fact]
    public void SnapshotFollowsTheFloatingTimer()
    {
        var model = new FloatingTimerModel();
        Assert.Equal(ShellTimer.None, ShellTimer.From(model));
        model.ConfigureCountdown(300, "Break 5m", 0, autoStart: true);
        var running = ShellTimer.From(model);
        Assert.True(running.IsActive && running.IsRunning);
        Assert.Equal(ShellTimerMode.Break, running.Mode);
        Assert.Equal("05:00", running.Text);
        model.Pause(10_000);
        var paused = ShellTimer.From(model);
        Assert.True(paused.IsActive);
        Assert.False(paused.IsRunning);
        model.Reset();
        Assert.False(ShellTimer.From(model).IsActive);
    }

    [Fact]
    public void ATickInsideOneSecondReadsTheSame()
    {
        var a = new ShellTimer(true, true, 60_900, ShellTimerMode.Timer);
        Assert.True(a.ReadsLike(a with { ShownMs = 60_100 }));
        Assert.False(a.ReadsLike(a with { ShownMs = 59_900 }));
        Assert.False(a.ReadsLike(a with { IsRunning = false }));
    }

    [Fact]
    public void MediaComesFromTheFirstFeedEntry()
    {
        Assert.Equal(ShellMedia.None, ShellMedia.From([]));
        var entries = NowPlayingTracks.Build([new MediaSessionInfo("player.exe", 0, "Song", "Band", "Album", MediaPlaybackState.Playing)], _ => "Player");
        var media = ShellMedia.From(entries);
        Assert.True(media.HasTrack);
        Assert.True(media.IsPlaying);
        Assert.Equal(("Song", "Band", "Player"), (media.Title, media.Artist, media.AppName));
        Assert.NotNull(media.Token);
        Assert.NotEmpty(media.ArtKey);
    }

    [Fact]
    public void HoverExpandsTimerAndMediaButNotDictationOrIdle()
    {
        var model = new IslandModel();
        _ = model.Update(On(timer: _focus));
        Assert.True(model.PointerEntered());
        Assert.True(model.View.Expanded);

        var dictation = new IslandModel();
        _ = dictation.Update(On(ShellDictationPhase.Listening));
        Assert.False(dictation.PointerEntered());
        Assert.False(dictation.View.Expanded);

        var idle = new IslandModel();
        _ = idle.Update(On(autoHide: false));
        _ = idle.PointerEntered();
        Assert.False(idle.View.Expanded);
    }

    [Fact]
    public void LeavingCollapsesOnlyAfterTheGrace()
    {
        var model = new IslandModel();
        _ = model.Update(On(media: _playing));
        _ = model.PointerEntered();
        Assert.Equal(IslandModel.LeaveGraceMs, model.PointerExited(1_000));
        Assert.False(model.Tick(1_000 + IslandModel.LeaveGraceMs - 1));
        Assert.True(model.View.Expanded);
        Assert.True(model.Tick(1_000 + IslandModel.LeaveGraceMs));
        Assert.False(model.View.Expanded);
        Assert.Null(model.CollapseDue);
    }

    [Fact]
    public void ComingBackWithinTheGraceKeepsItExpanded()
    {
        var model = new IslandModel();
        _ = model.Update(On(timer: _focus));
        _ = model.PointerEntered();
        _ = model.PointerExited(0);
        // The pointer moves from the pill onto a button: back before the grace ends.
        _ = model.PointerEntered();
        Assert.False(model.Tick(IslandModel.LeaveGraceMs * 2));
        Assert.True(model.View.Expanded);
    }

    [Fact]
    public void LeavingACollapsedIslandSchedulesNothing()
    {
        var model = new IslandModel();
        _ = model.Update(On(ShellDictationPhase.Listening));
        _ = model.PointerEntered();
        Assert.Null(model.PointerExited(0));
    }

    [Fact]
    public void AnActivityWithoutControlsCollapsesAtOnce()
    {
        var model = new IslandModel();
        _ = model.Update(On(timer: _focus));
        _ = model.PointerEntered();
        Assert.True(model.Update(On(ShellDictationPhase.Listening, _focus)));
        Assert.False(model.View.Expanded);
        Assert.Equal(IslandActivity.Dictation, model.View.Activity);
    }

    [Fact]
    public void GameModeHidesAndRestoresTheSameActivity()
    {
        var model = new IslandModel();
        _ = model.Update(On(media: _playing));
        _ = model.PointerEntered();
        Assert.True(model.Update(On(media: _playing, gameMode: true)));
        Assert.Equal(IslandView.Hidden, model.View);
        Assert.False(model.IsHovering);
        Assert.True(model.Update(On(media: _playing)));
        Assert.True(model.View.Visible);
        Assert.Equal(IslandActivity.Media, model.View.Activity);
        // It comes back collapsed: the pointer that expanded it is long gone.
        Assert.False(model.View.Expanded);
    }

    [Fact]
    public void GameModeHidesTheRestingPillToo()
    {
        Assert.False(IslandModel.IsVisible(On(autoHide: false, gameMode: true)));
        Assert.True(IslandModel.IsVisible(On(autoHide: false)));
    }

    [Fact]
    public void LogLineCarriesNoTitle()
    {
        var model = new IslandModel();
        _ = model.Update(On(media: _playing with { Title = "Secret Song" }));
        Assert.DoesNotContain("Secret", model.LogLine(), StringComparison.Ordinal);
        Assert.Contains("activity=Media", model.LogLine(), StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.5)]
    [InlineData(2.0)]
    public void IslandSitsCenteredBelowTheTopEdge(double scale)
    {
        var r = ShellLayout.IslandBounds(_monitor, scale, IslandActivity.Media, expanded: false, barShown: false);
        Assert.Equal(ShellLayout.Px(FlashTokens.Media.MenuWidth, scale), r.Width);
        Assert.Equal(ShellLayout.Px(ShellLayout.CompactHeightDip, scale), r.Height);
        Assert.Equal(ShellLayout.Px(ShellLayout.IslandGapDip, scale), r.Y);
        Assert.InRange(r.X + (r.Width / 2) - (_monitor.Width / 2), -1, 1);
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.25)]
    [InlineData(2.0)]
    public void IslandShiftsBelowTheBarSoTheyNeverOverlap(double scale)
    {
        var bar = ShellLayout.BarBounds(_monitor, scale);
        var island = ShellLayout.IslandBounds(_monitor, scale, IslandActivity.Timer, expanded: true, barShown: true);
        Assert.True(island.Y >= bar.Bottom, $"island top {island.Y} above bar bottom {bar.Bottom}");
        var alone = ShellLayout.IslandBounds(_monitor, scale, IslandActivity.Timer, expanded: true, barShown: false);
        Assert.Equal(bar.Height, island.Y - alone.Y);
    }

    [Fact]
    public void IslandOnASecondMonitorUsesItsOrigin()
    {
        var right = new ShellRect(1920, -200, 2560, 1440);
        var r = ShellLayout.IslandBounds(right, 1.5, IslandActivity.None, expanded: false, barShown: false);
        Assert.True(r.X > right.X && r.Right < right.Right);
        Assert.Equal(right.Y + ShellLayout.Px(ShellLayout.IslandGapDip, 1.5), r.Y);
        Assert.Equal(ShellLayout.Px(FlashTokens.Media.ArtworkSize, 1.5), r.Width);
    }

    [Fact]
    public void IslandNeverOutgrowsATinyMonitor()
    {
        var tiny = new ShellRect(0, 0, 200, 40);
        var r = ShellLayout.IslandBounds(tiny, 2.0, IslandActivity.Media, expanded: true, barShown: true);
        Assert.True(r.Width <= tiny.Width);
        Assert.True(r.Bottom <= tiny.Bottom);
        Assert.True(r.Height >= 0);
    }

    [Fact]
    public void ExpandedIsLargerThanCompact()
    {
        var compact = ShellLayout.IslandSizeDip(IslandActivity.Media, expanded: false);
        var open = ShellLayout.IslandSizeDip(IslandActivity.Media, expanded: true);
        Assert.True(open.Width > compact.Width && open.Height > compact.Height);
        // Activities with nothing to reveal never take the expanded size.
        Assert.Equal(ShellLayout.IslandSizeDip(IslandActivity.Dictation, false), ShellLayout.IslandSizeDip(IslandActivity.Dictation, true));
    }

    [Fact]
    public void ResizeAnimationStartsAtTheOldAndEndsAtTheNewBounds()
    {
        var from = new ShellRect(100, 8, 300, 34);
        var to = new ShellRect(80, 8, 400, 88);
        Assert.Equal(from, ShellLayout.Frame(from, to, 0));
        Assert.Equal(to, ShellLayout.Frame(from, to, ShellLayout.AnimationSteps));
        var mid = ShellLayout.Frame(from, to, ShellLayout.AnimationSteps / 2);
        Assert.InRange(mid.Width, from.Width, to.Width);
        Assert.True(ShellLayout.EaseOut(0.5) > 0.5, "ease-out moves most of the way early");
    }

    [Fact]
    public void DictationPillGoesBelowTheShell()
    {
        var area = (0, 0, 1920, 1040);
        var plain = Flash.Kit.Dictation.DictationPill.CapsuleBounds(area, 1.0);
        var inset = Flash.Kit.Dictation.DictationPill.CapsuleBounds(area, 1.0, topInset: 60);
        Assert.Equal(plain.Y + 60, inset.Y);
        var island = ShellLayout.IslandBounds(_monitor, 1.0, IslandActivity.Dictation, false, barShown: true);
        Assert.Equal(island.Bottom, ShellLayout.TopInset(_monitor, 1.0, barShown: true, island));
        Assert.Equal(ShellLayout.BarBounds(_monitor, 1.0).Height, ShellLayout.TopInset(_monitor, 1.0, barShown: true, island: null));
        Assert.Equal(0, ShellLayout.TopInset(_monitor, 1.0, barShown: false, island: null));
    }
}
