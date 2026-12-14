using Flash.Kit.GameMode;
using Flash.Kit.HotKey;

namespace Flash.Kit.Tests;

/// <summary>The Game Mode Guard: the game decision, the observable state, the settings and the hotkey pause gate.</summary>
public sealed class GameModeGuardTests
{
    private sealed class FakeDetector : IGameModeDetector
    {
        public GameModeProbe Now { get; set; } = new(UserNotificationState.AcceptsNotifications, false, "explorer.exe");
        public bool StartWorks { get; set; } = true;
        public int Starts { get; private set; }
        public int Stops { get; private set; }
        public int Probes { get; private set; }
        public bool Disposed { get; private set; }

        public event Action? Changed;

        public bool Start()
        {
            Starts++;
            return StartWorks;
        }

        public void Stop() => Stops++;

        public GameModeProbe Probe()
        {
            Probes++;
            return Now;
        }

        public void Dispose() => Disposed = true;

        public void Raise(GameModeProbe probe)
        {
            Now = probe;
            Changed?.Invoke();
        }
    }

    private static readonly GameModeProbe _d3dGame = new(UserNotificationState.RunningD3DFullScreen, true, "Game.exe");
    private static readonly GameModeProbe _borderlessGame = new(UserNotificationState.Busy, true, "game.exe");
    private static readonly GameModeProbe _desktop = new(UserNotificationState.AcceptsNotifications, false, "explorer.exe");

    [Theory]
    [InlineData(UserNotificationState.RunningD3DFullScreen, false, true)]
    [InlineData(UserNotificationState.RunningD3DFullScreen, true, true)]
    [InlineData(UserNotificationState.Busy, true, true)]
    [InlineData(UserNotificationState.Busy, false, false)]
    [InlineData(UserNotificationState.AcceptsNotifications, true, false)]
    [InlineData(UserNotificationState.PresentationMode, true, false)]
    [InlineData(UserNotificationState.NotPresent, true, false)]
    [InlineData(UserNotificationState.App, true, false)]
    [InlineData(UserNotificationState.Unknown, true, false)]
    public void AGameIsExclusiveDirect3DOrABusyFullscreenForeground(UserNotificationState state, bool fullscreen, bool game) =>
        Assert.Equal(game, GameModeGuard.IsGame(new GameModeProbe(state, fullscreen, "game.exe"), GameModeSettings.Default));

    [Fact]
    public void FlashItselfTheDesktopAndExcludedProcessesAreNeverGames()
    {
        var settings = new GameModeSettings(true, GameModeSettings.ParseExcluded("game, other.EXE"));
        Assert.False(GameModeGuard.IsGame(_d3dGame with { IsOwnOrShell = true }, GameModeSettings.Default));
        Assert.False(GameModeGuard.IsGame(_d3dGame, settings));
        Assert.False(GameModeGuard.IsGame(_borderlessGame with { ForegroundProcess = "OTHER.exe" }, settings));
        Assert.True(GameModeGuard.IsGame(_borderlessGame with { ForegroundProcess = "third.exe" }, settings));
        Assert.False(GameModeGuard.IsGame(_d3dGame, GameModeSettings.Default with { Enabled = false }));
    }

    [Fact]
    public void ExclusionTextIsNormalizedDeduplicatedAndBounded()
    {
        Assert.Equal(["game.exe", "other.exe", "third.exe"], GameModeSettings.ParseExcluded(" Game ;other.EXE,\n\"third.exe\", game.exe , ,"));
        Assert.Empty(GameModeSettings.ParseExcluded("   "));
        Assert.Empty(GameModeSettings.ParseExcluded(@"C:\Games\game.exe, *.exe"));
        var many = string.Join(",", Enumerable.Range(0, 100).Select(i => $"g{i}"));
        Assert.Equal(GameModeSettings.MaxExcluded, GameModeSettings.ParseExcluded(many).Count);
        Assert.Equal("game.exe, other.exe", new GameModeSettings(true, ["game.exe", "other.exe"]).ExcludedText);
    }

    [Fact]
    public void ForegroundChangesDriveTheObservableStateOnlyOnChange()
    {
        var detector = new FakeDetector();
        using var guard = new GameModeGuard(detector, new InMemoryGameModeStore());
        var seen = new List<bool>();
        guard.ActiveChanged += seen.Add;
        guard.Start();
        Assert.Equal(1, detector.Starts);
        Assert.False(guard.IsGameModeActive);

        detector.Raise(_borderlessGame);
        detector.Raise(_d3dGame);
        Assert.True(guard.IsGameModeActive);
        detector.Raise(_desktop);
        Assert.False(guard.IsGameModeActive);
        Assert.Equal([true, false], seen);
    }

    [Fact]
    public void TurningTheGuardOffStopsWatchingAndClearsAnActiveGame()
    {
        var detector = new FakeDetector { Now = _d3dGame };
        var store = new InMemoryGameModeStore();
        using var guard = new GameModeGuard(detector, store);
        guard.Start();
        Assert.True(guard.IsGameModeActive);

        Assert.Equal("Game Mode Guard off", guard.Toggle());
        Assert.False(guard.IsGameModeActive);
        Assert.False(guard.IsWatching);
        Assert.Equal(1, detector.Stops);
        Assert.False(store.Current.Enabled);
        var probes = detector.Probes;
        detector.Raise(_d3dGame);
        Assert.Equal(probes, detector.Probes);
        Assert.False(guard.IsGameModeActive);

        Assert.Equal("Game Mode Guard on", guard.Toggle());
        Assert.True(guard.IsGameModeActive);
        Assert.Equal(2, detector.Starts);
        Assert.Equal(2, store.Saves);
    }

    [Fact]
    public void ASavedOffGuardDoesNotWatchAtStart()
    {
        var detector = new FakeDetector { Now = _d3dGame };
        using var guard = new GameModeGuard(detector, new InMemoryGameModeStore(GameModeSettings.Default with { Enabled = false }));
        guard.Start();
        Assert.Equal(0, detector.Starts);
        Assert.False(guard.IsGameModeActive);
    }

    [Fact]
    public void ADetectorThatCannotWatchNeverReportsAGame()
    {
        var detector = new FakeDetector { Now = _d3dGame, StartWorks = false };
        using var guard = new GameModeGuard(detector, new InMemoryGameModeStore());
        guard.Start();
        Assert.False(guard.IsWatching);
        Assert.False(guard.IsGameModeActive);
    }

    [Fact]
    public void ExcludingTheGameInFrontEndsGameModeAndSavesOnce()
    {
        var detector = new FakeDetector { Now = _d3dGame };
        var store = new InMemoryGameModeStore();
        using var guard = new GameModeGuard(detector, store);
        var settingsChanged = 0;
        guard.SettingsChanged += () => settingsChanged++;
        guard.Start();
        Assert.True(guard.IsGameModeActive);

        guard.SetExcluded("game");
        guard.SetExcluded("GAME.exe");
        Assert.False(guard.IsGameModeActive);
        Assert.Equal(["game.exe"], store.Current.Excluded);
        Assert.Equal(1, store.Saves);
        Assert.Equal(1, settingsChanged);
    }

    [Fact]
    public void DisposeUnhooksStopsAndClearsTheState()
    {
        var detector = new FakeDetector { Now = _d3dGame };
        var guard = new GameModeGuard(detector, new InMemoryGameModeStore());
        var seen = new List<bool>();
        guard.ActiveChanged += seen.Add;
        guard.Start();
        guard.Dispose();
        Assert.True(detector.Disposed);
        Assert.Equal(1, detector.Stops);
        Assert.Equal([true, false], seen);
        detector.Raise(_d3dGame);
        Assert.False(guard.IsGameModeActive);
    }

    [Fact]
    public void LogLineHasCountsOnly()
    {
        var detector = new FakeDetector { Now = _d3dGame };
        using var guard = new GameModeGuard(detector, new InMemoryGameModeStore(new GameModeSettings(true, ["secret.exe"])));
        guard.Start();
        Assert.Equal("game_mode enabled=1 watching=1 active=1 excluded=1", guard.LogLine());
        Assert.DoesNotContain("secret", guard.LogLine(), StringComparison.Ordinal);
    }

    [Fact]
    public void FileStoreRoundTripsAndFallsBackToDefaults()
    {
        var dir = Path.Combine(Path.GetTempPath(), "flash-game-mode-" + Guid.NewGuid().ToString("N"));
        try
        {
            var path = Path.Combine(dir, "game-mode-guard.json");
            var store = new FileGameModeStore(path);
            Assert.Equal(GameModeSettings.Default.Enabled, store.Load().Enabled);
            store.Save(new GameModeSettings(false, ["game.exe", "other.exe"]));
            var loaded = store.Load();
            Assert.False(loaded.Enabled);
            Assert.Equal(["game.exe", "other.exe"], loaded.Excluded);

            File.WriteAllText(path, "{ not json");
            Assert.True(store.Load().Enabled);
            File.WriteAllText(path, """{"excluded":["A", 3, "a.exe", "c:\\x.exe"]}""");
            loaded = store.Load();
            Assert.True(loaded.Enabled);
            Assert.Equal(["a.exe"], loaded.Excluded);
        }
        finally
        {
            if (Directory.Exists(dir))
            {
                Directory.Delete(dir, recursive: true);
            }
        }
    }

    [Fact]
    public void PauseGateHoldsUntilTheLastReasonGoes()
    {
        var pauses = 0;
        var resumes = 0;
        var gate = new HotkeyPauseGate(() => pauses++, () => resumes++);
        gate.Hold(HotkeyPauseGate.GameMode);
        gate.Hold(HotkeyPauseGate.Recorder);
        gate.Hold(HotkeyPauseGate.Recorder);
        Assert.Equal(1, pauses);

        // The recorder finishing mid-game must not bring the hotkeys back.
        gate.Release(HotkeyPauseGate.Recorder);
        Assert.Equal(0, resumes);
        Assert.True(gate.IsPaused);
        Assert.True(gate.Holds(HotkeyPauseGate.GameMode));

        gate.Set(HotkeyPauseGate.GameMode, false);
        gate.Release(HotkeyPauseGate.GameMode);
        Assert.Equal(1, resumes);
        Assert.False(gate.IsPaused);

        gate.Set(HotkeyPauseGate.GameMode, true);
        Assert.Equal(2, pauses);
    }

    [Fact]
    public void GameModeSuppressesHotkeysThroughTheGate()
    {
        var detector = new FakeDetector();
        using var guard = new GameModeGuard(detector, new InMemoryGameModeStore());
        var paused = false;
        var gate = new HotkeyPauseGate(() => paused = true, () => paused = false);
        guard.ActiveChanged += active => gate.Set(HotkeyPauseGate.GameMode, active);
        guard.Start();

        detector.Raise(_d3dGame);
        Assert.True(paused);
        detector.Raise(_desktop);
        Assert.False(paused);
    }
}
