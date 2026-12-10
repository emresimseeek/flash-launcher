using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Built-in Calm Break presets.</summary>
public enum BreakCurtainPreset
{
    /// <summary>20-second eye rest (20-20-20 rule).</summary>
    EyeRest20s = 0,

    /// <summary>2-minute shoulder and posture stretch.</summary>
    Stretch2m = 1,

    /// <summary>5-minute mindful pause.</summary>
    Pause5m = 2,
}

/// <summary>Deterministic Box Breathing phase (4s inhale, 4s hold, 4s exhale, 2s rest).</summary>
public enum BreathPhase
{
    /// <summary>4-second inhale phase.</summary>
    Inhale = 0,

    /// <summary>4-second hold phase.</summary>
    Hold = 1,

    /// <summary>4-second exhale phase.</summary>
    Exhale = 2,

    /// <summary>2-second rest phase.</summary>
    Rest = 3,
}

/// <summary>Immutable snapshot of the current breathing phase and normalized progress.</summary>
/// <param name="Phase">Active breathing phase.</param>
/// <param name="PhaseProgress01">Normalized progress within the active phase (<c>0.0..1.0</c>).</param>
/// <param name="PhaseRemainingMs">Remaining milliseconds in the active phase.</param>
public readonly record struct BreathPhaseState(BreathPhase Phase, double PhaseProgress01, long PhaseRemainingMs);

/// <summary>Integer screen rectangle in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct BreakCurtainRect(int X, int Y, int Width, int Height)
{
    /// <summary>Right edge in pixels.</summary>
    public int Right => X + Width;

    /// <summary>Bottom edge in pixels.</summary>
    public int Bottom => Y + Height;

    /// <summary>Returns true if the point (<paramref name="px"/>, <paramref name="py"/>) lies inside this rectangle.</summary>
    public bool Contains(int px, int py) => px >= X && px < Right && py >= Y && py < Bottom;
}

/// <summary>Design tokens and timing constants for the Calm Break &amp; Guided Breathing Curtain.</summary>
public static class BreakCurtainMetrics
{
    /// <summary>Minimum allowed break duration in seconds.</summary>
    public const int MinDurationSeconds = 10;

    /// <summary>Default break duration in seconds (20s Eye Rest).</summary>
    public const int DefaultDurationSeconds = 20;

    /// <summary>Maximum allowed break duration in seconds.</summary>
    public const int MaxDurationSeconds = 600;

    /// <summary>Default extend increment in seconds.</summary>
    public const int ExtendDeltaSeconds = 30;

    /// <summary>Inhale duration in milliseconds (4s).</summary>
    public const long InhaleDurationMs = 4_000;

    /// <summary>Hold duration in milliseconds (4s).</summary>
    public const long HoldDurationMs = 4_000;

    /// <summary>Exhale duration in milliseconds (4s).</summary>
    public const long ExhaleDurationMs = 4_000;

    /// <summary>Rest duration in milliseconds (2s).</summary>
    public const long RestDurationMs = 2_000;

    /// <summary>Total Box Breathing cycle duration in milliseconds (14s).</summary>
    public const long CycleDurationMs = InhaleDurationMs + HoldDurationMs + ExhaleDurationMs + RestDurationMs;

    /// <summary>Overlay repaint and countdown tick cadence in milliseconds.</summary>
    public const uint TickIntervalMs = 50;

    /// <summary>Translucent curtain alpha byte (roughly 89% opacity).</summary>
    public const byte CurtainAlphaByte = 228;

    /// <summary>Centered breathing card width in pixels.</summary>
    public const int CardWidth = 460;

    /// <summary>Centered breathing card height in pixels.</summary>
    public const int CardHeight = 320;

    /// <summary>Space Black Matte curtain backdrop (COLORREF 0x00120F0E).</summary>
    public const uint BackdropColorRef = 0x00120F0Eu;

    /// <summary>Card surface fill (COLORREF 0x001B1817).</summary>
    public const uint CardBgColorRef = 0x001B1817u;

    /// <summary>Elevated button surface fill (COLORREF 0x00262321).</summary>
    public const uint SurfaceColorRef = 0x00262321u;

    /// <summary>Subtle hairline border (COLORREF 0x003A3532).</summary>
    public const uint BorderColorRef = 0x003A3532u;

    /// <summary>Primary off-white text (COLORREF 0x00EAECEEu).</summary>
    public const uint PrimaryColorRef = 0x00EAECEEu;

    /// <summary>Secondary muted text (COLORREF 0x00A8A39Eu).</summary>
    public const uint SecondaryColorRef = 0x00A8A39Eu;

    /// <summary>Calm breathing accent fill (COLORREF 0x00D8B884u — soft warm-cool slate).</summary>
    public const uint BreathAccentColorRef = 0x00D8B884u;
}

/// <summary>Actions exposed in the Flash Actions Panel for Calm Break.</summary>
public enum BreakCurtainActionKind
{
    /// <summary>Start or dismiss the Calm Break curtain (default 20s Eye Rest).</summary>
    StartCalmBreak = 0,

    /// <summary>Start a 20-second Eye Rest break.</summary>
    EyeRest20s = 1,

    /// <summary>Start a 2-minute Stretch break.</summary>
    Stretch2m = 2,

    /// <summary>Start a 5-minute Pause break.</summary>
    Pause5m = 3,
}

/// <summary>Row actions and shortcut definitions for Calm Break &amp; Guided Breathing Curtain.</summary>
public static class BreakCurtainAction
{
    private const string StartIcon = "flash.break_curtain.start";
    private const string EyeRestIcon = "flash.break_curtain.eye_rest_20s";
    private const string StretchIcon = "flash.break_curtain.stretch_2m";
    private const string PauseIcon = "flash.break_curtain.pause_5m";

    /// <summary>Creates the Calm Break row actions for the Actions Panel.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('R', Primary: true, Shift: false, Alt: true),
                Title: "Start Calm Break",
                Footer: "Calm Break",
                NamesFrontApp: false,
                Icon: StartIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "20s Eye Rest",
                Footer: "20s",
                NamesFrontApp: false,
                Icon: EyeRestIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "2m Stretch",
                Footer: "2m",
                NamesFrontApp: false,
                Icon: StretchIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "5m Pause",
                Footer: "5m",
                NamesFrontApp: false,
                Icon: PauseIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="BreakCurtainActionKind"/>.</summary>
    public static BreakCurtainActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            StartIcon => BreakCurtainActionKind.StartCalmBreak,
            EyeRestIcon => BreakCurtainActionKind.EyeRest20s,
            StretchIcon => BreakCurtainActionKind.Stretch2m,
            PauseIcon => BreakCurtainActionKind.Pause5m,
            _ => null,
        };
}

/// <summary>Platform driver contract implemented by the Win32 curtain overlay.</summary>
public interface IBreakCurtainDriver
{
    /// <summary>Shows the multi-monitor curtain overlay and starts the repaint timer.</summary>
    bool ShowCurtain();

    /// <summary>Requests a repaint of the active curtain overlay.</summary>
    void RefreshCurtain();

    /// <summary>Destroys the curtain overlay window, timer, and GDI resources.</summary>
    void HideCurtain();
}

/// <summary>
/// Pure, headless state machine for Calm Break &amp; Guided Breathing Curtain.
/// Tracks monotonic elapsed/remaining time, Box Breathing 4-4-4-2 phases, +30s extension,
/// instant Skip (never locks the user), and single-shot completion notification.
/// </summary>
public sealed class BreakCurtainModel
{
    private long _startedAtMs;
    private long _lastNowMs;
    private long _targetDurationMs = BreakCurtainMetrics.DefaultDurationSeconds * 1_000L;

    /// <summary>True while the break curtain is active.</summary>
    public bool IsActive { get; private set; }

    /// <summary>Active preset (or <see cref="BreakCurtainPreset.EyeRest20s"/> when started with a custom duration).</summary>
    public BreakCurtainPreset Preset { get; private set; } = BreakCurtainPreset.EyeRest20s;

    /// <summary>Guidance prompt displayed on the curtain card.</summary>
    public string Prompt { get; private set; } = PresetPrompt(BreakCurtainPreset.EyeRest20s);

    /// <summary>Configured break duration in seconds (clamped to <c>10..=600</c>).</summary>
    public int DurationSeconds => (int)Math.Ceiling(_targetDurationMs / 1_000.0);

    /// <summary>Total target break duration in milliseconds.</summary>
    public long TargetDurationMs => _targetDurationMs;

    /// <summary>Monotonic elapsed time in milliseconds since the break began.</summary>
    public long ElapsedMs => IsActive ? Math.Max(0, _lastNowMs - _startedAtMs) : 0;

    /// <summary>Remaining break time in milliseconds.</summary>
    public long RemainingMs => IsActive ? Math.Max(0, _targetDurationMs - ElapsedMs) : 0;

    /// <summary>Normalized total break progress (<c>0.0..1.0</c>).</summary>
    public double Progress01 =>
        !IsActive || _targetDurationMs <= 0
            ? 0.0
            : Math.Clamp((double)ElapsedMs / _targetDurationMs, 0.0, 1.0);

    /// <summary>Current Box Breathing phase snapshot derived deterministically from <see cref="ElapsedMs"/>.</summary>
    public BreathPhaseState Breathing => ComputeBreathPhase(ElapsedMs);

    /// <summary>
    /// Single-shot flag that becomes <c>true</c> only on the exact <see cref="Tick"/> where
    /// the break reaches natural completion; cleared on any subsequent <see cref="Tick"/>,
    /// <see cref="Start(BreakCurtainPreset, long, IBreakCurtainDriver)"/>, or <see cref="Skip"/>.
    /// </summary>
    public bool JustCompleted { get; private set; }

    /// <summary>Clamps a duration in seconds into <c>10..=600</c>.</summary>
    public static int ClampDurationSeconds(int seconds) =>
        Math.Clamp(seconds, BreakCurtainMetrics.MinDurationSeconds, BreakCurtainMetrics.MaxDurationSeconds);

    /// <summary>Returns the canonical duration in seconds for a built-in preset.</summary>
    public static int PresetDurationSeconds(BreakCurtainPreset preset) =>
        preset switch
        {
            BreakCurtainPreset.EyeRest20s => 20,
            BreakCurtainPreset.Stretch2m => 120,
            BreakCurtainPreset.Pause5m => 300,
            _ => BreakCurtainMetrics.DefaultDurationSeconds,
        };

    /// <summary>Returns the calm guidance prompt for a built-in preset.</summary>
    public static string PresetPrompt(BreakCurtainPreset preset) =>
        preset switch
        {
            BreakCurtainPreset.EyeRest20s => "Look 20 ft away and relax your eyes",
            BreakCurtainPreset.Stretch2m => "Stand up, roll your shoulders, and stretch",
            BreakCurtainPreset.Pause5m => "Step away for a quiet mindful reset",
            _ => "Look 20 ft away and relax your eyes",
        };

    /// <summary>Returns a short human-readable title for a built-in preset.</summary>
    public static string PresetTitle(BreakCurtainPreset preset) =>
        preset switch
        {
            BreakCurtainPreset.EyeRest20s => "20s Eye Rest",
            BreakCurtainPreset.Stretch2m => "2m Stretch",
            BreakCurtainPreset.Pause5m => "5m Pause",
            _ => "Calm Break",
        };

    /// <summary>Returns the display label for a breathing phase.</summary>
    public static string BreathLabel(BreathPhase phase) =>
        phase switch
        {
            BreathPhase.Inhale => "Inhale",
            BreathPhase.Hold => "Hold",
            BreathPhase.Exhale => "Exhale",
            BreathPhase.Rest => "Rest",
            _ => "Inhale",
        };

    /// <summary>Returns a gentle cue string for a breathing phase.</summary>
    public static string BreathCue(BreathPhase phase) =>
        phase switch
        {
            BreathPhase.Inhale => "Breathe in slowly (4s)",
            BreathPhase.Hold => "Hold gently (4s)",
            BreathPhase.Exhale => "Breathe out slowly (4s)",
            BreathPhase.Rest => "Rest softly (2s)",
            _ => "Breathe in slowly (4s)",
        };

    /// <summary>
    /// Computes the deterministic Box Breathing phase (4s Inhale, 4s Hold, 4s Exhale, 2s Rest)
    /// and normalized phase progress from monotonic elapsed milliseconds.
    /// </summary>
    public static BreathPhaseState ComputeBreathPhase(long elapsedMs)
    {
        var safeElapsed = Math.Max(0, elapsedMs);
        var pos = safeElapsed % BreakCurtainMetrics.CycleDurationMs;

        if (pos < BreakCurtainMetrics.InhaleDurationMs)
        {
            var progress = (double)pos / BreakCurtainMetrics.InhaleDurationMs;
            return new BreathPhaseState(BreathPhase.Inhale, progress, BreakCurtainMetrics.InhaleDurationMs - pos);
        }

        pos -= BreakCurtainMetrics.InhaleDurationMs;
        if (pos < BreakCurtainMetrics.HoldDurationMs)
        {
            var progress = (double)pos / BreakCurtainMetrics.HoldDurationMs;
            return new BreathPhaseState(BreathPhase.Hold, progress, BreakCurtainMetrics.HoldDurationMs - pos);
        }

        pos -= BreakCurtainMetrics.HoldDurationMs;
        if (pos < BreakCurtainMetrics.ExhaleDurationMs)
        {
            var progress = (double)pos / BreakCurtainMetrics.ExhaleDurationMs;
            return new BreathPhaseState(BreathPhase.Exhale, progress, BreakCurtainMetrics.ExhaleDurationMs - pos);
        }

        pos -= BreakCurtainMetrics.ExhaleDurationMs;
        var restProgress = (double)pos / BreakCurtainMetrics.RestDurationMs;
        return new BreathPhaseState(BreathPhase.Rest, restProgress, BreakCurtainMetrics.RestDurationMs - pos);
    }

    /// <summary>Formats remaining milliseconds as <c>MM:SS</c> (rounded up to the next second while positive).</summary>
    public static string FormatCountdown(long remainingMs)
    {
        var totalSeconds = remainingMs <= 0 ? 0 : (int)Math.Ceiling(remainingMs / 1_000.0);
        var mins = totalSeconds / 60;
        var secs = totalSeconds % 60;
        return $"{mins:00}:{secs:00}";
    }

    /// <summary>Computes a concise status summary line.</summary>
    public string FormatSummary() =>
        IsActive
            ? $"Calm Break \u00B7 {FormatCountdown(RemainingMs)} \u00B7 {BreathLabel(Breathing.Phase)}"
            : JustCompleted
                ? "Calm Break \u00B7 Complete"
                : "Calm Break \u00B7 Ready";

    /// <summary>Starts a built-in preset break.</summary>
    public bool Start(BreakCurtainPreset preset, long nowMs, IBreakCurtainDriver driver)
    {
        Preset = preset;
        Prompt = PresetPrompt(preset);
        return StartInternal(PresetDurationSeconds(preset), nowMs, driver);
    }

    /// <summary>Starts a custom-duration break (clamped to <c>10..=600 s</c>).</summary>
    public bool StartCustom(int durationSeconds, string? prompt, long nowMs, IBreakCurtainDriver driver)
    {
        Preset = BreakCurtainPreset.EyeRest20s;
        Prompt = string.IsNullOrWhiteSpace(prompt) ? PresetPrompt(Preset) : prompt.Trim();
        return StartInternal(durationSeconds, nowMs, driver);
    }

    /// <summary>Starts the preset if inactive, or skips immediately if already active.</summary>
    public bool Toggle(BreakCurtainPreset preset, long nowMs, IBreakCurtainDriver driver)
    {
        if (IsActive)
        {
            Skip(driver);
            return false;
        }
        return Start(preset, nowMs, driver);
    }

    /// <summary>Extends the active break by <paramref name="deltaSeconds"/> (positive only, clamped to 600s total).</summary>
    public bool Extend(int deltaSeconds, IBreakCurtainDriver driver)
    {
        if (!IsActive || deltaSeconds <= 0)
        {
            return false;
        }
        var maxMs = BreakCurtainMetrics.MaxDurationSeconds * 1_000L;
        var next = Math.Min(maxMs, _targetDurationMs + (deltaSeconds * 1_000L));
        if (next == _targetDurationMs)
        {
            return false;
        }
        _targetDurationMs = next;
        driver.RefreshCurtain();
        return true;
    }

    /// <summary>Immediately dismisses the break curtain. Never traps or locks the user.</summary>
    public void Skip(IBreakCurtainDriver driver)
    {
        JustCompleted = false;
        if (!IsActive)
        {
            return;
        }
        IsActive = false;
        driver.HideCurtain();
    }

    /// <summary>
    /// Advances monotonic time, updates the breathing phase, and completes the break automatically
    /// once remaining time reaches zero. Sets <see cref="JustCompleted"/> to <c>true</c> only on the
    /// single tick that finishes the break.
    /// </summary>
    public bool Tick(long nowMs, IBreakCurtainDriver driver)
    {
        JustCompleted = false;
        if (!IsActive)
        {
            return false;
        }

        if (nowMs > _lastNowMs)
        {
            _lastNowMs = nowMs;
        }

        if (RemainingMs <= 0)
        {
            IsActive = false;
            JustCompleted = true;
            driver.HideCurtain();
            return false;
        }

        driver.RefreshCurtain();
        return true;
    }

    /// <summary>Forces curtain teardown during application shutdown.</summary>
    public void Shutdown(IBreakCurtainDriver driver)
    {
        IsActive = false;
        JustCompleted = false;
        driver.HideCurtain();
    }

    /// <summary>
    /// Computes the centered breathing card bounds in curtain-window client coordinates
    /// so the card always sits centered on the primary display even on multi-monitor setups
    /// with negative virtual-screen coordinates.
    /// </summary>
    public static BreakCurtainRect PrimaryCardBounds(BreakCurtainRect virtualScreen, BreakCurtainRect primaryScreen)
    {
        var w = Math.Min(BreakCurtainMetrics.CardWidth, Math.Max(280, primaryScreen.Width - 32));
        var h = Math.Min(BreakCurtainMetrics.CardHeight, Math.Max(220, primaryScreen.Height - 32));
        var primaryLocalX = primaryScreen.X - virtualScreen.X;
        var primaryLocalY = primaryScreen.Y - virtualScreen.Y;
        var x = primaryLocalX + ((primaryScreen.Width - w) / 2);
        var y = primaryLocalY + ((primaryScreen.Height - h) / 2);
        return new BreakCurtainRect(x, y, w, h);
    }

    /// <summary>Returns the <c>+30s</c> button bounds inside the card in curtain-window client coordinates.</summary>
    public static BreakCurtainRect ExtendButtonRect(BreakCurtainRect card)
    {
        var buttonY = card.Bottom - 64;
        var halfGap = 8;
        var btnWidth = (card.Width - 64 - (halfGap * 2)) / 2;
        return new BreakCurtainRect(card.X + 32, buttonY, btnWidth, 40);
    }

    /// <summary>Returns the <c>Skip (Esc)</c> button bounds inside the card in curtain-window client coordinates.</summary>
    public static BreakCurtainRect SkipButtonRect(BreakCurtainRect card)
    {
        var extend = ExtendButtonRect(card);
        return new BreakCurtainRect(extend.Right + 16, extend.Y, extend.Width, extend.Height);
    }

    private bool StartInternal(int durationSeconds, long nowMs, IBreakCurtainDriver driver)
    {
        JustCompleted = false;
        var clamped = ClampDurationSeconds(durationSeconds);
        _targetDurationMs = clamped * 1_000L;
        _startedAtMs = nowMs;
        _lastNowMs = nowMs;

        if (!driver.ShowCurtain())
        {
            IsActive = false;
            return false;
        }

        IsActive = true;
        driver.RefreshCurtain();
        return true;
    }
}
