using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Shared timing, layout, and Space Black Matte Win32 COLORREF constants for Keystroke Visualizer HUD.</summary>
public static class KeyVisualizerMetrics
{
    /// <summary>Maximum number of concurrent keystroke capsules shown in the HUD.</summary>
    public const int MaxCapsules = 4;

    /// <summary>Inactivity fade duration in milliseconds before a capsule expires.</summary>
    public const long FadeDurationMs = 1_600;

    /// <summary>HUD expiry check timer interval in milliseconds while enabled.</summary>
    public const uint TickIntervalMs = 100;

    /// <summary>Floating HUD width in pixels.</summary>
    public const int HudWidthPx = 540;

    /// <summary>Floating HUD height in pixels.</summary>
    public const int HudHeightPx = 56;

    /// <summary>Bottom margin above the monitor work area edge.</summary>
    public const int BottomMarginPx = 36;

    /// <summary>Layered alpha opacity for the Space Black Matte HUD pill.</summary>
    public const byte OverlayAlphaByte = 235;

    /// <summary>Space Black Matte background COLORREF (RGB 11, 11, 11).</summary>
    public const uint BgColorRef = 0x000B0B0Bu;

    /// <summary>Capsule surface COLORREF (RGB 26, 26, 26).</summary>
    public const uint CapsuleBgColorRef = 0x001A1A1Au;

    /// <summary>Subtle border COLORREF (RGB 52, 52, 52).</summary>
    public const uint BorderColorRef = 0x00343434u;

    /// <summary>Champagne primary text COLORREF (RGB 214, 207, 194).</summary>
    public const uint PrimaryTextColorRef = 0x00C2CFD6u;

    /// <summary>Protected shield badge COLORREF (RGB 245, 166, 35).</summary>
    public const uint ShieldTextColorRef = 0x0023A6F5u;
}

/// <summary>Filtering mode for the privacy-first keystroke visualizer.</summary>
public enum KeyVisualizerMode
{
    /// <summary>Default privacy mode: shows only modifier shortcuts and special navigation/function keys.</summary>
    ShortcutsOnly,

    /// <summary>Optional full mode: shows printable keys as well, still masked in sensitive windows.</summary>
    AllKeys,
}

/// <summary>One rendered keystroke capsule in the HUD.</summary>
public readonly record struct KeyCapsule(string KeyLabel, int RepeatCount, long LastSeenMs)
{
    /// <summary>Formats as <c>"Ctrl+C"</c> or <c>"Ctrl+C ×3"</c> when repeated consecutively.</summary>
    public string FormatDisplay() =>
        RepeatCount > 1
            ? string.Create(CultureInfo.InvariantCulture, $"{KeyLabel} \u00D7{RepeatCount}")
            : KeyLabel;
}

/// <summary>Normalized keyboard event delivered to <see cref="KeyVisualizerModel"/>.</summary>
/// <param name="KeyName">The key's label.</param>
/// <param name="Ctrl">A Ctrl key the user holds (not the one AltGr adds).</param>
/// <param name="Shift">A Shift key is held.</param>
/// <param name="Alt">An Alt key the user holds as a modifier (not AltGr).</param>
/// <param name="Win">A Windows key is held.</param>
/// <param name="IsSpecialKey">A function, navigation or editing key rather than a character key.</param>
/// <param name="AltGr">AltGr is held, so the key types a character.</param>
public readonly record struct KeystrokeInput(
    string KeyName,
    bool Ctrl,
    bool Shift,
    bool Alt,
    bool Win,
    bool IsSpecialKey,
    bool AltGr = false);

/// <summary>Integer screen rectangle for bottom-center HUD docking.</summary>
public readonly record struct KeyVisualizerBounds(int X, int Y, int Width, int Height);

/// <summary>Supported launcher actions for Keystroke Visualizer HUD.</summary>
public enum KeyVisualizerActionKind
{
    /// <summary>Toggle the keystroke visualizer HUD on or off.</summary>
    Toggle,

    /// <summary>Switch between ShortcutsOnly and AllKeys modes.</summary>
    ToggleMode,
}

/// <summary>Shared action metadata for Keystroke Visualizer HUD.</summary>
public static class KeyVisualizerAction
{
    /// <summary>Display title for toggling Keystroke Visualizer HUD.</summary>
    public const string ToggleTitle = "Toggle Keystroke Visualizer HUD";

    private const string ToggleIcon = "flash.key_visualizer.toggle";
    private const string ModeIcon = "flash.key_visualizer.mode";

    /// <summary>Creates the synthetic actions-panel entries for Keystroke Visualizer HUD.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('K', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Key Visualizer: Switch Mode",
                Footer: "Switch Mode",
                NamesFrontApp: false,
                Icon: ModeIcon),
        };

    /// <summary>Returns the matching action kind when <paramref name="action"/> is a Key Visualizer entry.</summary>
    public static KeyVisualizerActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => KeyVisualizerActionKind.Toggle,
            ModeIcon => KeyVisualizerActionKind.ToggleMode,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Keystroke Visualizer tests.</summary>
public interface IKeyVisualizerDriver
{
    /// <summary>Installs the low-level keyboard hook and prepares the HUD window.</summary>
    bool StartHook();

    /// <summary>Redraws or hides the floating HUD window based on current capsules/shield state.</summary>
    void RefreshHud();

    /// <summary>Unhooks the keyboard hook, stops timers, and destroys the HUD window and GDI objects.</summary>
    void StopHook();
}

/// <summary>Pure C# privacy-first keystroke filter, sensitive window shield, repeat merger, and expiry model.</summary>
public sealed class KeyVisualizerModel
{
    private readonly List<KeyCapsule> _capsules = new(KeyVisualizerMetrics.MaxCapsules);

    /// <summary>True when the visualizer hook is active (default false).</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Current capture mode (default <see cref="KeyVisualizerMode.ShortcutsOnly"/>).</summary>
    public KeyVisualizerMode Mode { get; private set; } = KeyVisualizerMode.ShortcutsOnly;

    /// <summary>True while the last keystroke occurred inside a sensitive window.</summary>
    public bool IsProtectedActive { get; private set; }

    /// <summary>Timestamp of the most recent protected shield activation.</summary>
    public long ProtectedUntilMs { get; private set; }

    /// <summary>Active keystroke capsules (at most 4, oldest to newest).</summary>
    public IReadOnlyList<KeyCapsule> Capsules => _capsules;

    /// <summary>True when the HUD currently has capsules or the <c>[Protected]</c> badge to display.</summary>
    public bool HasVisibleContent => IsEnabled && (IsProtectedActive || _capsules.Count > 0);

    /// <summary>
    /// Returns true when <paramref name="title"/> matches any sensitive credential, password manager,
    /// private browsing, or sign-in keyword, in any of the supported languages.
    /// </summary>
    public static bool IsSensitiveWindowTitle(string? title) => SensitiveTitles.Matches(title);

    /// <summary>Formats a concise status line (e.g. <c>"Key HUD · ShortcutsOnly"</c> or <c>"Key HUD · Off"</c>).</summary>
    public string FormatSummary()
    {
        if (!IsEnabled)
        {
            return "Key HUD \u00B7 Off";
        }
        var modeText = Mode == KeyVisualizerMode.AllKeys ? "All Keys" : "Shortcuts Only";
        return IsProtectedActive
            ? $"Key HUD \u00B7 {modeText} \u00B7 [Protected]"
            : $"Key HUD \u00B7 {modeText}";
    }

    /// <summary>Toggles the keystroke visualizer hook on or off.</summary>
    public bool Toggle(IKeyVisualizerDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        return IsEnabled ? !Disable(driver) : Enable(driver);
    }

    /// <summary>Enables the keystroke visualizer hook.</summary>
    public bool Enable(IKeyVisualizerDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!driver.StartHook())
        {
            IsEnabled = false;
            return false;
        }
        IsEnabled = true;
        driver.RefreshHud();
        return true;
    }

    /// <summary>Disables the hook and immediately clears all in-memory capsules.</summary>
    public bool Disable(IKeyVisualizerDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        IsProtectedActive = false;
        ProtectedUntilMs = 0;
        _capsules.Clear();
        driver.StopHook();
        return true;
    }

    /// <summary>Toggles between <see cref="KeyVisualizerMode.ShortcutsOnly"/> and <see cref="KeyVisualizerMode.AllKeys"/>.</summary>
    public KeyVisualizerMode ToggleMode(IKeyVisualizerDriver? driver = null)
    {
        Mode = Mode == KeyVisualizerMode.ShortcutsOnly
            ? KeyVisualizerMode.AllKeys
            : KeyVisualizerMode.ShortcutsOnly;
        driver?.RefreshHud();
        return Mode;
    }

    /// <summary>
    /// Processes a live keystroke while enforcing <see cref="Mode"/>; a key typed while
    /// <paramref name="isProtected"/> (a password field, a sensitive title, or an answer not yet known)
    /// only shows the <c>[Protected]</c> badge. Returns true if the HUD state changed.
    /// </summary>
    public bool RecordKey(
        KeystrokeInput input,
        bool isProtected,
        long nowMs,
        IKeyVisualizerDriver? driver = null)
    {
        if (!IsEnabled || string.IsNullOrWhiteSpace(input.KeyName))
        {
            return false;
        }

        if (isProtected)
        {
            _capsules.Clear();
            IsProtectedActive = true;
            ProtectedUntilMs = nowMs + KeyVisualizerMetrics.FadeDurationMs;
            driver?.RefreshHud();
            return true;
        }

        var hasModifier = input.Ctrl || input.Alt || input.Win || (input.Shift && input.IsSpecialKey);
        if (Mode == KeyVisualizerMode.ShortcutsOnly && !hasModifier && !input.IsSpecialKey)
        {
            return false;
        }

        IsProtectedActive = false;
        ProtectedUntilMs = 0;
        var label = FormatCombo(input);

        if (_capsules.Count > 0 && _capsules[^1].KeyLabel == label)
        {
            var last = _capsules[^1];
            _capsules[^1] = last with
            {
                RepeatCount = Math.Min(last.RepeatCount + 1, 99),
                LastSeenMs = nowMs,
            };
        }
        else
        {
            if (_capsules.Count >= KeyVisualizerMetrics.MaxCapsules)
            {
                _capsules.RemoveAt(0);
            }
            _capsules.Add(new KeyCapsule(label, 1, nowMs));
        }

        driver?.RefreshHud();
        return true;
    }

    /// <summary>Prunes capsules and protected badges older than <see cref="KeyVisualizerMetrics.FadeDurationMs"/>.</summary>
    public bool PruneExpired(long nowMs, IKeyVisualizerDriver? driver = null)
    {
        var changed = false;
        if (IsProtectedActive && nowMs >= ProtectedUntilMs)
        {
            IsProtectedActive = false;
            ProtectedUntilMs = 0;
            changed = true;
        }

        var before = _capsules.Count;
        _capsules.RemoveAll(c => nowMs - c.LastSeenMs >= KeyVisualizerMetrics.FadeDurationMs);
        if (_capsules.Count != before)
        {
            changed = true;
        }

        if (changed)
        {
            driver?.RefreshHud();
        }
        return changed;
    }

    /// <summary>Computes bottom-center docked HUD bounds inside <paramref name="workArea"/>.</summary>
    public static KeyVisualizerBounds BottomCenterBounds(KeyVisualizerBounds workArea)
    {
        var w = Math.Min(KeyVisualizerMetrics.HudWidthPx, Math.Max(240, workArea.Width - 32));
        var h = KeyVisualizerMetrics.HudHeightPx;
        var x = workArea.X + ((workArea.Width - w) / 2);
        var y = Math.Max(workArea.Y, workArea.Y + workArea.Height - h - KeyVisualizerMetrics.BottomMarginPx);
        return new KeyVisualizerBounds(x, y, w, h);
    }

    /// <summary>Unconditionally tears down the hook and clears in-memory state on shutdown.</summary>
    public void Shutdown(IKeyVisualizerDriver driver) => _ = Disable(driver);

    private static string FormatCombo(KeystrokeInput input)
    {
        var parts = new List<string>(6);
        if (input.AltGr)
        {
            parts.Add("AltGr");
        }
        if (input.Ctrl)
        {
            parts.Add("Ctrl");
        }
        if (input.Alt)
        {
            parts.Add("Alt");
        }
        if (input.Shift && (input.Ctrl || input.Alt || input.Win || input.IsSpecialKey))
        {
            parts.Add("Shift");
        }
        if (input.Win)
        {
            parts.Add("Win");
        }
        parts.Add(input.KeyName);
        return string.Join('+', parts);
    }
}
