using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Integer screen bounds in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct TeleprompterBounds(int X, int Y, int Width, int Height);

/// <summary>Design tokens and scrolling limits for the Floating Webcam-Aligned Teleprompter HUD.</summary>
public static class TeleprompterMetrics
{
    /// <summary>Minimum scroll speed in pixels per second.</summary>
    public const double MinSpeedPxPerSec = 20.0;

    /// <summary>Default scroll speed in pixels per second.</summary>
    public const double DefaultSpeedPxPerSec = 56.0;

    /// <summary>Maximum scroll speed in pixels per second.</summary>
    public const double MaxSpeedPxPerSec = 200.0;

    /// <summary>Step size when adjusting scroll speed via buttons.</summary>
    public const double SpeedStepPxPerSec = 10.0;

    /// <summary>Minimum script font size in effective pixels.</summary>
    public const double MinFontSize = 14.0;

    /// <summary>Default script font size in effective pixels.</summary>
    public const double DefaultFontSize = 20.0;

    /// <summary>Maximum script font size in effective pixels.</summary>
    public const double MaxFontSize = 32.0;

    /// <summary>Step size when adjusting font size via buttons.</summary>
    public const double FontSizeStep = 2.0;

    /// <summary>Default HUD window width in DIPs.</summary>
    public const double WindowWidthDip = 640.0;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const double WindowHeightDip = 220.0;

    /// <summary>Top margin below the webcam bezel in DIPs.</summary>
    public const double TopMarginDip = 12.0;

    /// <summary>Active scroll timer cadence in milliseconds (~60 Hz).</summary>
    public const int TickIntervalMs = 16;

    /// <summary>Nominal reading rate in words per minute used when layout height is not yet measured.</summary>
    public const double BaseWordsPerMinute = 140.0;

    /// <summary>Default placeholder script shown until the user pastes their own script.</summary>
    public const string DefaultScript =
        "Paste your script using the Paste Script button, then press Space or Play to begin smooth webcam-aligned scrolling.";
}

/// <summary>Actions exposed in the Flash Actions Panel for the Floating Teleprompter.</summary>
public enum TeleprompterActionKind
{
    /// <summary>Show or hide the Floating Teleprompter HUD.</summary>
    ToggleHud = 0,

    /// <summary>Paste clipboard text into the Teleprompter and show the HUD.</summary>
    PasteScript = 1,
}

/// <summary>Row actions and shortcut definitions for the Floating Teleprompter.</summary>
public static class TeleprompterAction
{
    private const string ToggleIcon = "flash.teleprompter.toggle";
    private const string PasteIcon = "flash.teleprompter.paste";

    /// <summary>Creates the synthetic actions-panel entries for the Floating Teleprompter.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('P', Primary: true, Shift: false, Alt: true),
                Title: "Floating Teleprompter",
                Footer: "Teleprompter",
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Paste Script to Teleprompter",
                Footer: "Paste Script",
                NamesFrontApp: false,
                Icon: PasteIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="TeleprompterActionKind"/>.</summary>
    public static TeleprompterActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => TeleprompterActionKind.ToggleHud,
            PasteIcon => TeleprompterActionKind.PasteScript,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Teleprompter tests and the WinUI 3 HUD controller.</summary>
public interface ITeleprompterDriver
{
    /// <summary>Shows the floating HUD window.</summary>
    void ShowHud();

    /// <summary>Updates the HUD window content, scroll offset, and control states.</summary>
    void UpdateHud();

    /// <summary>Hides the floating HUD window.</summary>
    void HideHud();

    /// <summary>Enables or disables the scroll timer (must be false whenever paused or hidden).</summary>
    void SetTicking(bool active);
}

/// <summary>
/// Pure, headless scrolling engine for the Floating Webcam-Aligned Teleprompter HUD.
/// Never logs script text; computes monotonic scroll offsets, word/char counts,
/// estimated remaining time, top-center multi-monitor bounds, and single-shot finish notifications.
/// </summary>
public sealed class TeleprompterModel
{
    private long _lastTickMs;
    private bool _hasLastTick;

    /// <summary>Current script text loaded in the teleprompter.</summary>
    public string ScriptText { get; private set; } = TeleprompterMetrics.DefaultScript;

    /// <summary>Word count of <see cref="ScriptText"/>.</summary>
    public int WordCount { get; private set; } = CountWords(TeleprompterMetrics.DefaultScript);

    /// <summary>Character count of <see cref="ScriptText"/>.</summary>
    public int CharCount { get; private set; } = TeleprompterMetrics.DefaultScript.Length;

    /// <summary>Scroll speed in pixels per second (clamped to <c>20..=200</c>).</summary>
    public double SpeedPxPerSec { get; private set; } = TeleprompterMetrics.DefaultSpeedPxPerSec;

    /// <summary>Script font size in effective pixels (clamped to <c>14..=32</c>).</summary>
    public double FontSize { get; private set; } = TeleprompterMetrics.DefaultFontSize;

    /// <summary>Current vertical scroll offset in pixels.</summary>
    public double ScrollOffsetPx { get; private set; }

    /// <summary>Measured scrollable content height in pixels.</summary>
    public double ContentHeightPx { get; private set; }

    /// <summary>Measured viewport height in pixels.</summary>
    public double ViewportHeightPx { get; private set; }

    /// <summary>Maximum scrollable offset in pixels (<c>max(0, ContentHeightPx - ViewportHeightPx)</c>).</summary>
    public double MaxScrollOffsetPx => Math.Max(0.0, ContentHeightPx - ViewportHeightPx);

    /// <summary>True while auto-scrolling is active.</summary>
    public bool IsPlaying { get; private set; }

    /// <summary>
    /// Single-shot flag set to <c>true</c> only on the exact <see cref="Tick"/> where
    /// the scroll offset reaches the end of the script; cleared on subsequent ticks or commands.
    /// </summary>
    public bool JustFinished { get; private set; }

    /// <summary>Normalized scroll progress (<c>0.0..1.0</c>).</summary>
    public double Progress01 =>
        MaxScrollOffsetPx <= 0.0
            ? 0.0
            : Math.Clamp(ScrollOffsetPx / MaxScrollOffsetPx, 0.0, 1.0);

    /// <summary>Estimated remaining reading/scrolling time in seconds.</summary>
    public int EstimatedRemainingSeconds
    {
        get
        {
            if (MaxScrollOffsetPx > 0.0 && SpeedPxPerSec > 0.0)
            {
                var remainingPx = Math.Max(0.0, MaxScrollOffsetPx - ScrollOffsetPx);
                return remainingPx <= 0.0 ? 0 : (int)Math.Ceiling(remainingPx / SpeedPxPerSec);
            }
            if (WordCount <= 0)
            {
                return 0;
            }
            var rateScale = SpeedPxPerSec / TeleprompterMetrics.DefaultSpeedPxPerSec;
            var effectiveWpm = Math.Max(30.0, TeleprompterMetrics.BaseWordsPerMinute * rateScale);
            return (int)Math.Ceiling((WordCount / effectiveWpm) * 60.0);
        }
    }

    /// <summary>Clamps scroll speed to <c>20..=200 px/s</c>.</summary>
    public static double ClampSpeed(double speedPxPerSec) =>
        double.IsNaN(speedPxPerSec) || double.IsInfinity(speedPxPerSec)
            ? TeleprompterMetrics.DefaultSpeedPxPerSec
            : Math.Clamp(speedPxPerSec, TeleprompterMetrics.MinSpeedPxPerSec, TeleprompterMetrics.MaxSpeedPxPerSec);

    /// <summary>Clamps font size to <c>14..=32</c>.</summary>
    public static double ClampFontSize(double fontSize) =>
        double.IsNaN(fontSize) || double.IsInfinity(fontSize)
            ? TeleprompterMetrics.DefaultFontSize
            : Math.Clamp(fontSize, TeleprompterMetrics.MinFontSize, TeleprompterMetrics.MaxFontSize);

    /// <summary>Counts whitespace-delimited words in <paramref name="text"/>.</summary>
    public static int CountWords(string? text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return 0;
        }
        var count = 0;
        var inWord = false;
        foreach (var ch in text)
        {
            if (char.IsWhiteSpace(ch))
            {
                inWord = false;
            }
            else if (!inWord)
            {
                inWord = true;
                count++;
            }
        }
        return count;
    }

    /// <summary>Formats seconds as <c>MM:SS</c>.</summary>
    public static string FormatRemaining(int totalSeconds)
    {
        var safe = Math.Max(0, totalSeconds);
        var mins = safe / 60;
        var secs = safe % 60;
        return $"{mins:00}:{secs:00}";
    }

    /// <summary>Formats a concise privacy-safe status line (never includes script text).</summary>
    public string FormatStatus()
    {
        var state = IsPlaying ? "Playing" : (JustFinished ? "Finished" : "Paused");
        return $"Teleprompter \u00B7 {state} \u00B7 {WordCount}w \u00B7 {FormatRemaining(EstimatedRemainingSeconds)}";
    }

    /// <summary>Loads a new script, resets scroll offset to the top, and pauses playback.</summary>
    public void LoadScript(string? script, ITeleprompterDriver? driver = null)
    {
        var normalized = (script ?? string.Empty).Replace("\r\n", "\n", StringComparison.Ordinal).Trim();
        ScriptText = normalized;
        WordCount = CountWords(normalized);
        CharCount = normalized.Length;
        ScrollOffsetPx = 0.0;
        IsPlaying = false;
        JustFinished = false;
        _hasLastTick = false;
        driver?.SetTicking(false);
        driver?.UpdateHud();
    }

    /// <summary>Updates measured layout heights and clamps the current scroll offset.</summary>
    public void UpdateLayout(double contentHeightPx, double viewportHeightPx)
    {
        ContentHeightPx = Math.Max(0.0, contentHeightPx);
        ViewportHeightPx = Math.Max(0.0, viewportHeightPx);
        if (ScrollOffsetPx > MaxScrollOffsetPx)
        {
            ScrollOffsetPx = MaxScrollOffsetPx;
        }
    }

    /// <summary>Starts or resumes smooth scrolling.</summary>
    public void Play(long nowMs, ITeleprompterDriver driver)
    {
        JustFinished = false;
        if (MaxScrollOffsetPx > 0.0 && ScrollOffsetPx >= MaxScrollOffsetPx)
        {
            ScrollOffsetPx = 0.0;
        }
        IsPlaying = true;
        _lastTickMs = nowMs;
        _hasLastTick = true;
        driver.SetTicking(true);
        driver.UpdateHud();
    }

    /// <summary>Pauses scrolling and stops the tick timer (0 CPU while paused).</summary>
    public void Pause(ITeleprompterDriver driver)
    {
        JustFinished = false;
        IsPlaying = false;
        _hasLastTick = false;
        driver.SetTicking(false);
        driver.UpdateHud();
    }

    /// <summary>Toggles between playing and paused states.</summary>
    public bool TogglePlayPause(long nowMs, ITeleprompterDriver driver)
    {
        if (IsPlaying)
        {
            Pause(driver);
            return false;
        }
        Play(nowMs, driver);
        return true;
    }

    /// <summary>Resets scroll offset to the top and pauses playback.</summary>
    public void ResetToTop(ITeleprompterDriver driver)
    {
        ScrollOffsetPx = 0.0;
        IsPlaying = false;
        JustFinished = false;
        _hasLastTick = false;
        driver.SetTicking(false);
        driver.UpdateHud();
    }

    /// <summary>Adjusts scroll speed by <paramref name="deltaPxPerSec"/> within <c>20..=200 px/s</c>.</summary>
    public double AdjustSpeed(double deltaPxPerSec, ITeleprompterDriver? driver = null)
    {
        SpeedPxPerSec = ClampSpeed(SpeedPxPerSec + deltaPxPerSec);
        driver?.UpdateHud();
        return SpeedPxPerSec;
    }

    /// <summary>Adjusts script font size by <paramref name="delta"/> within <c>14..=32</c>.</summary>
    public double AdjustFontSize(double delta, ITeleprompterDriver? driver = null)
    {
        FontSize = ClampFontSize(FontSize + delta);
        driver?.UpdateHud();
        return FontSize;
    }

    /// <summary>
    /// Advances monotonic scroll offset while playing. Stops automatically at the end of content
    /// and sets single-shot <see cref="JustFinished"/> on that tick.
    /// </summary>
    public bool Tick(long nowMs, ITeleprompterDriver driver)
    {
        JustFinished = false;
        if (!IsPlaying)
        {
            return false;
        }
        if (!_hasLastTick)
        {
            _lastTickMs = nowMs;
            _hasLastTick = true;
            return true;
        }
        var deltaMs = Math.Max(0, nowMs - _lastTickMs);
        _lastTickMs = nowMs;
        if (deltaMs == 0)
        {
            return true;
        }

        var maxScroll = MaxScrollOffsetPx;
        if (maxScroll <= 0.0)
        {
            IsPlaying = false;
            JustFinished = true;
            _hasLastTick = false;
            driver.SetTicking(false);
            driver.UpdateHud();
            return false;
        }

        var advancePx = (deltaMs / 1_000.0) * SpeedPxPerSec;
        var nextOffset = ScrollOffsetPx + advancePx;
        if (nextOffset >= maxScroll)
        {
            ScrollOffsetPx = maxScroll;
            IsPlaying = false;
            JustFinished = true;
            _hasLastTick = false;
            driver.SetTicking(false);
            driver.UpdateHud();
            return false;
        }

        ScrollOffsetPx = nextOffset;
        driver.UpdateHud();
        return true;
    }

    /// <summary>Stops playback and tears down the driver during application shutdown.</summary>
    public void Shutdown(ITeleprompterDriver? driver)
    {
        IsPlaying = false;
        JustFinished = false;
        _hasLastTick = false;
        driver?.SetTicking(false);
        driver?.HideHud();
    }

    /// <summary>
    /// Computes top-center webcam-aligned window bounds inside <paramref name="workArea"/>.
    /// Safe for negative multi-monitor coordinates and high-DPI scaling.
    /// </summary>
    public static TeleprompterBounds ComputeTopCenterBounds(TeleprompterBounds workArea, double scale)
    {
        var safeScale = scale > 0.0 && !double.IsNaN(scale) && !double.IsInfinity(scale) ? scale : 1.0;
        var margin = (int)Math.Round(TeleprompterMetrics.TopMarginDip * safeScale);
        var desiredW = (int)Math.Round(TeleprompterMetrics.WindowWidthDip * safeScale);
        var desiredH = (int)Math.Round(TeleprompterMetrics.WindowHeightDip * safeScale);

        var maxW = Math.Max(280, workArea.Width - (margin * 2));
        var maxH = Math.Max(140, workArea.Height - (margin * 2));
        var width = Math.Min(desiredW, maxW);
        var height = Math.Min(desiredH, maxH);

        var x = workArea.X + ((workArea.Width - width) / 2);
        var y = workArea.Y + margin;
        return new TeleprompterBounds(x, y, width, height);
    }
}
