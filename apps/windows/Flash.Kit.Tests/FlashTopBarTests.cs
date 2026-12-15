using System.Globalization;
using System.Text;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class FlashTopBarTests : IDisposable
{
    private static readonly ShellRect _monitor = new(0, 0, 1920, 1080);
    private static readonly DesktopShellSettings _bar = DesktopShellSettings.Default with { TopBarEnabled = true };
    private static readonly ShellMedia _playing = new(true, true, "Track", "Artist", "Player", "tok.1", "art-1");
    private static readonly ShellTimer _timer = new(true, true, 90_000, ShellTimerMode.Focus);
    private static readonly DateTimeOffset _now = new(2026, 12, 14, 9, 5, 30, TimeSpan.Zero);
    private readonly string _dir;

    public FlashTopBarTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-top-bar-{Guid.NewGuid():N}");
        _ = Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
            // A scanner may still hold a file; the temp folder is cleaned by the system.
        }
    }

    private static TopBarInputs Inputs(
        DesktopShellSettings? settings = null,
        bool gameMode = false,
        string? app = "Editor",
        ShellTimer timer = default,
        ShellMedia? media = null,
        IslandView? island = null,
        ShellStats? stats = null) =>
        new(settings ?? _bar, gameMode, app, timer, media ?? ShellMedia.None, island ?? IslandView.Hidden, new ShellAudio(0.42f, false), stats, _now);

    private static IslandView Showing(IslandActivity activity) => IslandView.Hidden with { Visible = true, Activity = activity };

    // ---- the switches ----

    [Fact]
    public void BarIsOffByDefaultWithEverydayChips()
    {
        var d = DesktopShellSettings.Default;
        Assert.False(d.TopBarEnabled);
        Assert.False(d.TopBarReserveSpace);
        Assert.False(d.TopBarAllMonitors);
        Assert.True(d.ShowAudioChip && d.ShowClockChip && d.ShowBatteryChip);
        Assert.False(d.ShowAiChip || d.ShowTimerChip || d.ShowCalendarChip || d.ShowNetworkChip);
        Assert.False(d.ShowStatsChip);
        Assert.Equal(TopBarView.Hidden, TopBarModel.Build(Inputs(DesktopShellSettings.Default)));
    }

    [Fact]
    public void SettingsRoundTripThroughTheFile()
    {
        var path = Path.Combine(_dir, "desktop-shell.json");
        var store = new FileDesktopShellStore(path);
        Assert.Equal(DesktopShellSettings.Default, store.Load());
        var saved = new DesktopShellSettings
        {
            IslandEnabled = true,
            IslandAutoHide = false,
            TopBarEnabled = true,
            TopBarReserveSpace = true,
            TopBarAllMonitors = true,
            ShowAiChip = false,
            ShowAudioChip = false,
            ShowTimerChip = false,
            ShowStatsChip = true,
            ShowClockChip = false,
        };
        store.Save(saved);
        Assert.Equal(saved, new FileDesktopShellStore(path).Load());
        Assert.False(File.Exists(path + ".tmp"));
    }

    [Theory]
    [InlineData("")]
    [InlineData("not json")]
    [InlineData("[1,2]")]
    [InlineData("{\"island\": \"yes\", \"top_bar\": 1}")]
    public void BrokenFilesFallBackToDefaults(string json) =>
        Assert.Equal(DesktopShellSettings.Default, FileDesktopShellStore.Parse(Encoding.UTF8.GetBytes(json)));

    [Fact]
    public void AMissingFieldKeepsItsDefault()
    {
        var s = FileDesktopShellStore.Parse("{\"island\": true}"u8);
        Assert.True(s.IslandEnabled);
        Assert.False(s.IslandAutoHide);
        Assert.True(s.ShowClockChip);
    }

    [Fact]
    public void SessionTogglesSaveOnceAndRaiseOnce()
    {
        var store = new InMemoryDesktopShellStore();
        var session = new DesktopShellSession(store);
        var raised = 0;
        session.Changed += () => raised++;
        Assert.Equal("Flash Top Bar on", session.ToggleTopBar());
        Assert.Equal("Flash Island on", session.ToggleIsland());
        Assert.Equal("Flash Island off", session.ToggleIsland());
        Assert.Equal((3, 3), (raised, store.Saves));
        session.SetTopBar(true);
        Assert.Equal(3, store.Saves);
        session.SetReserveSpace(true);
        session.SetAllMonitors(true);
        session.SetStatsChip(true);
        Assert.True(store.Settings is { TopBarReserveSpace: true, TopBarAllMonitors: true, ShowStatsChip: true });
        Assert.DoesNotContain("Editor", session.LogLine(), StringComparison.Ordinal);
    }

    // ---- the view ----

    [Fact]
    public void BarNamesTheAppInFrontAndOffersItsMenuItems()
    {
        var view = TopBarModel.Build(Inputs());
        Assert.True(view.Visible);
        Assert.Equal("Editor", view.AppName);
        Assert.True(view.ShowMenuItems);
        var none = TopBarModel.Build(Inputs(app: null));
        Assert.Equal("", none.AppName);
        Assert.False(none.ShowMenuItems);
    }

    [Fact]
    public void MediaChipShowsOnlyWhenTheIslandDoesNotShowTheTrack()
    {
        Assert.True(TopBarModel.Build(Inputs(media: _playing)).ShowMedia);
        Assert.Equal("Track \u00B7 Artist", TopBarModel.Build(Inputs(media: _playing)).MediaText);
        Assert.False(TopBarModel.Build(Inputs(media: _playing, island: Showing(IslandActivity.Media))).ShowMedia);
        // The island is busy with dictation: the bar may show the track.
        Assert.True(TopBarModel.Build(Inputs(media: _playing, island: Showing(IslandActivity.Dictation))).ShowMedia);
        Assert.False(TopBarModel.Build(Inputs(media: _playing with { IsPlaying = false })).ShowMedia);
    }

    [Fact]
    public void TimerChipStepsAsideWhenTheIslandShowsTheTimer()
    {
        var alone = TopBarModel.Build(Inputs(timer: _timer, settings: _bar with { ShowTimerChip = true }));
        Assert.True(alone.ShowTimer);
        Assert.Equal("Focus 01:30", alone.TimerText);
        Assert.False(TopBarModel.Build(Inputs(timer: _timer, settings: _bar with { ShowTimerChip = true }, island: Showing(IslandActivity.Timer))).ShowTimer);
        Assert.False(TopBarModel.Build(Inputs(timer: _timer, settings: _bar with { ShowTimerChip = false })).ShowTimer);
        Assert.False(TopBarModel.Build(Inputs()).ShowTimer);
        Assert.EndsWith("\u2016", TopBarModel.TimerText(_timer with { IsRunning = false }), StringComparison.Ordinal);
    }

    [Fact]
    public void ChipsFollowTheirSwitches()
    {
        var none = _bar with { ShowAiChip = false, ShowAudioChip = false, ShowClockChip = false, ShowStatsChip = false };
        var view = TopBarModel.Build(Inputs(none));
        Assert.False(view.ShowAi || view.ShowAudio || view.ShowClock || view.ShowStats);
        var all = TopBarModel.Build(Inputs(_bar with { ShowAiChip = true, ShowStatsChip = true }, stats: new ShellStats(12.4, 63.6)));
        Assert.True(all.ShowAi && all.ShowAudio && all.ShowClock && all.ShowStats);
        Assert.Equal("CPU 12%  RAM 64%", all.StatsText);
        Assert.Equal("42%", all.Audio.Text);
    }

    [Fact]
    public void AudioChipReadsMutedOrNothingWithoutADevice()
    {
        Assert.Equal("Muted", new ShellAudio(0.5f, true).Text);
        Assert.Equal("", ShellAudio.Unknown.Text);
        Assert.Equal("100%", new ShellAudio(1.4f, false).Text);
    }

    [Fact]
    public void ClockFollowsTheLocale()
    {
        var us = CultureInfo.GetCultureInfo("en-US");
        var tr = CultureInfo.GetCultureInfo("tr-TR");
        Assert.Equal(_now.ToString("t", us), TopBarModel.ClockText(_now, us));
        Assert.Equal("Mon December 14", TopBarModel.DateText(_now, us));
        Assert.StartsWith(tr.DateTimeFormat.GetAbbreviatedDayName(DayOfWeek.Monday), TopBarModel.DateText(_now, tr), StringComparison.Ordinal);
    }

    [Fact]
    public void ClockRedrawsOnTheNextMinute()
    {
        Assert.Equal(TimeSpan.FromSeconds(30), TopBarModel.UntilNextMinute(_now));
        Assert.Equal(TimeSpan.FromMinutes(1), TopBarModel.UntilNextMinute(new DateTimeOffset(2026, 1, 1, 23, 59, 0, TimeSpan.Zero)));
    }

    [Fact]
    public void GameModeHidesTheBarAndReleasesTheReservation()
    {
        var reserve = _bar with { TopBarReserveSpace = true, ShowStatsChip = true };
        Assert.True(TopBarModel.WantsReservation(reserve, gameMode: false));
        Assert.False(TopBarModel.WantsReservation(reserve, gameMode: true));
        Assert.False(TopBarModel.SamplesStats(reserve, gameMode: true));
        Assert.False(TopBarModel.WatchesAudio(reserve, gameMode: true));
        Assert.Equal(TopBarView.Hidden, TopBarModel.Build(Inputs(reserve, gameMode: true)));
        Assert.True(TopBarModel.Build(Inputs(reserve)).Visible);
        Assert.False(TopBarModel.WantsReservation(_bar, gameMode: false));
    }

    [Fact]
    public void StatsSampleGentlyAndOnlyWhileShown()
    {
        Assert.True(TopBarModel.StatsInterval >= TimeSpan.FromSeconds(3));
        Assert.False(TopBarModel.SamplesStats(_bar, gameMode: false));
        Assert.True(TopBarModel.SamplesStats(_bar with { ShowStatsChip = true }, gameMode: false));
        Assert.False(TopBarModel.SamplesStats(_bar with { ShowStatsChip = true, TopBarEnabled = false }, gameMode: false));
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.5)]
    [InlineData(2.0)]
    public void BarSpansTheMonitorTop(double scale)
    {
        var bar = ShellLayout.BarBounds(new ShellRect(-1920, 0, 1920, 1080), scale);
        Assert.Equal((-1920, 0, 1920), (bar.X, bar.Y, bar.Width));
        Assert.Equal(ShellLayout.Px(ShellLayout.BarHeightDip, scale), bar.Height);
    }

    // ---- the app in front ----

    [Fact]
    public void TrackerKeepsTheLastAppAcrossFlashAndShellWindows()
    {
        var tracker = new ForegroundAppTracker(ownProcessId: 7);
        Assert.True(tracker.Foreground(100, "Editor"));
        Assert.False(tracker.Foreground(7, "Flash"));
        Assert.False(tracker.Foreground(200, null));
        Assert.False(tracker.Foreground(0, "Ghost"));
        Assert.Equal("Editor", tracker.AppName);
        Assert.False(tracker.Foreground(101, "Editor"));
        Assert.True(tracker.Foreground(300, " Browser "));
        Assert.Equal(("Browser", 300u), (tracker.AppName, tracker.ProcessId));
    }

    [Theory]
    [InlineData("Paint", "mspaint.exe", "Paint")]
    [InlineData(null, "notepad.exe", "notepad")]
    [InlineData(null, @"C:\Tools\tool.EXE", "tool")]
    [InlineData("  ", "app", "app")]
    [InlineData(null, null, null)]
    public void DisplayNamePrefersTheCatalog(string? catalog, string? exe, string? expected) =>
        Assert.Equal(expected, ForegroundAppTracker.DisplayName(catalog, exe));

    // ---- the screen reservation ----

    [Fact]
    public void ReserveRegistersQueriesSetsAndRecordsTheHandle()
    {
        var shell = new FakeAppBarShell();
        var markers = new InMemoryAppBarMarkers();
        var registry = new AppBarRegistry(shell, markers);
        var placed = registry.Reserve(42, _monitor, 30, 0xC123);
        Assert.Equal(new ShellRect(0, 0, 1920, 30), placed);
        Assert.Equal(["new 42 cb=49443", "query 42 0,0,1920,30", "set 42 0,0,1920,30"], shell.Calls);
        Assert.Equal([42L], markers.Handles);
        Assert.True(registry.IsReserved(42));
    }

    [Fact]
    public void TheShellsAdjustedTopIsKeptAndTheHeightIsTheBars()
    {
        // The taskbar sits on the top edge: the shell pushes the strip down below it.
        var shell = new FakeAppBarShell { Adjust = r => r with { Y = r.Y + 48, Height = r.Height + 10 } };
        var registry = new AppBarRegistry(shell, new InMemoryAppBarMarkers());
        var placed = registry.Reserve(5, _monitor, 30, 1);
        Assert.Equal(new ShellRect(0, 48, 1920, 30), placed);
    }

    [Fact]
    public void ARefusedRegistrationReservesNothing()
    {
        var shell = new FakeAppBarShell { Refuse = true };
        var markers = new InMemoryAppBarMarkers();
        var registry = new AppBarRegistry(shell, markers);
        Assert.Null(registry.Reserve(9, _monitor, 30, 1));
        Assert.Equal(0, registry.Count);
        Assert.Empty(markers.Handles);
        Assert.DoesNotContain(shell.Calls, c => c.StartsWith("set", StringComparison.Ordinal));
    }

    [Fact]
    public void ReservingAgainRepositionsWithoutRegisteringTwice()
    {
        var shell = new FakeAppBarShell();
        var registry = new AppBarRegistry(shell, new InMemoryAppBarMarkers());
        _ = registry.Reserve(42, _monitor, 30, 1);
        _ = registry.Reserve(42, _monitor, 40, 1);
        Assert.Single(shell.Calls, c => c.StartsWith("new", StringComparison.Ordinal));
        Assert.Equal(new ShellRect(0, 0, 1920, 40), registry.Reposition(42));
        Assert.Null(registry.Reposition(99));
    }

    [Fact]
    public void ReleaseIsIdempotentAndClearsTheRecord()
    {
        var shell = new FakeAppBarShell();
        var markers = new InMemoryAppBarMarkers();
        var registry = new AppBarRegistry(shell, markers);
        _ = registry.Reserve(1, _monitor, 30, 1);
        _ = registry.Reserve(2, new ShellRect(1920, 0, 1920, 1080), 30, 1);
        Assert.Equal([1L, 2L], markers.Handles);
        registry.Release(1);
        registry.Release(1);
        Assert.Equal([2L], markers.Handles);
        registry.ReleaseAll();
        registry.ReleaseAll();
        registry.Dispose();
        Assert.Empty(markers.Handles);
        Assert.Equal(["remove 1", "remove 2"], shell.Calls.Where(c => c.StartsWith("remove", StringComparison.Ordinal)));
    }

    [Fact]
    public void EveryExitPathRemovesEachReservationExactlyOnce()
    {
        var shell = new FakeAppBarShell();
        var registry = new AppBarRegistry(shell, new InMemoryAppBarMarkers());
        _ = registry.Reserve(3, _monitor, 30, 1);
        // Switch off, then quit, then process exit, then the unhandled-exception hook: all may run.
        registry.Release(3);
        registry.Dispose();
        registry.ReleaseAll();
        registry.ReleaseAll();
        Assert.Single(shell.Calls, c => c == "remove 3");
    }

    [Fact]
    public void ReleaseAllIsSafeFromManyThreads()
    {
        var shell = new FakeAppBarShell();
        var registry = new AppBarRegistry(shell, new InMemoryAppBarMarkers());
        for (var i = 1; i <= 8; i++)
        {
            _ = registry.Reserve(i, _monitor, 30, 1);
        }
        Parallel.For(0, 16, _ => registry.ReleaseAll());
        Assert.Equal(8, shell.Calls.Count(c => c.StartsWith("remove", StringComparison.Ordinal)));
        Assert.Equal(0, registry.Count);
    }

    [Fact]
    public void AStartAfterACrashRemovesTheRecordedReservations()
    {
        var path = Path.Combine(_dir, "appbars.json");
        var crashed = new AppBarRegistry(new FakeAppBarShell(), new FileAppBarMarkers(path));
        _ = crashed.Reserve(0x1234, _monitor, 30, 1);
        _ = crashed.Reserve(0x5678, _monitor, 30, 1);
        Assert.True(File.Exists(path));
        // The process dies here without releasing; the next start (or --restore-shell) cleans up.
        var shell = new FakeAppBarShell();
        var next = new AppBarRegistry(shell, new FileAppBarMarkers(path));
        Assert.Equal(2, next.CleanupStale());
        Assert.Equal(["remove 4660", "remove 22136"], shell.Calls);
        Assert.False(File.Exists(path));
        Assert.Equal(0, next.CleanupStale());
    }

    [Fact]
    public void CleanupKeepsWhatThisRunHolds()
    {
        var markers = new InMemoryAppBarMarkers();
        markers.Handles.Add(77);
        var shell = new FakeAppBarShell();
        var registry = new AppBarRegistry(shell, markers);
        _ = registry.Reserve(5, _monitor, 30, 1);
        Assert.Equal(1, registry.CleanupStale());
        Assert.Equal([5L], markers.Handles);
        Assert.True(registry.IsReserved(5));
    }

    [Theory]
    [InlineData("")]
    [InlineData("{")]
    [InlineData("{\"appbars\": \"x\"}")]
    [InlineData("{\"appbars\": [0, \"a\", 1.5]}")]
    public void ABrokenRecordReadsAsEmpty(string text)
    {
        var path = Path.Combine(_dir, "broken.json");
        File.WriteAllText(path, text);
        Assert.Empty(new FileAppBarMarkers(path).Load());
    }

    [Fact]
    public void RestoreShellIsReadInEveryLaunch()
    {
        Assert.True(LaunchArguments.Parse("--restore-shell").RestoreShell);
        Assert.True(LaunchArguments.Parse("--data-dir x --restore-shell").RestoreShell);
        Assert.False(LaunchArguments.Parse("").RestoreShell);
    }

    internal sealed class FakeAppBarShell : IAppBarShell
    {
        private readonly object _gate = new();

        public List<string> Calls { get; } = [];

        public bool Refuse { get; init; }

        public Func<ShellRect, ShellRect> Adjust { get; init; } = r => r;

        public bool New(nint window, uint callbackMessage)
        {
            Record($"new {window} cb={callbackMessage}");
            return !Refuse;
        }

        public ShellRect QueryPos(nint window, ShellRect proposal, AppBarEdge edge)
        {
            Record(edge == AppBarEdge.Top ? $"query {window} {Text(proposal)}" : $"query {window} {edge} {Text(proposal)}");
            return Adjust(proposal);
        }

        public ShellRect SetPos(nint window, ShellRect rect, AppBarEdge edge)
        {
            Record(edge == AppBarEdge.Top ? $"set {window} {Text(rect)}" : $"set {window} {edge} {Text(rect)}");
            return rect;
        }

        public void Remove(nint window) => Record($"remove {window}");

        private void Record(string line)
        {
            lock (_gate)
            {
                Calls.Add(line);
            }
        }

        private static string Text(ShellRect r) => $"{r.X},{r.Y},{r.Width},{r.Height}";
    }
}
