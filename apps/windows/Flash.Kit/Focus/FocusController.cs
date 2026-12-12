using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.Kit.Focus;

/// <summary>The core's Focus calls; production goes through <see cref="ICoreClient"/>, the tests fake it.</summary>
public interface IFocusCore
{
    /// <summary>The state payload.</summary>
    string State();

    /// <summary>Runs one command; throws <see cref="FlashException"/> when the core refuses it.</summary>
    string Command(string json);
}

/// <summary><see cref="IFocusCore"/> over the core client.</summary>
public sealed class CoreFocus(ICoreClient core) : IFocusCore
{
    /// <inheritdoc />
    public string State() => core.FocusStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.FocusCommandJson(json);
}

/// <summary>Starts apps again after a session; the app uses the shell, the tests record.</summary>
public interface IFocusRelauncher
{
    /// <summary>Opens <paramref name="target"/> (a path, an exe name or a shell:AppsFolder link); false when refused.</summary>
    bool Launch(string target);
}

/// <summary>The tools a session may turn on with it: Focus Dimmer, Ambient Noise and the floating timer.</summary>
public interface IFocusPairedTools
{
    /// <summary>Whether the dimmer is on.</summary>
    bool DimmerOn { get; }

    /// <summary>Turns the dimmer on or off.</summary>
    void SetDimmer(bool on);

    /// <summary>Whether ambient noise plays.</summary>
    bool AmbientPlaying { get; }

    /// <summary>Starts or stops ambient noise.</summary>
    void SetAmbient(bool on);

    /// <summary>Whether the floating timer runs.</summary>
    bool TimerRunning { get; }

    /// <summary>Starts a countdown.</summary>
    void StartTimer(int seconds, string label);

    /// <summary>Stops the timer and hides it.</summary>
    void StopTimer();
}

/// <summary>What the tray shows for a running session.</summary>
/// <param name="Title">The countdown line.</param>
/// <param name="IsPaused">Whether the session is paused (the item reads Resume).</param>
/// <param name="CanSnooze">Whether the policy allows a snooze.</param>
public sealed record FocusTrayStatus(string Title, bool IsPaused, bool CanSnooze);

/// <summary>Where to open an app again: its saved path, its AUMID through the Apps folder, else its exe name,
/// which the shell resolves through App Paths.</summary>
public static class FocusRestore
{
    /// <summary>The shell target for <paramref name="app"/>, or null when nothing names it.</summary>
    public static string? LaunchTarget(RestoreApp app)
    {
        if (!string.IsNullOrWhiteSpace(app.LaunchPath))
        {
            return app.LaunchPath.Trim();
        }
        var id = app.AppId.Trim();
        if (id.Length == 0)
        {
            return null;
        }
        return id.Contains('!', StringComparison.Ordinal) ? @"shell:AppsFolder\" + id : id;
    }

    /// <summary>The lower-case file name of a path (either separator), or empty.</summary>
    public static string FileName(string path) => path[(path.LastIndexOfAny(['\\', '/']) + 1)..].ToLowerInvariant();

    /// <summary>The name shown for a closed app: its executable's file name without the extension, else its id.
    /// Both separators are taken, as a recorded path is a Windows one wherever this runs.</summary>
    public static string DisplayName(string path, string appId)
    {
        var file = path[(path.LastIndexOfAny(['\\', '/']) + 1)..];
        var dot = file.LastIndexOf('.');
        var stem = dot > 0 ? file[..dot] : file;
        return stem.Length > 0 ? stem : appId;
    }
}

/// <summary>
/// Flash Focus on Windows. The core owns the session and the rules; this enforces them: when an app comes to
/// the front (and once a second while a session runs) it asks the core whether the app is blocked and, if so,
/// asks the app's windows to close (WM_CLOSE, so unsaved work still asks; no process is ever killed) and
/// records it for restore. When the session ends, however it ends, the closed apps open again and the tools
/// the session turned on are turned off. Nothing ticks while no session exists.
/// </summary>
public sealed class FocusController
{
    /// <summary>The tick while a session exists.</summary>
    public static readonly TimeSpan Tick = TimeSpan.FromSeconds(1);

    /// <summary>The least time between two close requests to the same app.</summary>
    public static readonly TimeSpan CloseGap = TimeSpan.FromSeconds(3);

    private readonly IFocusCore _core;
    private readonly IRunningAppsSource _apps;
    private readonly IFocusRelauncher _launcher;
    private readonly IFocusPairedTools _tools;
    private readonly IUiTimers _timers;
    private readonly Func<uint, string?> _launchPathOf;
    private readonly Func<bool> _restoreEnabled;
    private readonly Func<long> _clock;
    private readonly Action<string> _status;
    private readonly string? _ownAppId;
    private readonly Dictionary<string, long> _lastClose = new(StringComparer.OrdinalIgnoreCase);
    private IReadOnlyList<RestoreApp> _pendingRestore = [];
    private IDisposable? _tick;
    private bool _pairedDimmer;
    private bool _pairedAmbient;
    private bool _pairedTimer;

    /// <summary>A controller over the core and the app's seams.</summary>
    /// <param name="core">The core's Focus calls.</param>
    /// <param name="apps">Running apps and the gentle close.</param>
    /// <param name="launcher">Starts apps again.</param>
    /// <param name="tools">The pairable tools.</param>
    /// <param name="timers">UI-thread timers.</param>
    /// <param name="status">Shows a short status line (never blocks).</param>
    /// <param name="launchPathOf">The executable path of a process, or null.</param>
    /// <param name="restoreEnabled">Reads <c>focus.restore_terminated_apps</c>.</param>
    /// <param name="ownAppId">Flash's own app id, never closed.</param>
    /// <param name="clockMs">A monotonic clock in ms.</param>
    public FocusController(
        IFocusCore core,
        IRunningAppsSource apps,
        IFocusRelauncher launcher,
        IFocusPairedTools tools,
        IUiTimers timers,
        Action<string> status,
        Func<uint, string?>? launchPathOf = null,
        Func<bool>? restoreEnabled = null,
        string? ownAppId = null,
        Func<long>? clockMs = null)
    {
        _core = core;
        _apps = apps;
        _launcher = launcher;
        _tools = tools;
        _timers = timers;
        _status = line =>
        {
            LastLine = line;
            status(line);
        };
        _launchPathOf = launchPathOf ?? (_ => null);
        _restoreEnabled = restoreEnabled ?? (() => true);
        _ownAppId = ownAppId;
        _clock = clockMs ?? (() => Environment.TickCount64);
    }

    /// <summary>The last state the core gave.</summary>
    public FocusState Current { get; private set; } = FocusState.Idle;

    /// <summary>The last status line a command or an enforcement gave.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Raised after the state changed (redraw the tray, the settings page, the watcher).</summary>
    public event Action? Changed;

    /// <summary>Whether the one-second tick is scheduled.</summary>
    public bool IsTicking => _tick is not null;

    /// <summary>Whether app switches matter now (a session that may block).</summary>
    public bool NeedsForegroundWatch => Current.Status is FocusStatus.Active or FocusStatus.Snoozed;

    /// <summary>How many close requests a window took this run.</summary>
    public int ClosedCount { get; private set; }

    /// <summary>Reads the state again (start-up, a FocusChanged event).</summary>
    public void Refresh()
    {
        try
        {
            Transition(FocusJson.State(_core.State()), null);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"focus state not read kind={e.Kind}");
        }
    }

    /// <summary>Starts a session from a category (null: the core's first) and a length (null: the default).</summary>
    public bool Start(string? categoryId = null, int? minutes = null) => Run(FocusJson.Start(categoryId, minutes), state: true, "Focus started");

    /// <summary>Starts a session when idle, completes it when running.</summary>
    public void Toggle()
    {
        if (Send(FocusJson.Op("toggle")) is not { } json)
        {
            return;
        }
        var answer = FocusJson.Transition(json);
        var completed = answer.Action == "completed";
        Transition(answer.State, completed ? answer.RestoreApps : null);
        _status(completed ? "Focus complete" : "Focus started");
    }

    /// <summary>Pauses a running session, or resumes a paused one.</summary>
    public void PauseOrResume()
    {
        if (!Current.IsRunning)
        {
            Refresh();
        }
        if (!Current.IsRunning)
        {
            _status("No Focus session is running");
            return;
        }
        if (Current.Status == FocusStatus.Paused)
        {
            _ = Run(FocusJson.Op("resume"), state: true, "Focus resumed");
        }
        else
        {
            _ = Run(FocusJson.Op("pause"), state: true, "Focus paused");
        }
    }

    /// <summary>Snoozes enforcement for the policy's length (or fewer minutes).</summary>
    public bool Snooze(int? minutes = null) => Run(FocusJson.Snooze(minutes), state: true, "Focus snoozed");

    /// <summary>Adds (or with a negative number takes) minutes from the session.</summary>
    public bool AddMinutes(int minutes) => Run(FocusJson.AddMinutes(minutes), state: true, minutes >= 0 ? $"Added {minutes} min to Focus" : "Focus shortened");

    /// <summary>Ends the session now.</summary>
    public void Complete()
    {
        if (Send(FocusJson.Op("complete")) is not { } json)
        {
            return;
        }
        var answer = FocusJson.Transition(json);
        Transition(answer.State, answer.RestoreApps);
        _status("Focus complete");
    }

    /// <summary>An app came to the front.</summary>
    public void Foreground(string? appId)
    {
        if (NeedsForegroundWatch)
        {
            Enforce(appId);
        }
    }

    /// <summary>The tray items for the session, or null when the tray shows none.</summary>
    public FocusTrayStatus? TrayStatus(bool showCountdown) =>
        showCountdown && Current.IsRunning
            ? new FocusTrayStatus(Current.StatusTitle.Length > 0 ? Current.StatusTitle : "Focus", Current.Status == FocusStatus.Paused, Current.CanSnooze)
            : null;

    /// <summary>The tray icon's tooltip.</summary>
    public string TrayTooltip(bool showCountdown) =>
        showCountdown && Current.IsRunning && Current.StatusTitle.Length > 0 ? "Flash · " + Current.StatusTitle : "Flash";

    /// <summary>Runs one tray command; false for a command that is not Focus's.</summary>
    public bool RunTray(TrayCommand command)
    {
        switch (command)
        {
            case TrayCommand.FocusPauseResume:
                PauseOrResume();
                return true;
            case TrayCommand.FocusSnooze:
                _ = Snooze();
                return true;
            case TrayCommand.FocusComplete:
                Complete();
                return true;
            default:
                return false;
        }
    }

    /// <summary>One tick: the core advances snooze and expiry, and the app in front is checked again.</summary>
    public void OnTick()
    {
        if (Send(FocusJson.Op("tick")) is not { } json)
        {
            return;
        }
        var answer = FocusJson.Transition(json);
        Transition(answer.State, answer.Completed ? answer.RestoreApps : null);
        if (answer.Completed)
        {
            _status("Focus complete");
        }
        if (NeedsForegroundWatch)
        {
            Enforce(_apps.FrontmostAppId());
        }
    }

    /// <summary>Stops the tick and puts back what the session turned on (the app is quitting).</summary>
    public void Stop()
    {
        _tick?.Dispose();
        _tick = null;
        Unpair();
    }

    private void Enforce(string? appId)
    {
        if (string.IsNullOrWhiteSpace(appId)
            || string.Equals(appId, _ownAppId, StringComparison.OrdinalIgnoreCase)
            || IdleAppPlanner.NeverQuit.Contains(appId))
        {
            return;
        }
        var now = _clock();
        if (_lastClose.TryGetValue(appId, out var last) && now - last < (long)CloseGap.TotalMilliseconds)
        {
            return;
        }
        // A packaged app is named by its AUMID, while categories list exe names: it is judged by both, blocked in
        // Block mode when either is listed, and in Allow mode only when neither is.
        var packaged = appId.Contains('!', StringComparison.Ordinal);
        IdleAppCandidate app = default;
        var exePath = "";
        if (packaged)
        {
            app = Find(appId);
            exePath = app.AppId is null ? "" : _launchPathOf(app.ProcessId) ?? "";
        }
        var exe = FocusRestore.FileName(exePath);
        var names = packaged && exe.Length > 0 ? new[] { appId, exe } : [appId];
        bool blocked;
        try
        {
            var answers = names.Select(n => FocusJson.Blocked(_core.Command(FocusJson.ShouldBlock(n)))).ToList();
            blocked = Current.Mode == FocusValues.Allow ? answers.All(b => b) : answers.Any(b => b);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"focus check failed kind={e.Kind}");
            return;
        }
        if (!blocked)
        {
            return;
        }
        if (!packaged)
        {
            app = Find(appId);
        }
        if (app.AppId is null)
        {
            return;
        }
        _lastClose[appId] = now;
        // A packaged app opens again through its AUMID: its exe under WindowsApps cannot be started directly.
        var path = packaged ? "" : _launchPathOf(app.ProcessId) ?? "";
        var display = packaged ? exePath : path;
        if (!_apps.RequestClose(app))
        {
            return;
        }
        ClosedCount++;
        var name = FocusRestore.DisplayName(display, appId);
        try
        {
            _ = _core.Command(FocusJson.PushTerminated(new RestoreApp(appId, path, name)));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"focus restore not recorded kind={e.Kind}");
        }
        AppLog.Info("focus: asked one blocked app to close");
        _status($"Focus closed {name}");
    }

    private IdleAppCandidate Find(string appId) =>
        _apps.RunningApps().FirstOrDefault(a => string.Equals(a.AppId, appId, StringComparison.OrdinalIgnoreCase));

    private bool Run(string command, bool state, string done)
    {
        if (Send(command) is not { } json)
        {
            return false;
        }
        if (state)
        {
            Transition(FocusJson.State(json), null);
        }
        _status(done);
        return true;
    }

    private string? Send(string command)
    {
        try
        {
            return _core.Command(command);
        }
        catch (FlashException e)
        {
            // The core's line says why (no session, strict snooze); it is shown, never logged with user data.
            _status(e.Message);
            AppLog.Warn($"focus command refused kind={e.Kind}");
            return null;
        }
    }

    // Every way a session ends passes here: the core's own completion carries its restore list; an end the core
    // found during another call (a state read, a block check) left only the list seen last, honoured here
    // under the same setting the core applies.
    private void Transition(FocusState next, IReadOnlyList<RestoreApp>? restoreFromCore)
    {
        var wasRunning = Current.IsRunning;
        if (next.IsRunning)
        {
            _pendingRestore = next.RestoreApps;
        }
        Current = next;
        if (wasRunning && !next.IsRunning)
        {
            var restore = restoreFromCore ?? (_restoreEnabled() ? _pendingRestore : []);
            _pendingRestore = [];
            _lastClose.Clear();
            Relaunch(restore);
            Unpair();
        }
        else if (!wasRunning && next.IsRunning)
        {
            Pair(next);
        }
        Reschedule();
        Changed?.Invoke();
    }

    private void Relaunch(IReadOnlyList<RestoreApp> apps)
    {
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var opened = 0;
        foreach (var app in apps)
        {
            if (FocusRestore.LaunchTarget(app) is { } target && seen.Add(app.AppId) && _launcher.Launch(target))
            {
                opened++;
            }
        }
        if (opened > 0)
        {
            AppLog.Info($"focus: opened {opened} app(s) again");
        }
    }

    private void Pair(FocusState state)
    {
        if (state.PairDimmer && !_tools.DimmerOn)
        {
            _tools.SetDimmer(true);
            _pairedDimmer = true;
        }
        if (state.PairAmbient && !_tools.AmbientPlaying)
        {
            _tools.SetAmbient(true);
            _pairedAmbient = true;
        }
        if (state.PairPomodoro && !_tools.TimerRunning && state.RemainingSeconds > 0)
        {
            _tools.StartTimer((int)Math.Min(state.RemainingSeconds, int.MaxValue), state.CategoryName.Length > 0 ? state.CategoryName : "Focus");
            _pairedTimer = true;
        }
    }

    // Only what the session itself turned on goes off; a tool the user had on before stays as it was.
    private void Unpair()
    {
        if (_pairedDimmer && _tools.DimmerOn)
        {
            _tools.SetDimmer(false);
        }
        if (_pairedAmbient && _tools.AmbientPlaying)
        {
            _tools.SetAmbient(false);
        }
        if (_pairedTimer && _tools.TimerRunning)
        {
            _tools.StopTimer();
        }
        _pairedDimmer = _pairedAmbient = _pairedTimer = false;
    }

    private void Reschedule()
    {
        if (!Current.IsRunning)
        {
            _tick?.Dispose();
            _tick = null;
            return;
        }
        if (_tick is not null)
        {
            return;
        }
        _tick = _timers.Once(Tick, () =>
        {
            _tick = null;
            OnTick();
            Reschedule();
        });
    }
}
