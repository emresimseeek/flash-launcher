namespace Flash.Kit.HotKey;

/// <summary>Whether a combo types a character on the current layout (Ctrl+Alt is AltGr on many layouts).</summary>
public interface IComboCharacters
{
    /// <summary>True when the key with Ctrl and Alt held produces a character.</summary>
    bool TypesCharacter(Combo combo);
}

/// <summary>
/// The combos Flash never registers, checked when the recorder takes a combo and again when any combo is
/// registered, so a hand edit of config.toml cannot bind one either. Flash injects Ctrl+V itself, and the
/// rest are the launcher's, the panel's, the settings window's or the system's own keys.
/// </summary>
public static class ComboRules
{
    /// <summary>The refusal for a reserved combo.</summary>
    public const string ReservedText = "Flash or Windows needs this shortcut";
    /// <summary>The refusal for a key without a modifier.</summary>
    public const string NeedsModifierText = "Add Ctrl, Alt or Shift";
    /// <summary>The refusal for F12.</summary>
    public const string F12Text = "Windows keeps F12 for debuggers";
    /// <summary>The refusal for a Windows-key combo.</summary>
    public const string WinText = "Windows keeps shortcuts with the Windows key for itself";
    /// <summary>The refusal for a key outside the table.</summary>
    public const string UnsupportedText = "This key is not supported";
    /// <summary>The refusal for a combo that types a character.</summary>
    public const string CharacterText = "This shortcut types a character on your keyboard layout";

    private static readonly Combo[] _reserved =
    [
        .. "KeyC KeyV KeyX KeyZ KeyY KeyA KeyW KeyK Comma Enter Escape".Split(' ').Select(c => new Combo(HotKeyModifiers.Control, c)),
        new(HotKeyModifiers.Alt, "F4"),
        new(HotKeyModifiers.Alt, "Tab"),
        new(HotKeyModifiers.Control | HotKeyModifiers.Shift, "Escape"),
        new(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Delete"),
    ];

    /// <summary>Why <paramref name="combo"/> cannot be registered, or null. <paramref name="actionShortcuts"/>
    /// are the shortcuts of the actions panel's current source. <paramref name="hyperMask"/> is the Hyper key's
    /// modifier set while it is on: a combo with exactly those modifiers is the Hyper key's own and may hold Win.</summary>
    public static string? Refusal(Combo combo, IEnumerable<Combo> actionShortcuts, IComboCharacters? characters, HotKeyModifiers hyperMask = HotKeyModifiers.None)
    {
        if (combo.Code == "F12")
        {
            return F12Text;
        }
        var isHyper = hyperMask != HotKeyModifiers.None && (combo.Modifiers & ~HotKeyModifiers.NoRepeat) == hyperMask;
        if (isHyper)
        {
            return KeyCodes.For(combo.Code) is KeyTarget.Unsupported ? UnsupportedText : null;
        }
        if (combo.Modifiers.HasFlag(HotKeyModifiers.Win))
        {
            return WinText;
        }
        if (KeyCodes.For(combo.Code) is KeyTarget.Unsupported)
        {
            return UnsupportedText;
        }
        if (_reserved.Contains(combo) || actionShortcuts.Contains(combo))
        {
            return ReservedText;
        }
        var altGr = HotKeyModifiers.Control | HotKeyModifiers.Alt;
        if ((combo.Modifiers & altGr) == altGr && characters?.TypesCharacter(combo) == true)
        {
            return CharacterText;
        }
        return null;
    }

    /// <summary>The recorder's own first check: a key alone is only a shortcut when it is F1-F24 or Print Screen.</summary>
    public static string? RecorderRefusal(Combo combo, IEnumerable<Combo> actionShortcuts, IComboCharacters? characters, HotKeyModifiers hyperMask = HotKeyModifiers.None)
    {
        var modifiers = combo.Modifiers & (HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Shift | HotKeyModifiers.Win);
        if (modifiers == HotKeyModifiers.None && !IsFunctionKey(combo.Code) && combo.Code != PrintScreenCode)
        {
            return NeedsModifierText;
        }
        return Refusal(combo, actionShortcuts, characters, hyperMask);
    }

    /// <summary>The Print Screen key's code; it may stand alone, so a screen capture can take it over.</summary>
    public const string PrintScreenCode = "PrintScreen";

    private static bool IsFunctionKey(string code) =>
        code.Length is 2 or 3 && code[0] == 'F' && int.TryParse(code.AsSpan(1), out var n) && n is >= 1 and <= 24;
}
