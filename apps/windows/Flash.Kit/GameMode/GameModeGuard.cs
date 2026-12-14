using System.Globalization;

namespace Flash.Kit.GameMode;

/// <summary>The shell's answer to SHQueryUserNotificationState, with the QUERY_USER_NOTIFICATION_STATE values.</summary>
public enum UserNotificationState
{
    /// <summary>The call failed or has not run.</summary>
    Unknown = 0,
    /// <summary>A screen saver, a lock or another user's session (QUNS_NOT_PRESENT).</summary>
    NotPresent = 1,
    /// <summary>A full-screen app is running or presentation settings are on (QUNS_BUSY).</summary>
    Busy = 2,
    /// <summary>An exclusive-mode Direct3D app is running (QUNS_RUNNING_D3D_FULL_SCREEN).</summary>
    RunningD3DFullScreen = 3,
    /// <summary>Presentation settings block notifications (QUNS_PRESENTATION_MODE).</summary>
    PresentationMode = 4,
    /// <summary>Nothing blocks notifications (QUNS_ACCEPTS_NOTIFICATIONS).</summary>
    AcceptsNotifications = 5,
    /// <summary>The first hour after a new sign-in (QUNS_QUIET_TIME).</summary>
    QuietTime = 6,
    /// <summary>A Store app is running (QUNS_APP).</summary>
    App = 7,
}

/// <summary>What the foreground looks like at one moment.</summary>
/// <param name="Notification">The shell's notification state.</param>
/// <param name="IsForegroundFullscreen">Whether the foreground window covers its whole monitor.</param>
/// <param name="ForegroundProcess">The foreground window's executable name ("game.exe"), or null.</param>
/// <param name="IsOwnOrShell">Whether the foreground is Flash itself or the desktop: neither is ever a game.</param>
public readonly record struct GameModeProbe(
    UserNotificationState Notification,
    bool IsForegroundFullscreen,
    string? ForegroundProcess,
    bool IsOwnOrShell = false);

/// <summary>Reads the foreground and says when it may have changed (Win32 in the app, a fake in the tests).</summary>
public interface IGameModeDetector : IDisposable
{
    /// <summary>Raised on the thread that started the detector when the foreground may have changed.</summary>
    event Action? Changed;

    /// <summary>Starts watching; false when the watch could not be set up.</summary>
    bool Start();

    /// <summary>Stops watching.</summary>
    void Stop();

    /// <summary>Reads the foreground now.</summary>
    GameModeProbe Probe();
}

/// <summary>The guard's settings.</summary>
/// <param name="Enabled">Whether the guard runs at all (on by default).</param>
/// <param name="Excluded">Executable names the guard never treats as games, lower case with ".exe".</param>
public sealed record GameModeSettings(bool Enabled, IReadOnlyList<string> Excluded)
{
    /// <summary>On, with nothing excluded.</summary>
    public static GameModeSettings Default { get; } = new(true, []);

    /// <summary>The most names the exclusion list keeps.</summary>
    public const int MaxExcluded = 64;

    /// <summary>The exclusion list as the settings field shows it.</summary>
    public string ExcludedText => string.Join(", ", Excluded);

    /// <summary>A process name the way the list stores it: trimmed, lower case, with ".exe"; null when empty
    /// or not a bare file name.</summary>
    public static string? NormalizeProcess(string? name)
    {
        var trimmed = name?.Trim().Trim('"').Trim();
        if (string.IsNullOrEmpty(trimmed) || trimmed.IndexOfAny(['\\', '/', ':', '*', '?', '<', '>', '|']) >= 0)
        {
            return null;
        }
        var lower = trimmed.ToLowerInvariant();
        return lower.EndsWith(".exe", StringComparison.Ordinal) ? lower : lower + ".exe";
    }

    /// <summary>Parses a comma, semicolon or line separated list into distinct normalized names.</summary>
    public static IReadOnlyList<string> ParseExcluded(string? text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return [];
        }
        var names = new List<string>();
        foreach (var part in text.Split([',', ';', '\n', '\r'], StringSplitOptions.RemoveEmptyEntries))
        {
            if (NormalizeProcess(part) is { } name && !names.Contains(name, StringComparer.Ordinal) && names.Count < MaxExcluded)
            {
                names.Add(name);
            }
        }
        return names;
    }

    /// <summary>Whether <paramref name="process"/> is on the exclusion list.</summary>
    public bool IsExcluded(string? process) =>
        NormalizeProcess(process) is { } name && Excluded.Contains(name, StringComparer.Ordinal);
}

/// <summary>
/// The Game Mode Guard: while a fullscreen game is in front, Flash's global hotkeys step aside so the game gets
/// every key. It decides from the shell's notification state and the foreground window's bounds, re-reads only
/// when the detector says the foreground may have changed (no polling loop), and exposes
/// <see cref="IsGameModeActive"/> with <see cref="ActiveChanged"/> for any surface that hides during games.
/// Runs on the UI thread.
/// </summary>
public sealed class GameModeGuard : IDisposable
{
    private readonly IGameModeDetector _detector;
    private readonly IGameModeStore _store;
    private bool _watching;
    private bool _disposed;

    /// <summary>A guard over <paramref name="detector"/> with its settings in <paramref name="store"/>.</summary>
    public GameModeGuard(IGameModeDetector detector, IGameModeStore store)
    {
        _detector = detector;
        _store = store;
        Settings = store.Load();
        _detector.Changed += Evaluate;
    }

    /// <summary>Whether a fullscreen game holds the foreground now (always false while the guard is off).</summary>
    public bool IsGameModeActive { get; private set; }

    /// <summary>The settings in force.</summary>
    public GameModeSettings Settings { get; private set; }

    /// <summary>Whether the detector is watching the foreground.</summary>
    public bool IsWatching => _watching;

    /// <summary>Raised with the new value whenever <see cref="IsGameModeActive"/> changes.</summary>
    public event Action<bool>? ActiveChanged;

    /// <summary>Raised after the settings change.</summary>
    public event Action? SettingsChanged;

    /// <summary>Whether <paramref name="probe"/> shows a game Flash should step aside for.</summary>
    public static bool IsGame(GameModeProbe probe, GameModeSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        if (!settings.Enabled || probe.IsOwnOrShell || settings.IsExcluded(probe.ForegroundProcess))
        {
            return false;
        }
        // Exclusive-mode Direct3D is a game on its own; a borderless game is a busy state whose foreground
        // window covers its monitor (busy alone is also presentation settings, which are not a game).
        return probe.Notification switch
        {
            UserNotificationState.RunningD3DFullScreen => true,
            UserNotificationState.Busy => probe.IsForegroundFullscreen,
            _ => false,
        };
    }

    /// <summary>Starts watching when the guard is on.</summary>
    public void Start()
    {
        if (_disposed)
        {
            return;
        }
        Watch(Settings.Enabled);
        Evaluate();
    }

    /// <summary>Reads the foreground and updates <see cref="IsGameModeActive"/>.</summary>
    public void Evaluate()
    {
        if (_disposed)
        {
            return;
        }
        var active = false;
        if (Settings.Enabled && _watching)
        {
            try
            {
                active = IsGame(_detector.Probe(), Settings);
            }
            catch (InvalidOperationException)
            {
                active = false;
            }
        }
        SetActive(active);
    }

    /// <summary>Turns the guard on or off and saves it.</summary>
    public void SetEnabled(bool enabled)
    {
        if (Settings.Enabled == enabled)
        {
            return;
        }
        Apply(Settings with { Enabled = enabled });
    }

    /// <summary>Flips the guard and returns the status line.</summary>
    public string Toggle()
    {
        SetEnabled(!Settings.Enabled);
        return StatusLine(Settings.Enabled);
    }

    /// <summary>Replaces the exclusion list from the settings field's text and saves it.</summary>
    public void SetExcluded(string? text)
    {
        var parsed = GameModeSettings.ParseExcluded(text);
        if (parsed.SequenceEqual(Settings.Excluded, StringComparer.Ordinal))
        {
            return;
        }
        Apply(Settings with { Excluded = parsed });
    }

    /// <summary>The line the toggle command shows.</summary>
    public static string StatusLine(bool enabled) => enabled ? "Game Mode Guard on" : "Game Mode Guard off";

    /// <summary>A count-only log line: never a process name.</summary>
    public string LogLine() => string.Create(CultureInfo.InvariantCulture,
        $"game_mode enabled={(Settings.Enabled ? 1 : 0)} watching={(_watching ? 1 : 0)} active={(IsGameModeActive ? 1 : 0)} excluded={Settings.Excluded.Count}");

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _detector.Changed -= Evaluate;
        Watch(false);
        _detector.Dispose();
        _disposed = true;
        SetActive(false);
    }

    private void Apply(GameModeSettings settings)
    {
        Settings = settings;
        _store.Save(settings);
        if (!_disposed)
        {
            Watch(settings.Enabled);
            Evaluate();
        }
        SettingsChanged?.Invoke();
    }

    private void Watch(bool on)
    {
        if (on && !_watching)
        {
            _watching = _detector.Start();
        }
        else if (!on && _watching)
        {
            _detector.Stop();
            _watching = false;
        }
    }

    private void SetActive(bool active)
    {
        if (IsGameModeActive == active)
        {
            return;
        }
        IsGameModeActive = active;
        ActiveChanged?.Invoke(active);
    }
}
