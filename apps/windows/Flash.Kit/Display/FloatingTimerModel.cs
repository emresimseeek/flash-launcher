using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared limits, presets, and pill layout constants for Floating Timer and Stopwatch HUD.</summary>
public static class FloatingTimerMetrics
{
    /// <summary>Minimum countdown duration in seconds.</summary>
    public const int MinCountdownSeconds = 10;

    /// <summary>Maximum countdown duration in seconds (8 hours).</summary>
    public const int MaxCountdownSeconds = 28_800;

    /// <summary>Default focus countdown duration in seconds (25 minutes).</summary>
    public const int DefaultCountdownSeconds = 1_500;

    /// <summary>Maximum number of recorded stopwatch laps.</summary>
    public const int MaxLaps = 20;

    /// <summary>Timer refresh cadence in milliseconds while actively running.</summary>
    public const int TickIntervalMs = 100;

    /// <summary>Default floating pill width in effective pixels.</summary>
    public const double PillWidth = 440.0;

    /// <summary>Default floating pill height in effective pixels.</summary>
    public const double PillHeight = 56.0;

    /// <summary>Margin kept inside the monitor work area when docking the pill.</summary>
    public const double ScreenMargin = 20.0;
}

/// <summary>Operating mode of the floating timer HUD.</summary>
public enum FloatingTimerMode
{
    /// <summary>Counts down from a configured target duration to zero.</summary>
    Countdown,

    /// <summary>Counts up indefinitely with optional lap recording.</summary>
    Stopwatch,
}

/// <summary>Lifecycle state of the floating timer engine.</summary>
public enum FloatingTimerState
{
    /// <summary>Ready to start from initial target or zero.</summary>
    Idle,

    /// <summary>Actively advancing via monotonic timestamps.</summary>
    Running,

    /// <summary>Paused with zero active timer ticks.</summary>
    Paused,

    /// <summary>Countdown reached zero.</summary>
    Completed,
}

/// <summary>Integer screen rectangle for docking the floating timer pill.</summary>
public readonly record struct FloatingTimerBounds(int X, int Y, int Width, int Height);

/// <summary>Supported launcher actions for Floating Timer and Stopwatch HUD.</summary>
public enum FloatingTimerActionKind
{
    /// <summary>Toggle the floating timer pill visibility.</summary>
    ToggleHud,

    /// <summary>Start a 25-minute focus countdown.</summary>
    Focus25,

    /// <summary>Start a 5-minute break countdown.</summary>
    Break5,

    /// <summary>Start a 15-minute sprint countdown.</summary>
    Sprint15,

    /// <summary>Start a 45-minute deep-work countdown.</summary>
    Deep45,

    /// <summary>Start the floating stopwatch.</summary>
    Stopwatch,
}

/// <summary>Shared action metadata for Floating Timer and Stopwatch HUD.</summary>
public static class FloatingTimerAction
{
    /// <summary>Display title for toggling the floating timer pill.</summary>
    public const string ToggleTitle = "Floating Timer HUD";

    private const string ToggleIcon = "flash.floating_timer.toggle";
    private const string Focus25Icon = "flash.floating_timer.focus25";
    private const string Break5Icon = "flash.floating_timer.break5";
    private const string Sprint15Icon = "flash.floating_timer.sprint15";
    private const string Deep45Icon = "flash.floating_timer.deep45";
    private const string StopwatchIcon = "flash.floating_timer.stopwatch";

    /// <summary>Creates the synthetic actions-panel entries for Floating Timer and Stopwatch.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('T', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Timer: Focus 25m",
                Footer: "Focus 25m",
                NamesFrontApp: false,
                Icon: Focus25Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Timer: Break 5m",
                Footer: "Break 5m",
                NamesFrontApp: false,
                Icon: Break5Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Timer: Sprint 15m",
                Footer: "Sprint 15m",
                NamesFrontApp: false,
                Icon: Sprint15Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Timer: Deep 45m",
                Footer: "Deep 45m",
                NamesFrontApp: false,
                Icon: Deep45Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Timer: Stopwatch",
                Footer: "Stopwatch",
                NamesFrontApp: false,
                Icon: StopwatchIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Floating Timer entry.</summary>
    public static FloatingTimerActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => FloatingTimerActionKind.ToggleHud,
            Focus25Icon => FloatingTimerActionKind.Focus25,
            Break5Icon => FloatingTimerActionKind.Break5,
            Sprint15Icon => FloatingTimerActionKind.Sprint15,
            Deep45Icon => FloatingTimerActionKind.Deep45,
            StopwatchIcon => FloatingTimerActionKind.Stopwatch,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Floating Timer HUD tests.</summary>
public interface IFloatingTimerDriver
{
    /// <summary>Shows the floating pill window.</summary>
    void ShowHud();

    /// <summary>Refreshes the visible pill contents.</summary>
    void UpdateHud();

    /// <summary>Hides the floating pill window.</summary>
    void HideHud();

    /// <summary>Enables or disables the UI tick timer (must be false when paused or idle).</summary>
    void SetTicking(bool active);
}

/// <summary>Pure C# drift-free monotonic countdown timer and stopwatch engine.</summary>
public sealed class FloatingTimerModel
{
    private readonly List<long> _laps = new(FloatingTimerMetrics.MaxLaps);
    private long _lastTickMs;

    /// <summary>Current mode (<see cref="FloatingTimerMode.Countdown"/> or <see cref="FloatingTimerMode.Stopwatch"/>).</summary>
    public FloatingTimerMode Mode { get; private set; } = FloatingTimerMode.Countdown;

    /// <summary>Current lifecycle state.</summary>
    public FloatingTimerState State { get; private set; } = FloatingTimerState.Idle;

    /// <summary>Configured countdown target in milliseconds.</summary>
    public long TargetMs { get; private set; } = FloatingTimerMetrics.DefaultCountdownSeconds * 1_000L;

    /// <summary>Remaining countdown duration in milliseconds.</summary>
    public long RemainingMs { get; private set; } = FloatingTimerMetrics.DefaultCountdownSeconds * 1_000L;

    /// <summary>Elapsed stopwatch duration in milliseconds.</summary>
    public long ElapsedMs { get; private set; }

    /// <summary>Short display label for the active countdown preset.</summary>
    public string Label { get; private set; } = "Focus 25m";

    /// <summary>True only on the exact tick where a countdown transitions to zero.</summary>
    public bool JustCompleted { get; private set; }

    /// <summary>Recorded stopwatch laps in elapsed milliseconds (capped at 20).</summary>
    public IReadOnlyList<long> Laps => _laps;

    /// <summary>Normalized progress in <c>[0.0, 1.0]</c> for the thin pill progress bar.</summary>
    public double Progress01 =>
        Mode == FloatingTimerMode.Countdown
            ? TargetMs > 0 ? Math.Clamp((double)(TargetMs - RemainingMs) / TargetMs, 0.0, 1.0) : 0.0
            : (ElapsedMs % 60_000L) / 60_000.0;

    /// <summary>Clamps custom countdown durations to <c>[10, 28800]</c> seconds.</summary>
    public static int ClampCountdownSeconds(int seconds) =>
        Math.Clamp(seconds, FloatingTimerMetrics.MinCountdownSeconds, FloatingTimerMetrics.MaxCountdownSeconds);

    /// <summary>Formats milliseconds as <c>MM:SS</c>, <c>H:MM:SS</c> (when &gt;= 1 hour), or <c>MM:SS.t</c> with tenths.</summary>
    public static string FormatClock(long ms, bool includeTenths = false)
    {
        var safeMs = Math.Max(0L, ms);
        if (includeTenths)
        {
            var totalTenths = safeMs / 100L;
            var tenths = totalTenths % 10L;
            var totalSec = totalTenths / 10L;
            var sec = totalSec % 60L;
            var totalMin = totalSec / 60L;
            var min = totalMin % 60L;
            var hours = totalMin / 60L;
            return hours > 0
                ? string.Create(CultureInfo.InvariantCulture, $"{hours}:{min:D2}:{sec:D2}.{tenths}")
                : string.Create(CultureInfo.InvariantCulture, $"{min:D2}:{sec:D2}.{tenths}");
        }

        // Round up partial countdown seconds so 0.1s shows 00:01 instead of premature 00:00.
        var displaySec = (safeMs + 999L) / 1_000L;
        var s = displaySec % 60L;
        var m = (displaySec / 60L) % 60L;
        var h = displaySec / 3_600L;
        return h > 0
            ? string.Create(CultureInfo.InvariantCulture, $"{h}:{m:D2}:{s:D2}")
            : string.Create(CultureInfo.InvariantCulture, $"{m:D2}:{s:D2}");
    }

    /// <summary>Formats the primary clock readout for the current mode.</summary>
    public string FormatReadout() =>
        Mode == FloatingTimerMode.Countdown
            ? FormatClock(RemainingMs, includeTenths: false)
            : FormatClock(ElapsedMs, includeTenths: true);

    /// <summary>Formats a concise status line (e.g. <c>"24:59 · Focus 25m"</c> or <c>"01:12.4 · 3 laps"</c>).</summary>
    public string FormatStatus()
    {
        if (Mode == FloatingTimerMode.Countdown)
        {
            var suffix = State == FloatingTimerState.Completed ? "Done" : Label;
            return $"{FormatReadout()} \u00B7 {suffix}";
        }
        var lapLabel = _laps.Count == 1 ? "1 lap" : $"{_laps.Count.ToString(CultureInfo.InvariantCulture)} laps";
        return _laps.Count > 0
            ? $"{FormatReadout()} \u00B7 {lapLabel}"
            : $"{FormatReadout()} \u00B7 Stopwatch";
    }

    /// <summary>Configures a countdown preset or custom duration (clamped to 10..28800s).</summary>
    public void ConfigureCountdown(
        int seconds,
        string label,
        long nowMs,
        bool autoStart = true,
        IFloatingTimerDriver? driver = null)
    {
        var clamped = ClampCountdownSeconds(seconds);
        Mode = FloatingTimerMode.Countdown;
        TargetMs = clamped * 1_000L;
        RemainingMs = TargetMs;
        Label = string.IsNullOrWhiteSpace(label) ? $"{clamped / 60}m" : label;
        JustCompleted = false;
        if (autoStart)
        {
            Start(nowMs, driver);
        }
        else
        {
            State = FloatingTimerState.Idle;
            driver?.SetTicking(false);
            driver?.UpdateHud();
        }
    }

    /// <summary>Starts or resumes the active mode from monotonic timestamp <paramref name="nowMs"/>.</summary>
    public void Start(long nowMs, IFloatingTimerDriver? driver = null)
    {
        if (Mode == FloatingTimerMode.Countdown && RemainingMs <= 0)
        {
            RemainingMs = TargetMs;
        }
        JustCompleted = false;
        _lastTickMs = nowMs;
        State = FloatingTimerState.Running;
        driver?.ShowHud();
        driver?.SetTicking(true);
        driver?.UpdateHud();
    }

    /// <summary>Pauses playback after settling elapsed time up to <paramref name="nowMs"/>.</summary>
    public void Pause(long nowMs, IFloatingTimerDriver? driver = null)
    {
        if (State != FloatingTimerState.Running)
        {
            return;
        }
        Tick(nowMs, driver);
        if (State == FloatingTimerState.Running)
        {
            State = FloatingTimerState.Paused;
            driver?.SetTicking(false);
            driver?.UpdateHud();
        }
    }

    /// <summary>Toggles between running and paused states.</summary>
    public void TogglePlayPause(long nowMs, IFloatingTimerDriver? driver = null)
    {
        if (State == FloatingTimerState.Running)
        {
            Pause(nowMs, driver);
        }
        else
        {
            Start(nowMs, driver);
        }
    }

    /// <summary>Resets the active mode back to its initial state and stops ticking.</summary>
    public void Reset(IFloatingTimerDriver? driver = null)
    {
        JustCompleted = false;
        State = FloatingTimerState.Idle;
        if (Mode == FloatingTimerMode.Countdown)
        {
            RemainingMs = TargetMs;
        }
        else
        {
            ElapsedMs = 0;
            _laps.Clear();
        }
        driver?.SetTicking(false);
        driver?.UpdateHud();
    }

    /// <summary>Extends (or trims) the active countdown by <paramref name="deltaSeconds"/> (e.g. +60s or +300s).</summary>
    public void Extend(int deltaSeconds, IFloatingTimerDriver? driver = null)
    {
        if (Mode != FloatingTimerMode.Countdown)
        {
            return;
        }
        var maxMs = FloatingTimerMetrics.MaxCountdownSeconds * 1_000L;
        var nextRemaining = Math.Clamp(RemainingMs + (deltaSeconds * 1_000L), 0L, maxMs);
        RemainingMs = nextRemaining;
        if (nextRemaining > TargetMs)
        {
            TargetMs = nextRemaining;
        }
        JustCompleted = false;
        if (State == FloatingTimerState.Completed && RemainingMs > 0)
        {
            State = FloatingTimerState.Paused;
        }
        driver?.UpdateHud();
    }

    /// <summary>Records a stopwatch lap timestamp (capped at <see cref="FloatingTimerMetrics.MaxLaps"/>).</summary>
    public bool RecordLap(IFloatingTimerDriver? driver = null)
    {
        if (Mode != FloatingTimerMode.Stopwatch || _laps.Count >= FloatingTimerMetrics.MaxLaps)
        {
            return false;
        }
        _laps.Add(ElapsedMs);
        driver?.UpdateHud();
        return true;
    }

    /// <summary>Switches between Countdown and Stopwatch modes and resets ticking cleanly.</summary>
    public void SwitchMode(FloatingTimerMode mode, long nowMs, IFloatingTimerDriver? driver = null)
    {
        if (Mode == mode)
        {
            return;
        }
        Mode = mode;
        JustCompleted = false;
        _lastTickMs = nowMs;
        State = FloatingTimerState.Idle;
        if (mode == FloatingTimerMode.Countdown)
        {
            RemainingMs = TargetMs;
        }
        else
        {
            ElapsedMs = 0;
            _laps.Clear();
        }
        driver?.SetTicking(false);
        driver?.UpdateHud();
    }

    /// <summary>Advances the running timer using monotonic milliseconds with zero drift.</summary>
    public void Tick(long nowMs, IFloatingTimerDriver? driver = null)
    {
        JustCompleted = false;
        if (State != FloatingTimerState.Running)
        {
            return;
        }
        var delta = Math.Max(0L, nowMs - _lastTickMs);
        _lastTickMs = nowMs;
        if (delta == 0)
        {
            return;
        }

        if (Mode == FloatingTimerMode.Countdown)
        {
            var next = Math.Max(0L, RemainingMs - delta);
            var hitZero = RemainingMs > 0 && next == 0;
            RemainingMs = next;
            if (hitZero)
            {
                State = FloatingTimerState.Completed;
                JustCompleted = true;
                driver?.SetTicking(false);
            }
        }
        else
        {
            ElapsedMs += delta;
        }
        driver?.UpdateHud();
    }

    /// <summary>Stops ticking and hides the HUD on shutdown.</summary>
    public void Shutdown(IFloatingTimerDriver? driver = null)
    {
        JustCompleted = false;
        if (State == FloatingTimerState.Running)
        {
            State = FloatingTimerState.Paused;
        }
        driver?.SetTicking(false);
        driver?.HideHud();
    }

    /// <summary>Computes a top-right docked pill rectangle inside <paramref name="workArea"/>.</summary>
    public static FloatingTimerBounds TopRightBounds(FloatingTimerBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = FloatingTimerMetrics.ScreenMargin * s;
        var width = Math.Min(FloatingTimerMetrics.PillWidth * s, Math.Max(workArea.Width - margin, 260.0));
        var height = Math.Min(FloatingTimerMetrics.PillHeight * s, Math.Max(workArea.Height - margin, 44.0));
        var x = Math.Max(workArea.X, workArea.X + workArea.Width - width - margin);
        var y = Math.Max(workArea.Y, workArea.Y + margin);
        return new FloatingTimerBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }
}
