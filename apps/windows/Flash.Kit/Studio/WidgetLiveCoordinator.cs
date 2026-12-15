using Flash.Kit.DesktopShell;
using Flash.Kit.SystemMonitor;

namespace Flash.Kit.Studio;

/// <summary>Live media read from the system's sessions for the Now Playing card.</summary>
/// <param name="Token">Session token the transport controls address.</param>
/// <param name="Title">Track title.</param>
/// <param name="Artist">Artist.</param>
/// <param name="AppName">Player name.</param>
/// <param name="IsPlaying">True while playing.</param>
/// <param name="Progress01">Elapsed fraction <c>0..1</c>, or a negative value when the player publishes no timeline.</param>
public sealed record WidgetLiveMedia(string Token, string Title, string Artist, string AppName, bool IsPlaying, double Progress01);

/// <summary>One System Monitor sample, taken only while the card is on screen.</summary>
/// <param name="CpuPercent">CPU use, whole percent.</param>
/// <param name="RamPercent">Memory use, whole percent.</param>
/// <param name="DiskPercent">System drive use, whole percent.</param>
/// <param name="BatteryPercent">Battery charge, or null on a desktop.</param>
/// <param name="Charging">True while on mains power with a battery present.</param>
/// <param name="CpuHistory">Recent CPU samples, oldest first, each <c>0..100</c>.</param>
public sealed record WidgetLiveSystem(int CpuPercent, int RamPercent, int DiskPercent, int? BatteryPercent, bool Charging, IReadOnlyList<double> CpuHistory);

/// <summary>The hardware readings a System Monitor sample adds to the CPU and memory sampler.</summary>
/// <param name="DiskPercent">System drive use, whole percent.</param>
/// <param name="BatteryPercent">Battery charge, or null on a desktop.</param>
/// <param name="Charging">True while charging.</param>
public readonly record struct WidgetSystemExtras(int DiskPercent, int? BatteryPercent, bool Charging);

/// <summary>A repeating timer the coordinator starts only while it is active.</summary>
public interface IWidgetTicker
{
    /// <summary>True while ticking.</summary>
    bool IsRunning { get; }

    /// <summary>Starts calling <paramref name="tick"/> every <paramref name="interval"/>.</summary>
    void Start(TimeSpan interval, Action tick);

    /// <summary>Stops the timer; no tick runs after this returns.</summary>
    void Stop();
}

/// <summary>Where the coordinator reads live data from; every source is optional.</summary>
public sealed class WidgetLiveSources
{
    /// <summary>Takes one CPU and memory sample.</summary>
    public Func<TrayMonitorSnapshot?>? SampleSystem { get; init; }

    /// <summary>Reads disk and battery.</summary>
    public Func<WidgetSystemExtras>? SampleExtras { get; init; }

    /// <summary>Clears the CPU sampler's baseline when sampling stops.</summary>
    public Action? ResetSystem { get; init; }

    /// <summary>Starts (true) or stops (false) watching the media sessions.</summary>
    public Action<bool>? WatchMedia { get; init; }

    /// <summary>Reads the current track.</summary>
    public Func<WidgetLiveMedia?>? ReadMedia { get; init; }

    /// <summary>Reads the floating focus timer.</summary>
    public Func<ShellTimer>? ReadTimer { get; init; }

    /// <summary>Starts a weather read for a city; the reader calls <see cref="WidgetLiveCoordinator.PushWeather"/> when done.</summary>
    public Action<string>? FetchWeather { get; init; }

    /// <summary>Asks the core for a fresh widgets snapshot (calendar countdowns, clocks, notes, clips).</summary>
    public Action? RefreshSnapshot { get; init; }
}

/// <summary>
/// Zero-idle live data for the Root Search widgets. Nothing runs unless widgets are enabled, at least one
/// card exists and the empty Root Search is on screen: then a single 1 s ticker drives the timer card, a
/// system sample every other tick while the System Monitor card shows, and a core snapshot refresh every
/// <see cref="RefreshTicks"/> ticks. Weather is read only while its card is active with a city set, at most
/// once per <see cref="ShellWeatherReader.Fresh"/>. <see cref="Deactivate"/> stops everything at once.
/// </summary>
public sealed class WidgetLiveCoordinator
{
    /// <summary>Ticks between two core snapshot refreshes.</summary>
    public const int RefreshTicks = 15;

    /// <summary>Ticks between two system samples.</summary>
    public const int SystemTicks = 2;

    /// <summary>CPU samples kept for the sparkline.</summary>
    public const int HistoryLength = 18;

    private static readonly TimeSpan _tickInterval = TimeSpan.FromSeconds(1);

    private readonly IWidgetTicker _ticker;
    private readonly WidgetLiveSources _sources;
    private readonly Func<DateTimeOffset> _now;
    private readonly List<double> _cpuHistory = [];
    private HashSet<string> _ids = [];
    private string _weatherCity = "";
    private DateTimeOffset _weatherReadAt = DateTimeOffset.MinValue;
    private bool _watchingMedia;
    private long _ticks;

    /// <summary>Creates an inactive coordinator.</summary>
    public WidgetLiveCoordinator(IWidgetTicker ticker, WidgetLiveSources sources, Func<DateTimeOffset>? now = null)
    {
        _ticker = ticker;
        _sources = sources;
        _now = now ?? (() => DateTimeOffset.UtcNow);
    }

    /// <summary>Raised on the ticker's thread after live data changed.</summary>
    public event Action? Changed;

    /// <summary>True while the widgets are on screen and live feeds run.</summary>
    public bool IsActive { get; private set; }

    /// <summary>True while any timer or watch is running (false whenever <see cref="IsActive"/> is false).</summary>
    public bool HasRunningWork => _ticker.IsRunning || _watchingMedia;

    /// <summary>Latest track, or null.</summary>
    public WidgetLiveMedia? Media { get; private set; }

    /// <summary>Latest system sample, or null before the first one.</summary>
    public WidgetLiveSystem? System { get; private set; }

    /// <summary>Latest weather reading for <see cref="WeatherCity"/>, or null.</summary>
    public ShellWeather? Weather { get; private set; }

    /// <summary>The city <see cref="Weather"/> was read for.</summary>
    public string WeatherCity => _weatherCity;

    /// <summary>Latest focus timer state.</summary>
    public ShellTimer Timer { get; private set; }

    /// <summary>Activates the feeds when <paramref name="visible"/> and <paramref name="snapshot"/> has cards; otherwise deactivates.</summary>
    public void SetActive(bool visible, WidgetsSnapshot? snapshot)
    {
        if (!visible || snapshot is not { Enabled: true, Cards.Count: > 0 })
        {
            Deactivate();
            return;
        }
        _ids = [.. snapshot.Cards.Select(c => c.Id)];
        IsActive = true;
        if (!_ticker.IsRunning)
        {
            _ticks = 0;
            _ticker.Start(_tickInterval, Tick);
        }
        SetMediaWatch(_ids.Contains("now_playing"));
        if (_ids.Contains("weather"))
        {
            var city = WidgetPayload.Str(snapshot.ConfigOf("weather"), "city").Trim();
            RequestWeather(city);
        }
        Sample();
    }

    /// <summary>Stops every timer and watch at once.</summary>
    public void Deactivate()
    {
        if (!IsActive && !HasRunningWork)
        {
            return;
        }
        IsActive = false;
        _ticker.Stop();
        SetMediaWatch(false);
        _ids = [];
        _cpuHistory.Clear();
        System = null;
        _sources.ResetSystem?.Invoke();
    }

    /// <summary>Stores a weather reading started through <see cref="WidgetLiveSources.FetchWeather"/>.</summary>
    public void PushWeather(string city, ShellWeather? weather)
    {
        if (!string.Equals(city, _weatherCity, StringComparison.Ordinal))
        {
            return;
        }
        Weather = weather;
        if (IsActive)
        {
            Changed?.Invoke();
        }
    }

    /// <summary>Re-reads media now (after a transport command or a session change).</summary>
    public void MediaChanged()
    {
        if (IsActive && _ids.Contains("now_playing"))
        {
            Media = _sources.ReadMedia?.Invoke();
            Changed?.Invoke();
        }
    }

    private void RequestWeather(string city)
    {
        if (city.Length == 0)
        {
            Weather = null;
            _weatherCity = "";
            return;
        }
        var stale = _now() - _weatherReadAt > ShellWeatherReader.Fresh;
        if (!string.Equals(city, _weatherCity, StringComparison.Ordinal) || stale)
        {
            if (!string.Equals(city, _weatherCity, StringComparison.Ordinal))
            {
                Weather = null;
            }
            _weatherCity = city;
            _weatherReadAt = _now();
            _sources.FetchWeather?.Invoke(city);
        }
    }

    private void SetMediaWatch(bool on)
    {
        if (on == _watchingMedia)
        {
            return;
        }
        _watchingMedia = on;
        _sources.WatchMedia?.Invoke(on);
        Media = on ? _sources.ReadMedia?.Invoke() : null;
    }

    private void Tick()
    {
        if (!IsActive)
        {
            _ticker.Stop();
            return;
        }
        _ticks++;
        if (_ticks % RefreshTicks == 0)
        {
            _sources.RefreshSnapshot?.Invoke();
        }
        Sample();
        Changed?.Invoke();
    }

    private void Sample()
    {
        if (_ids.Contains("focus_timer"))
        {
            Timer = _sources.ReadTimer?.Invoke() ?? ShellTimer.None;
        }
        if (_ids.Contains("now_playing"))
        {
            Media = _sources.ReadMedia?.Invoke();
        }
        if (_ids.Contains("system_monitor") && (System is null || _ticks % SystemTicks == 0))
        {
            SampleSystem();
        }
    }

    private void SampleSystem()
    {
        if (_sources.SampleSystem?.Invoke() is not { } sample)
        {
            return;
        }
        var extras = _sources.SampleExtras?.Invoke() ?? default;
        _cpuHistory.Add(sample.ClampedCpuPercent);
        if (_cpuHistory.Count > HistoryLength)
        {
            _cpuHistory.RemoveAt(0);
        }
        System = new WidgetLiveSystem(
            (int)Math.Round(sample.ClampedCpuPercent),
            (int)Math.Round(sample.ClampedMemoryPercent),
            Math.Clamp(extras.DiskPercent, 0, 100),
            extras.BatteryPercent,
            extras.Charging,
            [.. _cpuHistory]);
    }
}
