using Flash.App.DesktopShell;
using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.DesktopShell;
using Flash.Kit.Dictation;
using Flash.Kit.Launcher;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App;

/// <summary>
/// The desktop shell: Flash Island (a floating pill at the top center that shows dictation, a running timer or the
/// playing track), Flash Top Bar (a thin status bar across the top) and Flash Dock (App.Dock.cs). All are off until the user turns them on,
/// both hide while a fullscreen game is in front, and the bar's optional screen reservation is given back on every
/// way out: the switch, Game Mode, quit, process exit and an unhandled exception, with a record the next start (or
/// <c>--restore-shell</c>) cleans up after a crash. A test launch never shows either surface or reserves the screen.
/// </summary>
public partial class App
{
    private const string DesktopShellFile = "desktop-shell.json";

    /// <summary>The file recording the bar windows that hold a screen reservation.</summary>
    internal const string AppBarMarkersFile = "appbar-reservations.json";

    private DesktopShellSession? _desktopShell;
    private AppBarRegistry? _appBars;
    private FlashIslandController? _island;
    private TopBarController? _topBar;
    private SourceAppResolver? _shellApps;
    private ShellDictationPhase _shellDictation;
    private ShellTimer _shellTimer;
    private ShellMedia _shellMedia = ShellMedia.None;
    private string? _shellArtKey;
    private int _shellArtGeneration;

    /// <summary>The desktop shell switches, for the settings page; null before start.</summary>
    internal DesktopShellSession? DesktopShell => _desktopShell;

    private void StartDesktopShell()
    {
        IDesktopShellStore store = Program.Switches.MemoryStores
            ? new InMemoryDesktopShellStore()
            : new FileDesktopShellStore(Path.Combine(_paths.Data, DesktopShellFile));
        _desktopShell = new DesktopShellSession(store);
        _desktopShell.Changed += OnDesktopShellChanged;
        AppLog.Info(_desktopShell.LogLine());
        if (Program.Switches.IsTestLaunch)
        {
            // The switches work (the commands and the page), but nothing is shown or reserved in a test run.
            return;
        }
        _appBars = new AppBarRegistry(new Win32AppBarShell(), new FileAppBarMarkers(Path.Combine(_paths.Data, AppBarMarkersFile)));
        _ = _appBars.CleanupStale();
        StartDock();
        // The last ways out: whatever ends the process gives the screen strip back first.
        AppDomain.CurrentDomain.ProcessExit += (_, _) => ReleaseShellReservations();
        AppDomain.CurrentDomain.UnhandledException += (_, _) => ReleaseShellReservations();
        if (_gameMode is { } guard)
        {
            guard.ActiveChanged += _ => SyncDesktopShell();
        }
        if (_nowPlaying is { } feed)
        {
            feed.Updated += () => OnShellMediaUpdated(feed);
        }
        SyncDesktopShell();
    }

    /// <summary>Gives every reserved screen strip back; idempotent and safe from any thread.</summary>
    internal void ReleaseShellReservations()
    {
        try
        {
            _appBars?.ReleaseAll();
        }
        catch (Exception e)
        {
            AppLog.Warn($"appbar release failed type={e.GetType().Name}");
        }
        RestoreNativeTaskbar();
    }

    private void ToggleFlashIsland()
    {
        if (_desktopShell is not { } shell)
        {
            ((IActionHost)this).SetActionStatus("Flash Island is not available");
            return;
        }
        ((IActionHost)this).SetActionStatus(shell.ToggleIsland());
    }

    private void ToggleFlashTopBar()
    {
        if (_desktopShell is not { } shell)
        {
            ((IActionHost)this).SetActionStatus("Flash Top Bar is not available");
            return;
        }
        ((IActionHost)this).SetActionStatus(shell.ToggleTopBar());
    }

    private void OnDesktopShellChanged()
    {
        if (_desktopShell is { } shell)
        {
            AppLog.Info(shell.LogLine());
        }
        SyncDesktopShell();
    }

    // Every source calls this after its own change event; the surfaces compare and redraw only what changed.
    private void SyncDesktopShell()
    {
        if (_quitting || _desktopShell is not { } shell || _appBars is null)
        {
            return;
        }
        var settings = shell.Settings;
        var game = IsGameModeActive;
        _nowPlaying?.SetBackground(MediaBackgroundWanted());
        // helpers\flash-shell.exe draws every shell surface when it is there; the in-process island and bar are the
        // fallback for a build without it or a helper that kept crashing.
        var helper = ShellHelperFor(settings);
        if (helper is not null)
        {
            _island?.Dispose();
            _island = null;
            _topBar?.Dispose();
            _topBar = null;
        }
        if (helper is null && settings.TopBarEnabled && _topBar is null)
        {
            _topBar = new TopBarController(DispatcherQueue.GetForCurrentThread(), Appearance, _appBars, ShellAppName, new Win32MediaOutput());
            _topBar.Requested += OnTopBarRequest;
            _topBar.PlacementChanged += () =>
            {
                _island?.Relayout();
                _dock?.Relayout();
            };
        }
        if (helper is null && settings.IslandEnabled && _island is null)
        {
            _island = new FlashIslandController(DispatcherQueue.GetForCurrentThread(), Appearance) { BarShown = () => _topBar?.ShownOnPrimary == true };
            _island.IdleClicked += () => _controller?.Show(ShowSource.Tray);
            _island.TimerToggleRequested += () => _floatingTimer?.TogglePlayPause();
            _island.TimerCancelRequested += () => _floatingTimer?.Stop();
            _island.MediaRequested += SendShellMedia;
            _island.PlacementChanged += () => _topBar?.UpdateActivities(_shellTimer, _shellMedia, _island?.View ?? IslandView.Hidden);
        }
        _topBar?.Update(settings, game);
        SyncDock(settings, game, helper);
        _island?.Update(new ShellInputs(settings.IslandEnabled, settings.IslandAutoHide, game, _shellDictation, _shellTimer, _shellMedia));
        _topBar?.UpdateActivities(_shellTimer, _shellMedia, _island?.View ?? IslandView.Hidden);
        if (!settings.IslandEnabled && _island is { } island)
        {
            island.Dispose();
            _island = null;
        }
        if (!settings.TopBarEnabled && _topBar is { } bar)
        {
            bar.Dispose();
            _topBar = null;
        }
        if (helper is not null)
        {
            SyncShellWeather(settings);
            SendShellActivity();
        }
        else if (_island is null && _topBar is null)
        {
            _shellArtKey = null;
        }
        else
        {
            LoadShellArt();
        }
    }

    // The tray player keeps its own reason to watch; the shell adds one while a surface could show a track.
    private bool MediaBackgroundWanted()
    {
        // The Root Search Now Playing card watches the sessions only while it is on screen.
        var tray = MediaSettings.IsTrayEnabled || _widgetMediaWatch;
        if (_desktopShell is not { } shell || _appBars is null)
        {
            return tray;
        }
        var s = shell.Settings;
        return tray || ((s.IslandEnabled || s.TopBarEnabled) && !IsGameModeActive);
    }

    /// <summary>Dictation moved to another phase (called from the controller's change event).</summary>
    private void OnShellDictation(DictationPhase phase)
    {
        var next = phase switch
        {
            DictationPhase.Recording => ShellDictationPhase.Listening,
            DictationPhase.Finishing => ShellDictationPhase.Transcribing,
            _ => ShellDictationPhase.Idle,
        };
        if (next == _shellDictation)
        {
            return;
        }
        _shellDictation = next;
        SyncDesktopShell();
        if (next == ShellDictationPhase.Transcribing)
        {
            _island?.SetLevel(0, breathing: true);
        }
    }

    /// <summary>The live dictation level for the island's bars.</summary>
    private void OnShellDictationLevel(double level)
    {
        _island?.SetLevel(level, breathing: false);
        SendShellLevel(level);
    }

    /// <summary>The floating timer changed; only a change the shell would show is passed on.</summary>
    private void OnShellTimerChanged()
    {
        var next = _floatingTimer?.Snapshot ?? ShellTimer.None;
        if (next.ReadsLike(_shellTimer))
        {
            return;
        }
        _shellTimer = next;
        // A running timer ticks every second: with the helper up only its activity changes, so the settings are not
        // synced again (no dock config, no surface rebuild).
        if (_shellHost is not null)
        {
            SendShellActivity();
            return;
        }
        SyncDesktopShell();
    }

    private void OnShellMediaUpdated(NowPlayingFeed feed)
    {
        var next = ShellMedia.From(feed.Entries);
        if (next == _shellMedia)
        {
            return;
        }
        _shellMedia = next;
        SyncDesktopShell();
    }

    private void SendShellMedia(int step)
    {
        if (_nowPlaying is not { } feed || _shellMedia.Token is not { } token)
        {
            return;
        }
        var command = step < 0 ? MediaCommand.Previous : step > 0 ? MediaCommand.Next : MediaCommand.Toggle;
        feed.Perform(token, command, line =>
        {
            if (line is not null)
            {
                AppLog.Info("island media command refused");
            }
        });
    }

    private void LoadShellArt()
    {
        if (_island is not { } island || _shellArtKey == _shellMedia.ArtKey)
        {
            return;
        }
        _shellArtKey = _shellMedia.ArtKey;
        if (!_shellMedia.HasTrack)
        {
            island.ShowArt(null);
            return;
        }
        _ = LoadShellArtAsync(_shellMedia.ArtKey, _shellMedia.Token);
    }

    private async Task LoadShellArtAsync(string key, string? token)
    {
        var generation = ++_shellArtGeneration;
        var side = ShellLayout.Px(Flash.Design.FlashTokens.Media.PillHeight, LauncherWindow.LargestScale());
        var images = await ArtOfAsync(key, token, side);
        if (generation == _shellArtGeneration)
        {
            _island?.ShowArt(images?.Art);
        }
    }

    // The app in front, by its catalog name or its program; Flash's own windows and the shell's own (the desktop,
    // the taskbar) keep the name shown. Names are shown, never logged.
    private string? ShellAppName(uint process)
    {
        if (process == (uint)Environment.ProcessId || new ForegroundProbe().Front() != Flash.Kit.Paste.FrontKind.App)
        {
            return null;
        }
        var id = _runningApps?.AppIdOf(process);
        var name = id is null ? null : _catalog?.Find(id)?.Name;
        _shellApps ??= new SourceAppResolver();
        return ForegroundAppTracker.DisplayName(name, _shellApps.ExeName(process));
    }

    private void OnTopBarRequest(TopBarRequest request)
    {
        switch (request)
        {
            case TopBarRequest.Launcher:
                _controller?.Show(ShowSource.Tray);
                break;
            case TopBarRequest.Settings:
                OpenSettingsWindow();
                break;
            case TopBarRequest.HideBar:
                _desktopShell?.SetTopBar(false);
                break;
            case TopBarRequest.Quit:
                Quit();
                break;
            case TopBarRequest.MenuItems:
                ((IActionHost)this).ShowScope(Flash.Core.SearchScope.MenuItems, openPanel: true);
                break;
            case TopBarRequest.NowPlaying:
                ((IActionHost)this).ShowScope(Flash.Core.SearchScope.NowPlaying, openPanel: true);
                break;
            case TopBarRequest.Ai:
                RunAiCommand("ai_quick");
                break;
            case TopBarRequest.AudioMixer:
                RunAudioMixerAction(Flash.Kit.Display.AudioMixerActionKind.ToggleHud);
                break;
            case TopBarRequest.TimerToggle:
                _floatingTimer?.TogglePlayPause();
                break;
            case TopBarRequest.Calendar:
                ((IActionHost)this).ShowScope(Flash.Core.SearchScope.Calendar, openPanel: true);
                break;
        }
    }

    /// <summary>How far below the top of a work area the dictation pill must start to clear the shell surfaces.</summary>
    private int ShellTopInset((int X, int Y, int Width, int Height) area, double scale)
    {
        var rect = new ShellRect(area.X, area.Y, area.Width, area.Height);
        var island = _island?.Bounds is { } b && b.X >= rect.X && b.Right <= rect.Right && b.Y >= rect.Y && b.Y < rect.Bottom ? b : (ShellRect?)null;
        // A reserving bar is already outside the work area; one that does not reserve covers its top.
        var bar = _topBar?.ShownOnPrimary == true && _desktopShell?.Settings.TopBarReserveSpace != true
            && Win32Monitors.Primary() is { } primary && primary.Bounds.Y == rect.Y;
        var inset = ShellLayout.TopInset(rect, scale, bar, island);
        // The helper's bar and island report how far down they reach on the primary monitor.
        if (_shellHost is not null && _shellTopPx > 0 && Win32Monitors.Primary() is { } p && p.Bounds.Y <= rect.Y)
        {
            var below = _shellTopPx - (rect.Y - p.Bounds.Y);
            inset = Math.Max(inset, below + ShellLayout.Px(8, scale));
        }
        return inset;
    }

    private void OnDesktopShellDisplayChanged()
    {
        _topBar?.DisplayChanged();
        _island?.Relayout();
        _dock?.DisplayChanged();
    }

    private void ApplyDesktopShellAppearance(string? appearance)
    {
        _island?.ApplyAppearance(appearance);
        _topBar?.ApplyAppearance(appearance);
        _dock?.ApplyAppearance(appearance);
        if (_shellHost is { } host && _desktopShell is { } shell)
        {
            host.Configure(ShellHelperSettings(shell.Settings));
        }
    }

    private void DisposeDesktopShell()
    {
        _island?.Dispose();
        _island = null;
        _topBar?.Dispose();
        _topBar = null;
        DisposeDock();
        ReleaseShellReservations();
    }
}
