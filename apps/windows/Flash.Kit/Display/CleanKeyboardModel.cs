using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared timeout, hold-to-unlock, layout, and Space Black Matte COLORREF constants for Clean Keyboard Lock.</summary>
public static class CleanKeyboardMetrics
{
    /// <summary>Minimum auto-unlock timeout in seconds.</summary>
    public const int MinDurationSeconds = 10;

    /// <summary>Default auto-unlock timeout in seconds.</summary>
    public const int DefaultDurationSeconds = 60;

    /// <summary>Maximum auto-unlock timeout in seconds so the user can never be stuck locked.</summary>
    public const int MaxDurationSeconds = 180;

    /// <summary>Required mouse hold duration in milliseconds to unlock early.</summary>
    public const long HoldToUnlockMs = 1_500;

    /// <summary>Countdown and hold progress refresh interval in milliseconds while locked.</summary>
    public const uint TickIntervalMs = 50;

    /// <summary>Centered overlay width in pixels.</summary>
    public const int OverlayWidthPx = 380;

    /// <summary>Centered overlay height in pixels.</summary>
    public const int OverlayHeightPx = 196;

    /// <summary>Space Black Matte background COLORREF (RGB 11, 11, 11).</summary>
    public const uint BgColorRef = 0x000B0B0Bu;

    /// <summary>Button surface COLORREF (RGB 26, 26, 26).</summary>
    public const uint SurfaceColorRef = 0x001A1A1Au;

    /// <summary>Subtle border COLORREF (RGB 54, 54, 54).</summary>
    public const uint BorderColorRef = 0x00363636u;

    /// <summary>Champagne primary text and progress fill COLORREF (RGB 214, 207, 194).</summary>
    public const uint PrimaryColorRef = 0x00C2CFD6u;

    /// <summary>Muted secondary text COLORREF (RGB 144, 144, 144).</summary>
    public const uint SecondaryColorRef = 0x00909090u;
}

/// <summary>Integer pixel bounds for centering the Clean Keyboard Lock overlay.</summary>
public readonly record struct CleanKeyboardBounds(int X, int Y, int Width, int Height);

/// <summary>Supported launcher actions for Clean Keyboard Lock.</summary>
public enum CleanKeyboardActionKind
{
    /// <summary>Toggle Clean Keyboard Lock with the default 60s timeout.</summary>
    Toggle60s,

    /// <summary>Start Clean Keyboard Lock for 30 seconds.</summary>
    Lock30s,

    /// <summary>Start Clean Keyboard Lock for 120 seconds.</summary>
    Lock120s,
}

/// <summary>Shared action metadata for Clean Keyboard Lock.</summary>
public static class CleanKeyboardAction
{
    /// <summary>Display title for toggling Clean Keyboard Lock.</summary>
    public const string ToggleTitle = "Clean Keyboard Lock";

    private const string Toggle60Icon = "flash.clean_keyboard.60s";
    private const string Lock30Icon = "flash.clean_keyboard.30s";
    private const string Lock120Icon = "flash.clean_keyboard.120s";

    /// <summary>Creates the synthetic actions-panel entries for Clean Keyboard Lock.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('L', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: Toggle60Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Keyboard Cleaning: 30s",
                Footer: "30s",
                NamesFrontApp: false,
                Icon: Lock30Icon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Keyboard Cleaning: 120s",
                Footer: "120s",
                NamesFrontApp: false,
                Icon: Lock120Icon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Clean Keyboard entry.</summary>
    public static CleanKeyboardActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            Toggle60Icon => CleanKeyboardActionKind.Toggle60s,
            Lock30Icon => CleanKeyboardActionKind.Lock30s,
            Lock120Icon => CleanKeyboardActionKind.Lock120s,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Clean Keyboard Lock tests.</summary>
public interface ICleanKeyboardDriver
{
    /// <summary>Installs the low-level keyboard blocker hook, shows the centered overlay, and starts the tick
    /// timers; keys stay blocked until <paramref name="deadlineMs"/>. Called again while locked, it only moves
    /// the deadline. False when any part failed, and then nothing is left installed.</summary>
    bool EngageHook(long deadlineMs);

    /// <summary>Redraws the centered overlay with updated countdown, blocked count, and hold progress.</summary>
    void RefreshOverlay();

    /// <summary>Immediately unhooks the keyboard hook, stops timers, and destroys the overlay window and GDI objects.</summary>
    void ReleaseHook();
}

/// <summary>Pure C# keyboard cleaning lock state machine with guaranteed timeout and mouse hold-to-unlock.</summary>
public sealed class CleanKeyboardModel
{
    private long _holdStartedMs;

    /// <summary>True while keyboard input is actively blocked (default false).</summary>
    public bool IsLocked { get; private set; }

    /// <summary>Configured timeout in seconds clamped to <c>[10, 180]</c>.</summary>
    public int DurationSeconds { get; private set; } = CleanKeyboardMetrics.DefaultDurationSeconds;

    /// <summary>Remaining lock duration in milliseconds.</summary>
    public long RemainingMs { get; private set; }

    /// <summary>When the lock ends on its own, on the same millisecond clock the caller passes in.</summary>
    public long DeadlineMs { get; private set; }

    /// <summary>Total blocked key events during the active session (no key codes are ever stored or logged).</summary>
    public int BlockedKeyCount { get; private set; }

    /// <summary>True while the user is holding the mouse button on the unlock target.</summary>
    public bool IsHoldingUnlock { get; private set; }

    /// <summary>Normalized hold-to-unlock progress in <c>[0.0, 1.0]</c>.</summary>
    public double HoldProgress01 { get; private set; }

    /// <summary>Clamps timeout seconds into [<see cref="CleanKeyboardMetrics.MinDurationSeconds"/>, <see cref="CleanKeyboardMetrics.MaxDurationSeconds"/>].</summary>
    public static int ClampDurationSeconds(int seconds) =>
        Math.Clamp(seconds, CleanKeyboardMetrics.MinDurationSeconds, CleanKeyboardMetrics.MaxDurationSeconds);

    /// <summary>Formats remaining milliseconds as <c>MM:SS</c>.</summary>
    public static string FormatCountdown(long remainingMs)
    {
        var secs = (Math.Max(0L, remainingMs) + 999L) / 1_000L;
        var m = secs / 60L;
        var s = secs % 60L;
        return string.Create(CultureInfo.InvariantCulture, $"{m:D2}:{s:D2}");
    }

    /// <summary>Formats a concise status summary line.</summary>
    public string FormatSummary() =>
        IsLocked
            ? $"Clean Keyboard \u00B7 {FormatCountdown(RemainingMs)} \u00B7 {BlockedKeyCount.ToString(CultureInfo.InvariantCulture)} blocked"
            : "Clean Keyboard \u00B7 Unlocked";

    /// <summary>Engages Clean Keyboard Lock for <paramref name="durationSeconds"/> (clamped to 10..180s).</summary>
    public bool Engage(int durationSeconds, long nowMs, ICleanKeyboardDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        DurationSeconds = ClampDurationSeconds(durationSeconds);
        RemainingMs = DurationSeconds * 1_000L;
        BlockedKeyCount = 0;
        IsHoldingUnlock = false;
        HoldProgress01 = 0.0;
        DeadlineMs = nowMs + RemainingMs;

        if (!driver.EngageHook(DeadlineMs))
        {
            IsLocked = false;
            RemainingMs = 0;
            DeadlineMs = 0;
            return false;
        }
        IsLocked = true;
        driver.RefreshOverlay();
        return true;
    }

    /// <summary>Immediately unlocks keyboard input and tears down the hook and overlay.</summary>
    public void Unlock(ICleanKeyboardDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsLocked = false;
        RemainingMs = 0;
        DeadlineMs = 0;
        IsHoldingUnlock = false;
        HoldProgress01 = 0.0;
        driver.ReleaseHook();
    }

    /// <summary>Toggles Clean Keyboard Lock with the specified timeout.</summary>
    public bool Toggle(int durationSeconds, long nowMs, ICleanKeyboardDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (IsLocked)
        {
            Unlock(driver);
            return false;
        }
        return Engage(durationSeconds, nowMs, driver);
    }

    /// <summary>Records that a key event was swallowed (never records or logs key identity).</summary>
    public void RecordBlockedKey(ICleanKeyboardDriver? driver = null)
    {
        if (!IsLocked)
        {
            return;
        }
        BlockedKeyCount = Math.Min(BlockedKeyCount + 1, 999_999);
        driver?.RefreshOverlay();
    }

    /// <summary>Begins tracking a mouse hold-to-unlock gesture.</summary>
    public void BeginHoldUnlock(long nowMs, ICleanKeyboardDriver? driver = null)
    {
        if (!IsLocked)
        {
            return;
        }
        IsHoldingUnlock = true;
        _holdStartedMs = nowMs;
        HoldProgress01 = 0.0;
        driver?.RefreshOverlay();
    }

    /// <summary>Cancels an in-progress mouse hold-to-unlock gesture and resets progress to zero.</summary>
    public void CancelHoldUnlock(ICleanKeyboardDriver? driver = null)
    {
        if (!IsHoldingUnlock && HoldProgress01 <= 0.0)
        {
            return;
        }
        IsHoldingUnlock = false;
        HoldProgress01 = 0.0;
        driver?.RefreshOverlay();
    }

    /// <summary>Advances the countdown and hold-to-unlock progress monotonically, unlocking automatically when either completes.</summary>
    public void Tick(long nowMs, ICleanKeyboardDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!IsLocked)
        {
            return;
        }

        // The deadline, not the sum of tick gaps, so a stalled thread cannot stretch the lock.
        RemainingMs = Math.Max(0L, DeadlineMs - nowMs);

        if (RemainingMs == 0)
        {
            Unlock(driver);
            return;
        }

        if (IsHoldingUnlock)
        {
            var heldMs = Math.Max(0L, nowMs - _holdStartedMs);
            HoldProgress01 = Math.Clamp((double)heldMs / CleanKeyboardMetrics.HoldToUnlockMs, 0.0, 1.0);
            if (heldMs >= CleanKeyboardMetrics.HoldToUnlockMs)
            {
                Unlock(driver);
                return;
            }
        }

        driver.RefreshOverlay();
    }

    /// <summary>Unconditionally unlocks and unhooks during app shutdown.</summary>
    public void Shutdown(ICleanKeyboardDriver driver) => Unlock(driver);

    /// <summary>Computes centered overlay bounds inside <paramref name="screen"/>.</summary>
    public static CleanKeyboardBounds CenteredBounds(CleanKeyboardBounds screen)
    {
        var w = Math.Min(CleanKeyboardMetrics.OverlayWidthPx, Math.Max(260, screen.Width - 32));
        var h = Math.Min(CleanKeyboardMetrics.OverlayHeightPx, Math.Max(150, screen.Height - 32));
        var x = screen.X + ((screen.Width - w) / 2);
        var y = screen.Y + ((screen.Height - h) / 2);
        return new CleanKeyboardBounds(x, y, w, h);
    }
}
