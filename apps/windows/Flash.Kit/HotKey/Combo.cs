using System.Text;

namespace Flash.Kit.HotKey;

/// <summary>Modifier flags with the values RegisterHotKey takes.</summary>
[Flags]
public enum HotKeyModifiers : uint
{
    /// <summary>No modifier.</summary>
    None = 0,
    /// <summary>MOD_ALT.</summary>
    Alt = 0x0001,
    /// <summary>MOD_CONTROL.</summary>
    Control = 0x0002,
    /// <summary>MOD_SHIFT.</summary>
    Shift = 0x0004,
    /// <summary>MOD_WIN.</summary>
    Win = 0x0008,
    /// <summary>MOD_NOREPEAT: auto-repeat yields no extra notifications.</summary>
    NoRepeat = 0x4000,
}

/// <summary>Why a combo setting could not be used.</summary>
public enum ComboError
{
    /// <summary>The setting is not a TOML basic string.</summary>
    NotAString,
    /// <summary>The text is not a combo in the core's canonical form.</summary>
    Malformed,
}

/// <summary>
/// A launcher shortcut in the core's canonical form: modifiers in the order ctrl, alt, shift, cmd, then
/// one key code. On Windows cmd is the Windows key.
/// </summary>
public sealed record Combo(HotKeyModifiers Modifiers, string Code)
{
    private static readonly (string Name, HotKeyModifiers Flag, string Display)[] _order =
    [
        ("ctrl", HotKeyModifiers.Control, "Ctrl"),
        ("alt", HotKeyModifiers.Alt, "Alt"),
        ("shift", HotKeyModifiers.Shift, "Shift"),
        ("cmd", HotKeyModifiers.Win, "Win"),
    ];

    /// <summary>The flags to register: the modifiers plus MOD_NOREPEAT.</summary>
    public HotKeyModifiers RegisterFlags => Modifiers | HotKeyModifiers.NoRepeat;

    /// <summary>The combo in Windows terms, such as "Alt+Space"; every text that names a combo uses it.</summary>
    public string Display
    {
        get
        {
            var text = new StringBuilder();
            foreach (var (_, flag, display) in _order)
            {
                if (Modifiers.HasFlag(flag))
                {
                    text.Append(display).Append('+');
                }
            }
            return text.Append(KeyName(Code)).ToString();
        }
    }

    /// <summary>The combo as its keycap reads while the Hyper key is on: a combo whose modifiers are exactly
    /// <paramref name="hyperMask"/> reads "✦+K"; any other combo, or no mask, reads as <see cref="Display"/>.</summary>
    public string DisplayWithHyper(HotKeyModifiers? hyperMask) =>
        hyperMask is { } mask && mask != HotKeyModifiers.None && (Modifiers & ~HotKeyModifiers.NoRepeat) == mask
            ? "✦+" + KeyName(Code)
            : Display;

    /// <summary>The core's canonical text, such as "ctrl+alt+shift+F10".</summary>
    public string Canonical
    {
        get
        {
            var text = new StringBuilder();
            foreach (var (name, flag, _) in _order)
            {
                if (Modifiers.HasFlag(flag))
                {
                    text.Append(name).Append('+');
                }
            }
            return text.Append(Code).ToString();
        }
    }

    /// <summary>The canonical text as a TOML basic string, quotes and backslashes escaped.</summary>
    public string SettingFragment => "\"" + Canonical.Replace("\\", "\\\\", StringComparison.Ordinal).Replace("\"", "\\\"", StringComparison.Ordinal) + "\"";

    /// <summary>Parses canonical combo text such as "alt+Space".</summary>
    public static Combo? Parse(string text)
    {
        if (string.IsNullOrEmpty(text) || text.Any(char.IsWhiteSpace))
        {
            return null;
        }
        var parts = text.Split('+');
        var code = parts[^1];
        if (code.Length == 0)
        {
            return null;
        }
        var mods = HotKeyModifiers.None;
        var next = 0;
        foreach (var name in parts[..^1])
        {
            var at = Array.FindIndex(_order, next, o => o.Name == name);
            if (at < 0)
            {
                // Unknown, repeated or out of order: the core only stores canonical text.
                return null;
            }
            mods |= _order[at].Flag;
            next = at + 1;
        }
        return new Combo(mods, code);
    }

    /// <summary>The value of a setting fragment: only a TOML basic string ("alt+Space") is accepted, with
    /// its quote and backslash escapes; anything else is an error.</summary>
    public static (Combo? Combo, ComboError? Error) FromSettingFragment(string fragment)
    {
        var text = Unquote(fragment.Trim());
        if (text is null)
        {
            return (null, ComboError.NotAString);
        }
        return Parse(text) is { } combo ? (combo, null) : (null, ComboError.Malformed);
    }

    private static string? Unquote(string s)
    {
        if (s.Length < 2 || s[0] != '"' || s[^1] != '"')
        {
            return null;
        }
        var text = new StringBuilder();
        for (var i = 1; i < s.Length - 1; i++)
        {
            var c = s[i];
            if (c == '"')
            {
                return null;
            }
            if (c == '\\')
            {
                if (i + 1 >= s.Length - 1 || s[i + 1] is not ('"' or '\\'))
                {
                    return null;
                }
                c = s[++i];
            }
            text.Append(c);
        }
        return text.ToString();
    }

    // Key names as the keyboard prints them, for the texts the user reads.
    private static string KeyName(string code) => code switch
    {
        _ when code.StartsWith("Key", StringComparison.Ordinal) && code.Length == 4 => code[3..],
        _ when code.StartsWith("Digit", StringComparison.Ordinal) && code.Length == 6 => code[5..],
        _ when code.StartsWith("Numpad", StringComparison.Ordinal) && code.Length == 7 => "Num " + code[6..],
        "Escape" => "Esc",
        "Delete" => "Del",
        "Insert" => "Ins",
        "PrintScreen" => "PrtSc",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        _ => code,
    };
}
