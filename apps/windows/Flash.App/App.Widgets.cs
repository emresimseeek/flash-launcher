using System.Globalization;
using Flash.App.SystemMonitor;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.DesktopShell;
using Flash.Kit.Display;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;

namespace Flash.App;

/// <summary>
/// The live side of the Root Search widgets: a <see cref="WidgetLiveCoordinator"/> that runs only while the
/// launcher shows the widgets, fed by this PC's media sessions, CPU/memory/disk/battery, the floating focus
/// timer and an opt-in weather read; and the widgets' inline controls (timer, tasks, clips, media).
/// </summary>
public partial class App
{
    private const byte NoSystemBattery = 128;
    private const byte BatteryCharging = 8;
    private const byte UnknownBatteryPercent = 255;

    private WidgetLiveCoordinator? _widgetLive;
    private Win32SystemStatsSampler? _widgetSampler;
    private string? _widgetArtKey;
    private ImageSource? _widgetArt;
    private bool _widgetMediaWatch;
    private bool _launcherWidgetsLive;
    private bool _settingsWidgetsLive;
    private WidgetsSnapshot? _settingsWidgetsSnapshot;

    private void StartWidgets()
    {
        if (_window is not { } window)
        {
            return;
        }
        var queue = DispatcherQueue.GetForCurrentThread();
        _widgetLive = new WidgetLiveCoordinator(new DispatcherTicker(queue), new WidgetLiveSources
        {
            SampleSystem = () => (_widgetSampler ??= new Win32SystemStatsSampler()).Sample(),
            SampleExtras = SampleWidgetExtras,
            ResetSystem = () => _widgetSampler?.Reset(),
            WatchMedia = on =>
            {
                _widgetMediaWatch = on;
                _nowPlaying?.SetBackground(MediaBackgroundWanted());
            },
            ReadMedia = ReadWidgetMedia,
            ReadTimer = () => _floatingTimer?.Snapshot ?? ShellTimer.None,
            FetchWeather = city => _ = FetchWidgetWeatherAsync(city),
            RefreshSnapshot = () => _studio?.RefreshWidgets(),
        });
        _widgetLive.Changed += () => _window?.TickWidgets();
        var ctx = window.WidgetContext;
        ctx.Live = _widgetLive;
        ctx.Artwork = WidgetArtwork;
        ctx.InlineInvoked = (card, action) => _studio?.RunWidgetAction(card.Id, action.Id, action.Target);
        window.WidgetsLiveChanged += live =>
        {
            _launcherWidgetsLive = live;
            SyncWidgetLive();
        };
        if (_nowPlaying is { } feed)
        {
            feed.Updated += () => _widgetLive?.MediaChanged();
        }
    }

    private void OnWidgetsSnapshot(WidgetsSnapshot snapshot)
    {
        _window?.UpdateWidgets(snapshot);
        if (_settingsWidgetsLive)
        {
            _settingsWidgetsSnapshot = snapshot;
        }
        SyncWidgetLive();
    }

    private void SetSettingsWidgetsLive(bool visible, WidgetsSnapshot? snapshot)
    {
        _settingsWidgetsLive = visible;
        _settingsWidgetsSnapshot = visible ? snapshot : null;
        SyncWidgetLive();
    }

    private void SyncWidgetLive()
    {
        if (_widgetLive is not { } live)
        {
            return;
        }
        if (_launcherWidgetsLive)
        {
            live.SetActive(visible: true, _window?.WidgetsSnapshot);
        }
        else if (_settingsWidgetsLive)
        {
            live.SetActive(visible: true, _settingsWidgetsSnapshot ?? _window?.WidgetsSnapshot);
        }
        else
        {
            live.Deactivate();
        }
    }

    private WidgetLiveMedia? ReadWidgetMedia()
    {
        if (_nowPlaying?.Entries is not { Count: > 0 } entries)
        {
            return null;
        }
        var entry = entries.FirstOrDefault(e => e.Session.IsCurrent) ?? entries[0];
        var session = entry.Session;
        var timeline = session.Timeline;
        var progress = -1.0;
        if (timeline is { Duration.TotalSeconds: > 0 })
        {
            var playing = session.State == Flash.Kit.NowPlaying.MediaPlaybackState.Playing;
            var position = timeline.Position + (playing ? (DateTimeOffset.UtcNow - timeline.UpdatedAt) * timeline.Rate : TimeSpan.Zero);
            progress = Math.Clamp(position / timeline.Duration, 0, 1);
        }
        return new WidgetLiveMedia(
            entry.Record.Token,
            entry.Record.Title,
            entry.Record.Artist,
            entry.Record.AppName,
            session.State == Flash.Kit.NowPlaying.MediaPlaybackState.Playing,
            progress);
    }

    // The cover of the current track, decoded once per track from the cache the media surfaces share.
    private ImageSource? WidgetArtwork(string token)
    {
        var key = $"widget:{token}";
        if (_widgetArtKey == key)
        {
            return _widgetArt;
        }
        _widgetArtKey = key;
        _widgetArt = null;
        _ = LoadWidgetArtAsync(key, token);
        return null;
    }

    private async Task LoadWidgetArtAsync(string key, string token)
    {
        var side = (int)Math.Ceiling(FlashTokens.Widgets.ArtworkSize);
        var images = await ArtOfAsync(key, token, side);
        if (_widgetArtKey == key && images?.Art is { } art)
        {
            _widgetArt = art;
            _window?.TickWidgets();
        }
    }

    private static WidgetSystemExtras SampleWidgetExtras()
    {
        var disk = 0;
        try
        {
            var root = Path.GetPathRoot(Environment.SystemDirectory);
            if (root is not null)
            {
                var drive = new DriveInfo(root);
                disk = drive.TotalSize > 0 ? (int)Math.Round(100.0 * (drive.TotalSize - drive.TotalFreeSpace) / drive.TotalSize) : 0;
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException)
        {
            AppLog.Info($"widget disk not read type={e.GetType().Name}");
        }
        int? battery = null;
        var charging = false;
        if (Windows.Win32.PInvoke.GetSystemPowerStatus(out var power)
            && (power.BatteryFlag & NoSystemBattery) == 0
            && power.BatteryLifePercent != UnknownBatteryPercent)
        {
            battery = power.BatteryLifePercent;
            charging = (power.BatteryFlag & BatteryCharging) != 0;
        }
        return new WidgetSystemExtras(disk, battery, charging);
    }

    private async Task FetchWidgetWeatherAsync(string city)
    {
        ShellWeather? reading = null;
        try
        {
            _weatherHttp ??= new HttpClient { Timeout = _weatherTimeout };
            if (ShellWeatherReader.ParsePlace(await _weatherHttp.GetStringAsync(ShellWeatherReader.GeocodeUri(city))) is { } place)
            {
                var name = place.Name.Length > 0 ? place.Name : city;
                reading = ShellWeatherReader.ParseForecast(
                    await _weatherHttp.GetStringAsync(ShellWeatherReader.ForecastUri(place.Latitude, place.Longitude)), name);
            }
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or InvalidOperationException)
        {
            AppLog.Info($"widget weather not read type={e.GetType().Name}");
        }
        _widgetLive?.PushWeather(city, reading);
    }

    // The core answers "widget_inline" for controls that act on this PC: the focus timer, tasks and clips.
    private void RunWidgetInline(string op, string arg)
    {
        switch (op)
        {
            case "timer_preset":
                var seconds = int.TryParse(arg, NumberStyles.Integer, CultureInfo.InvariantCulture, out var s) ? s : FloatingTimerMetrics.DefaultCountdownSeconds;
                EnsureFloatingTimer().StartPreset(seconds, string.Create(CultureInfo.InvariantCulture, $"Focus {seconds / 60}m"));
                break;
            case "timer_toggle":
                var timer = EnsureFloatingTimer();
                if (timer.Snapshot.IsActive)
                {
                    timer.TogglePlayPause();
                }
                else
                {
                    RunWidgetInline("timer_preset", DefaultFocusSeconds());
                }
                break;
            case "timer_extend":
                EnsureFloatingTimer().Extend(int.TryParse(arg, NumberStyles.Integer, CultureInfo.InvariantCulture, out var extra) ? extra : 300);
                break;
            case "timer_reset":
                _floatingTimer?.Stop();
                break;
            case "toggle_task":
                _ = _studio?.ToggleWidgetTask(arg);
                break;
            case "copy_clip":
                ((IActionPerformers)this).CopyClip(arg, line => ((Flash.Kit.Actions.IActionHost)this).SetActionStatus(line ?? "Copied"));
                break;
            default:
                break;
        }
        _window?.TickWidgets();
    }

    private string DefaultFocusSeconds()
    {
        var config = _studio?.Current.Widgets.ConfigOf("focus_timer") ?? default;
        var seconds = WidgetPayload.Int(config, "default_preset_secs", FloatingTimerMetrics.DefaultCountdownSeconds);
        return seconds.ToString(CultureInfo.InvariantCulture);
    }

    private void OpenWidgetSettings(string widgetId) =>
        OpenSettingsWindow(new SettingsTarget(SettingsTarget.WidgetsPage, widgetId, SettingsFocus.Plugin));

    private void StopWidgets()
    {
        _launcherWidgetsLive = false;
        _settingsWidgetsLive = false;
        _settingsWidgetsSnapshot = null;
        _widgetLive?.Deactivate();
        _widgetLive = null;
    }

    /// <summary>The coordinator's 1 s tick on the UI thread; stopped whenever the widgets leave the screen.</summary>
    private sealed class DispatcherTicker(DispatcherQueue queue) : IWidgetTicker
    {
        private DispatcherQueueTimer? _timer;

        public bool IsRunning => _timer?.IsRunning == true;

        public void Start(TimeSpan interval, Action tick)
        {
            Stop();
            _timer = queue.CreateTimer();
            _timer.Interval = interval;
            _timer.IsRepeating = true;
            _timer.Tick += (_, _) => tick();
            _timer.Start();
        }

        public void Stop()
        {
            _timer?.Stop();
            _timer = null;
        }
    }
}
