using Flash.Kit.HotKey;

namespace Flash.Kit.Settings;

/// <summary>The shortcuts that already answer a combo: the command hotkeys and the launcher's.</summary>
/// <param name="Hotkeys">Every command hotkey as the core lists it.</param>
/// <param name="Launcher">The launcher's combo, or null when it cannot be read.</param>
/// <param name="TitleOf">The title of an item key, or null when unknown.</param>
public sealed record ShortcutClaims(
    IReadOnlyList<(string Combo, string ItemKey)> Hotkeys,
    Combo? Launcher,
    Func<string, string?> TitleOf);

/// <summary>
/// The checks a recorded combo passes after the recorder's own refusals, in the order the Settings pages
/// run them: another shortcut of Flash first (the core refuses a combo twice, so that line is red), then
/// a trial registration (red), then the shortcuts Windows answers itself, which a hotkey still registers
/// over (an amber line, and the combo is kept). Each check gives the line the user reads, or null.
/// </summary>
public static class ShortcutCheck
{
    /// <summary>The line when another item holds the combo and its title is unknown.</summary>
    public const string TakenText = "Already assigned to another shortcut";

    /// <summary>The line when the launcher opens with the combo.</summary>
    public const string LauncherText = "Flash opens with this shortcut";

    /// <summary>The line when another app registered the combo first.</summary>
    public const string AnotherAppText = "Used by another app";

    /// <summary>The line when Windows answers the combo too.</summary>
    public const string SystemText = "Windows also uses this shortcut";

    // The window-wide shortcuts of Windows' own list that the recorder's reserved list lets through: the
    // active window's menu, window cycling, the task view, the IME toggle, Windows Sandbox's way back to
    // the host, refresh, moving between a window's parts, the menu bar and the context menu.
    private static readonly Combo[] _system =
    [
        new(HotKeyModifiers.Alt, "Space"),
        new(HotKeyModifiers.Alt, "Escape"),
        new(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Tab"),
        new(HotKeyModifiers.Control, "Space"),
        new(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Insert"),
        new(HotKeyModifiers.None, "F5"),
        new(HotKeyModifiers.None, "F6"),
        new(HotKeyModifiers.None, "F10"),
        new(HotKeyModifiers.Shift, "F10"),
    ];

    /// <summary>The red line when the launcher or another item holds <paramref name="combo"/>; null when it is
    /// free or already <paramref name="itemKey"/>'s own.</summary>
    public static string? Conflict(Combo combo, string itemKey, ShortcutClaims claims)
    {
        ArgumentNullException.ThrowIfNull(combo);
        ArgumentNullException.ThrowIfNull(claims);
        if (claims.Launcher == combo)
        {
            return LauncherText;
        }
        foreach (var (text, owner) in claims.Hotkeys)
        {
            if (Combo.Parse(text) == combo && !string.Equals(owner, itemKey, StringComparison.Ordinal))
            {
                var title = claims.TitleOf(owner);
                return title is { Length: > 0 } ? $"Already assigned to {title}" : TakenText;
            }
        }
        return null;
    }

    /// <summary>The red line for a trial registration that failed (1409: another app holds the combo), or
    /// null for 0.</summary>
    public static string? Trial(int error) => error switch
    {
        0 => null,
        HotKeyCenter.ErrorHotkeyAlreadyRegistered => AnotherAppText,
        _ => $"could not be registered (error {error})",
    };

    /// <summary>The amber line when Windows answers <paramref name="combo"/> itself, else null.</summary>
    public static string? SystemOverlap(Combo combo)
    {
        ArgumentNullException.ThrowIfNull(combo);
        if (combo.Code == ComboRules.PrintScreenCode && (combo.Modifiers & ~HotKeyModifiers.NoRepeat) == HotKeyModifiers.None)
        {
            return PrintScreenText;
        }
        return Array.IndexOf(_system, combo) >= 0 ? SystemText : null;
    }

    /// <summary>The amber line under a bare Print Screen: Windows may open its own capture on that key first.</summary>
    public const string PrintScreenText =
        "Windows may take Print Screen first: turn off \u201CUse the Print screen key to open screen capture\u201D in Settings \u203A Accessibility \u203A Keyboard.";
}
