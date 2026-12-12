using System.Globalization;
using Flash.Kit.Support;

namespace Flash.Kit.Apps;

/// <summary><c>[auto_quit]</c> as the monitor uses it.</summary>
public sealed record AutoQuitSettings
{
    /// <summary>The core's default idle timeout.</summary>
    public const int DefaultIdleMinutes = 30;

    /// <summary>Whether Auto-Quit runs.</summary>
    public bool IsEnabled { get; init; }

    /// <summary>Minutes an app may sit in the background before it is asked to close.</summary>
    public int IdleMinutes { get; init; } = DefaultIdleMinutes;

    /// <summary>App ids that are never closed (compared without case).</summary>
    public IReadOnlySet<string> ExcludedApps { get; init; } = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

    /// <summary>Minutes per app id; overrides <see cref="IdleMinutes"/>.</summary>
    public IReadOnlyDictionary<string, int> AppTimeouts { get; init; } = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);

    /// <summary>The settings from the core's fragments; unreadable values fall back to the defaults, and a
    /// per-app timeout that is not a positive number is dropped.</summary>
    public static AutoQuitSettings FromFragments(string? enabled, string? idleMinutes, string? excludedApps, string? appTimeouts)
    {
        var timeouts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        if (appTimeouts is not null && Settings.Toml.StringMap(appTimeouts) is { } map)
        {
            foreach (var (app, raw) in map)
            {
                if (int.TryParse(raw.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var minutes) && minutes > 0)
                {
                    timeouts[app] = minutes;
                }
            }
        }
        var idle = idleMinutes is not null && Settings.Toml.Int(idleMinutes) is { } n && n > 0 ? (int)Math.Min(n, int.MaxValue) : DefaultIdleMinutes;
        return new AutoQuitSettings
        {
            IsEnabled = enabled is not null && Settings.Toml.Bool(enabled) == true,
            IdleMinutes = idle,
            ExcludedApps = new HashSet<string>(excludedApps is not null ? Settings.Toml.StringArray(excludedApps) ?? [] : [], StringComparer.OrdinalIgnoreCase),
            AppTimeouts = timeouts,
        };
    }

    /// <summary>The idle timeout of <paramref name="appId"/> in milliseconds (at least one minute).</summary>
    public long TimeoutMs(string appId)
    {
        var minutes = AppTimeouts.TryGetValue(appId, out var own) ? own : IdleMinutes;
        return Math.Max(1, minutes) * 60_000L;
    }
}

/// <summary>One running app as the monitor sees it: its id (AUMID, else the lower-case exe name), a process,
/// and whether it shows a top-level window a user would call an app.</summary>
/// <param name="AppId">The app id.</param>
/// <param name="ProcessId">One process of the app.</param>
/// <param name="IsRegular">Whether it owns a visible, unowned top-level window.</param>
public readonly record struct IdleAppCandidate(string AppId, uint ProcessId, bool IsRegular = true);

/// <summary>Running apps and the gentle close; Win32 in the app, a fake in the tests.</summary>
public interface IRunningAppsSource
{
    /// <summary>The running apps with a top-level window.</summary>
    IReadOnlyList<IdleAppCandidate> RunningApps();

    /// <summary>The app id in front, or null.</summary>
    string? FrontmostAppId();

    /// <summary>Asks the app's top-level windows to close (WM_CLOSE), so unsaved documents still ask; the process
    /// is never killed. False when no window took the request.</summary>
    bool RequestClose(IdleAppCandidate app);
}

/// <summary>The pure rule: which apps have been idle past their timeout.</summary>
public static class IdleAppPlanner
{
    /// <summary>Windows shell and system processes Auto-Quit never touches, whatever the settings say.</summary>
    public static IReadOnlySet<string> NeverQuit { get; } = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
    {
        "explorer.exe", "dwm.exe", "winlogon.exe", "csrss.exe", "lsass.exe", "services.exe", "smss.exe",
        "svchost.exe", "sihost.exe", "taskmgr.exe", "searchhost.exe", "searchapp.exe", "startmenuexperiencehost.exe",
        "shellexperiencehost.exe", "textinputhost.exe", "applicationframehost.exe", "runtimebroker.exe",
        "lockapp.exe", "ctfmon.exe", "systemsettings.exe", "securityhealthsystray.exe", "logonui.exe",
        "fontdrvhost.exe", "conhost.exe", "widgets.exe", "phoneexperiencehost.exe",
        "Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy!App",
        "Microsoft.Windows.ShellExperienceHost_cw5n1h2txyewy!App",
        "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
    };

    /// <summary>The apps past their idle timeout at <paramref name="nowMs"/>: never Flash itself, the app in
    /// front, a protected or excluded app, or one with no window.</summary>
    public static IReadOnlyList<IdleAppCandidate> AppsToQuit(
        IReadOnlyList<IdleAppCandidate> apps,
        IReadOnlyDictionary<string, long> lastActiveMs,
        long nowMs,
        AutoQuitSettings settings,
        string? ownAppId,
        uint ownProcessId,
        string? frontmost)
    {
        ArgumentNullException.ThrowIfNull(apps);
        ArgumentNullException.ThrowIfNull(lastActiveMs);
        ArgumentNullException.ThrowIfNull(settings);
        if (!settings.IsEnabled)
        {
            return [];
        }
        return apps.Where(app =>
            app.IsRegular
            && app.ProcessId != ownProcessId
            && !Same(app.AppId, ownAppId)
            && !Same(app.AppId, frontmost)
            && !NeverQuit.Contains(app.AppId)
            && !settings.ExcludedApps.Contains(app.AppId)
            && lastActiveMs.TryGetValue(app.AppId, out var seen)
            && nowMs >= seen
            && nowMs - seen >= settings.TimeoutMs(app.AppId)).ToList();
    }

    private static bool Same(string a, string? b) => b is not null && string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
}

/// <summary>
/// Closes apps left in the background past their idle timeout, as on the Mac. Activations come from the
/// foreground watcher; a coarse 60 s tick exists only while Auto-Quit is on. The clock is monotonic; because
/// the Windows tick count keeps running through sleep, the app calls <see cref="Resumed"/> on wake so a
/// sleeping machine never closes everything at once.
/// </summary>
public sealed class IdleAppMonitor(IRunningAppsSource source, IUiTimers timers, Func<long>? clockMs = null, string? ownAppId = null, uint? ownProcessId = null)
{
    /// <summary>How often the monitor looks while on.</summary>
    public static readonly TimeSpan Tick = TimeSpan.FromSeconds(60);

    private readonly Func<long> _clock = clockMs ?? (() => Environment.TickCount64);
    private readonly uint _ownPid = ownProcessId ?? (uint)Environment.ProcessId;
    private readonly Dictionary<string, long> _lastActive = new(StringComparer.OrdinalIgnoreCase);
    private IDisposable? _tick;
    private long _lastPass;

    /// <summary>A gap between two passes longer than this means the machine slept (or the app hung): the clocks
    /// restart instead of a pass that would find every app idle at once.</summary>
    public static readonly TimeSpan WakeGap = TimeSpan.FromMinutes(3);

    /// <summary>The settings in force.</summary>
    public AutoQuitSettings Settings { get; private set; } = new();

    /// <summary>Last time each app was in front, or first seen since Auto-Quit was turned on.</summary>
    public IReadOnlyDictionary<string, long> LastActive => _lastActive;

    /// <summary>How many close requests a window took.</summary>
    public int QuitCount { get; private set; }

    /// <summary>Whether the coarse timer is scheduled.</summary>
    public bool IsTicking => _tick is not null;

    /// <summary>Applies new settings: turning on starts every app's clock now and the tick; off stops both.</summary>
    public void Apply(AutoQuitSettings next)
    {
        ArgumentNullException.ThrowIfNull(next);
        var wasEnabled = Settings.IsEnabled;
        Settings = next;
        if (next.IsEnabled && !wasEnabled)
        {
            _lastActive.Clear();
            Seen(source.RunningApps());
            _lastPass = _clock();
            ScheduleTick();
        }
        else if (!next.IsEnabled)
        {
            Stop();
        }
    }

    /// <summary>An app came to the front.</summary>
    public void Activated(string? appId)
    {
        if (Settings.IsEnabled && !string.IsNullOrEmpty(appId))
        {
            _lastActive[appId] = _clock();
        }
    }

    /// <summary>The machine woke: every clock restarts, since the tick count ran on through the sleep.</summary>
    public void Resumed()
    {
        if (!Settings.IsEnabled)
        {
            return;
        }
        var now = _clock();
        _lastPass = now;
        foreach (var key in _lastActive.Keys.ToList())
        {
            _lastActive[key] = now;
        }
    }

    /// <summary>Stops the tick and forgets every clock.</summary>
    public void Stop()
    {
        _tick?.Dispose();
        _tick = null;
        _lastActive.Clear();
    }

    /// <summary>One pass; public for the tests and a manual check.</summary>
    public void Check()
    {
        if (!Settings.IsEnabled)
        {
            return;
        }
        var apps = source.RunningApps();
        var now = _clock();
        if (now - _lastPass > (long)WakeGap.TotalMilliseconds)
        {
            _lastPass = now;
            foreach (var key in _lastActive.Keys.ToList())
            {
                _lastActive[key] = now;
            }
            Seen(apps);
            return;
        }
        _lastPass = now;
        var front = source.FrontmostAppId();
        if (front is not null)
        {
            _lastActive[front] = now;
        }
        Seen(apps);
        var running = new HashSet<string>(apps.Select(a => a.AppId), StringComparer.OrdinalIgnoreCase);
        foreach (var gone in _lastActive.Keys.Where(k => !running.Contains(k)).ToList())
        {
            _ = _lastActive.Remove(gone);
        }
        var idle = IdleAppPlanner.AppsToQuit(apps, _lastActive, now, Settings, ownAppId, _ownPid, front);
        foreach (var app in idle)
        {
            if (source.RequestClose(app))
            {
                QuitCount++;
            }
            // Restart the clock: an app that keeps a save prompt open is asked again only after a full timeout.
            _lastActive[app.AppId] = now;
        }
        if (idle.Count > 0)
        {
            AppLog.Info($"auto_quit: asked {idle.Count} idle app(s) to close");
        }
    }

    private void Seen(IReadOnlyList<IdleAppCandidate> apps)
    {
        var now = _clock();
        foreach (var app in apps)
        {
            if (app.IsRegular && !_lastActive.ContainsKey(app.AppId))
            {
                _lastActive[app.AppId] = now;
            }
        }
    }

    private void ScheduleTick()
    {
        _tick?.Dispose();
        _tick = timers.Once(Tick, () =>
        {
            _tick = null;
            if (!Settings.IsEnabled)
            {
                return;
            }
            Check();
            ScheduleTick();
        });
    }
}
