using Flash.App.SystemMonitor;
using Flash.Kit.DesktopShell;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Windows.Win32;

namespace Flash.App.DesktopShell;

/// <summary>
/// Owns the bar windows (one on the primary monitor, or one per monitor), their screen reservations, and the
/// watches that feed them. Every watch runs only while a bar shows: the foreground hook, the output device's change
/// notifications, the stats sampler (every few seconds, only with its chip on) and a one-shot clock timer set to the
/// next minute. Game Mode and the switch going off hide the bars and give every reserved strip back at once.
/// </summary>
internal sealed partial class TopBarController : IDisposable
{
    private readonly DispatcherQueue _queue;
    private readonly Func<string?> _appearance;
    private readonly AppBarRegistry _registry;
    private readonly Func<uint, string?> _appName;
    private readonly IMediaOutput _output;
    private readonly ForegroundAppTracker _apps = new((uint)Environment.ProcessId);
    private readonly List<(TopBarWindow Window, ShellMonitor Monitor)> _bars = [];
    private readonly Win32ForegroundWatch _watch;
    private readonly Win32SystemStatsSampler _sampler = new();
    private readonly DispatcherQueueTimer _statsTimer;
    private readonly DispatcherQueueTimer _clockTimer;
    private DesktopShellSettings _settings = DesktopShellSettings.Default;
    private bool _gameMode;
    private bool _fullscreen;
    private bool _audioWatching;
    private ShellTimer _timer;
    private ShellMedia _media = ShellMedia.None;
    private IslandView _island = IslandView.Hidden;
    private ShellAudio _audio = ShellAudio.Unknown;
    private ShellStats? _stats;
    private bool _disposed;
    private bool _synced;

    public TopBarController(DispatcherQueue queue, Func<string?> appearance, AppBarRegistry registry, Func<uint, string?> appName, IMediaOutput output)
    {
        _queue = queue;
        _appearance = appearance;
        _registry = registry;
        _appName = appName;
        _output = output;
        _watch = new Win32ForegroundWatch((pid, _) =>
        {
            if (_apps.Foreground(pid, _appName(pid)))
            {
                Render();
            }
        });
        _statsTimer = queue.CreateTimer();
        _statsTimer.IsRepeating = true;
        _statsTimer.Interval = TopBarModel.StatsInterval;
        _statsTimer.Tick += (_, _) => SampleStats();
        _clockTimer = queue.CreateTimer();
        _clockTimer.IsRepeating = false;
        _clockTimer.Tick += (_, _) =>
        {
            Render();
            ArmClock();
        };
        _output.Changed += level => _queue.TryEnqueue(() =>
        {
            _audio = level is { } l ? new ShellAudio(l.Volume, l.IsMuted) : ReadAudio();
            Render();
        });
    }

    /// <summary>Raised for every click the app must answer.</summary>
    public event Action<TopBarRequest>? Requested;

    /// <summary>Raised after bars appeared, moved or went away.</summary>
    public event Action? PlacementChanged;

    /// <summary>Whether a bar shows on the primary monitor now.</summary>
    public bool ShownOnPrimary => _bars.Count > 0 && TopBarModel.IsVisible(_settings, _gameMode) && _bars.Exists(b => b.Monitor.IsPrimary);

    /// <summary>How far below the top of <paramref name="monitor"/> a side dock must start to clear a bar that shows
    /// there without reserving its strip; 0 when none does (a reserving bar is already outside the work area).</summary>
    public int InsetOn(ShellMonitor monitor)
    {
        if (_settings.TopBarReserveSpace || !TopBarModel.IsVisible(_settings, _gameMode)
            || !_bars.Exists(b => b.Monitor.Bounds == monitor.Bounds))
        {
            return 0;
        }
        return ShellLayout.BarBounds(monitor.Bounds, monitor.Scale).Height;
    }

    /// <summary>Applies the switches and Game Mode; shows, moves or hides the bars.</summary>
    public void Update(DesktopShellSettings settings, bool gameMode)
    {
        // Only a change of the switches or of Game Mode moves the bars: the reservation is not renegotiated on every
        // tick of a source.
        settings = settings with { Dock = DockSettings.Default };
        if (_disposed || (_synced && settings == _settings && gameMode == _gameMode))
        {
            return;
        }
        _settings = settings;
        _gameMode = gameMode;
        _synced = true;
        Sync();
    }

    /// <summary>Applies what the island shows and the live sources the chips read.</summary>
    public void UpdateActivities(ShellTimer timer, ShellMedia media, IslandView island)
    {
        if (_disposed)
        {
            return;
        }
        var changed = !timer.ReadsLike(_timer) || media != _media || island.Activity != _island.Activity || island.Visible != _island.Visible;
        _timer = timer;
        _media = media;
        _island = island;
        if (changed)
        {
            Render();
        }
    }

    /// <summary>The displays changed: the bars are placed again on the monitors there are now.</summary>
    public void DisplayChanged()
    {
        if (_disposed)
        {
            return;
        }
        CloseBars();
        Sync();
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        foreach (var (window, _) in _bars)
        {
            window.ApplyAppearance(appearance);
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        StopWatches();
        // Only the bars' own strips: the registry is shared with the dock, whose strip stays reserved.
        CloseBars();
    }

    private void Sync()
    {
        if (!TopBarModel.IsVisible(_settings, _gameMode))
        {
            StopWatches();
            if (!_settings.TopBarEnabled)
            {
                // Off: nothing of the bar stays in memory, and every strip is given back.
                CloseBars();
            }
            else
            {
                foreach (var (window, _) in _bars)
                {
                    Release(window);
                    window.AppWindow.Hide();
                }
            }
            PlacementChanged?.Invoke();
            return;
        }
        EnsureBars();
        foreach (var (window, monitor) in _bars)
        {
            Place(window, monitor);
            window.AppWindow.Show(activateWindow: false);
        }
        StartWatches();
        Render();
        PlacementChanged?.Invoke();
    }

    private void EnsureBars()
    {
        var monitors = Win32Monitors.All();
        var wanted = _settings.TopBarAllMonitors ? monitors : monitors.Where(m => m.IsPrimary).Take(1).ToList();
        if (_bars.Count == wanted.Count && _bars.Select(b => b.Monitor with { Work = default }).SequenceEqual(wanted.Select(m => m with { Work = default })))
        {
            return;
        }
        CloseBars();
        foreach (var monitor in wanted)
        {
            var window = new TopBarWindow(_appearance());
            window.Requested += request => Requested?.Invoke(request);
            _bars.Add((window, monitor));
        }
    }

    private void Place(TopBarWindow window, ShellMonitor monitor)
    {
        var bounds = ShellLayout.BarBounds(monitor.Bounds, monitor.Scale);
        if (_settings.TopBarReserveSpace)
        {
            var handle = window.Handle;
            if (_registry.Reserve(handle, monitor.Bounds, bounds.Height, AppBarSubclass.CallbackMessage) is { } settled)
            {
                _ = AppBarSubclass.Attach(handle, (code, lParam) => OnAppBarNotice(window, code, lParam));
                bounds = settled;
            }
        }
        else
        {
            Release(window);
        }
        ShellUi.Place(window, bounds);
    }

    private void OnAppBarNotice(TopBarWindow window, nuint code, nint lParam)
    {
        if (code == PInvoke.ABN_POSCHANGED)
        {
            if (_registry.Reposition(window.Handle) is { } rect)
            {
                ShellUi.Place(window, rect);
            }
        }
        else if (code == PInvoke.ABN_FULLSCREENAPP)
        {
            // The guide: a full-screen app opening sends the appbar to the bottom of the z-order until it closes.
            _fullscreen = lParam != 0;
            foreach (var (bar, _) in _bars)
            {
                if (bar.AppWindow.Presenter is OverlappedPresenter presenter)
                {
                    presenter.IsAlwaysOnTop = !_fullscreen;
                }
            }
        }
    }

    private void Release(TopBarWindow window)
    {
        var handle = window.Handle;
        AppBarSubclass.Detach(handle);
        _registry.Release(handle);
    }

    private void CloseBars()
    {
        foreach (var (window, _) in _bars)
        {
            Release(window);
            window.ForceClose();
        }
        _bars.Clear();
    }

    private void StartWatches()
    {
        if (!_watch.IsRunning && !_watch.Start())
        {
            AppLog.Warn("top bar foreground watch not started");
        }
        if (TopBarModel.SamplesStats(_settings, _gameMode))
        {
            if (!_statsTimer.IsRunning)
            {
                _sampler.Reset();
                SampleStats();
                _statsTimer.Start();
            }
        }
        else
        {
            _statsTimer.Stop();
            _stats = null;
        }
        if (TopBarModel.WatchesAudio(_settings, _gameMode))
        {
            if (!_audioWatching)
            {
                _audioWatching = true;
                _output.StartWatching();
                _audio = ReadAudio();
            }
        }
        else if (_audioWatching)
        {
            _audioWatching = false;
            _output.StopWatching();
        }
        ArmClock();
    }

    private void StopWatches()
    {
        _watch.Stop();
        _statsTimer.Stop();
        _clockTimer.Stop();
        _stats = null;
        if (_audioWatching)
        {
            _audioWatching = false;
            _output.StopWatching();
        }
    }

    private void ArmClock()
    {
        if (_disposed || !TopBarModel.IsVisible(_settings, _gameMode))
        {
            return;
        }
        _clockTimer.Stop();
        _clockTimer.Interval = TopBarModel.UntilNextMinute(DateTimeOffset.Now);
        _clockTimer.Start();
    }

    private void SampleStats()
    {
        var sample = _sampler.Sample();
        _stats = new ShellStats(sample.ClampedCpuPercent, sample.MemoryPercent);
        Render();
    }

    private ShellAudio ReadAudio()
    {
        var read = _output.Read();
        return new ShellAudio(read.Volume, read.IsMuted);
    }

    private void Render()
    {
        if (_disposed || _bars.Count == 0)
        {
            return;
        }
        var view = TopBarModel.Build(new TopBarInputs(_settings, _gameMode, _apps.AppName, _timer, _media, _island, _audio, _stats, DateTimeOffset.Now));
        foreach (var (window, _) in _bars)
        {
            window.Render(view);
        }
    }
}
