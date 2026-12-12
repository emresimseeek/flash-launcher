namespace Flash.Kit.Paste;

/// <summary>The paste keys one app gets (<c>[paste] app_shortcuts</c>). The setting values are the Mac's; on
/// Windows the primary modifier is Ctrl, so <c>cmd_v</c> and <c>ctrl_v</c> both mean Ctrl+V.</summary>
public enum AppPasteMode
{
    /// <summary>Ctrl+V (<c>cmd_v</c>, the default).</summary>
    CtrlV,
    /// <summary>Ctrl+Shift+V as "paste and match style" (<c>cmd_shift_v</c>).</summary>
    CtrlShiftVMatchStyle,
    /// <summary>Ctrl+Shift+V for terminals and editors that bind Ctrl+V elsewhere (<c>ctrl_shift_v</c>).</summary>
    CtrlShiftV,
    /// <summary>Shift+Insert, the older paste key some consoles still prefer (<c>shift_insert</c>).</summary>
    ShiftInsert,
    /// <summary>Typed as Unicode key events; the clipboard is never touched (<c>type</c>).</summary>
    Type,
}

/// <summary>Reading, writing and sending <see cref="AppPasteMode"/>.</summary>
public static class AppPasteModes
{
    /// <summary>Longer text is pasted with Ctrl+V instead: typing it would hold the user's keys back too long.</summary>
    public const int TypeCharLimit = 1_000;

    /// <summary>VK_INSERT.</summary>
    public const ushort VkInsert = VirtualKeys.Insert;

    /// <summary>The modes the core accepts, in the order the Settings picker lists them.</summary>
    public static IReadOnlyList<AppPasteMode> Choices { get; } =
        [AppPasteMode.CtrlV, AppPasteMode.CtrlShiftVMatchStyle, AppPasteMode.CtrlShiftV, AppPasteMode.ShiftInsert, AppPasteMode.Type];

    /// <summary>The mode a setting value names, or null when it names none.</summary>
    public static AppPasteMode? Parse(string? value) => value switch
    {
        "cmd_v" or "ctrl_v" => AppPasteMode.CtrlV,
        "cmd_shift_v" => AppPasteMode.CtrlShiftVMatchStyle,
        "ctrl_shift_v" => AppPasteMode.CtrlShiftV,
        "shift_insert" => AppPasteMode.ShiftInsert,
        "type" => AppPasteMode.Type,
        _ => null,
    };

    /// <summary>The value written to the core; only spellings the core's check accepts.</summary>
    public static string Value(AppPasteMode mode) => mode switch
    {
        AppPasteMode.CtrlShiftVMatchStyle => "cmd_shift_v",
        AppPasteMode.CtrlShiftV => "ctrl_shift_v",
        AppPasteMode.Type => "type",
        AppPasteMode.ShiftInsert => "shift_insert",
        _ => "cmd_v",
    };

    /// <summary>The label the Settings picker shows.</summary>
    public static string Title(AppPasteMode mode) => mode switch
    {
        AppPasteMode.CtrlShiftVMatchStyle => "Ctrl+Shift+V (match style)",
        AppPasteMode.CtrlShiftV => "Ctrl+Shift+V",
        AppPasteMode.ShiftInsert => "Shift+Insert",
        AppPasteMode.Type => "Type text",
        _ => "Ctrl+V",
    };

    /// <summary>The mode for the first of <paramref name="ids"/> that has a rule (app ids compare without case);
    /// unknown values and unlisted apps get Ctrl+V.</summary>
    public static AppPasteMode Resolve(IReadOnlyDictionary<string, string> rules, params string?[] ids)
    {
        ArgumentNullException.ThrowIfNull(rules);
        foreach (var id in ids)
        {
            if (string.IsNullOrEmpty(id))
            {
                continue;
            }
            foreach (var (key, value) in rules)
            {
                if (string.Equals(key, id, StringComparison.OrdinalIgnoreCase))
                {
                    return Parse(value) ?? AppPasteMode.CtrlV;
                }
            }
        }
        return AppPasteMode.CtrlV;
    }

    /// <summary>Whether <paramref name="text"/> is short enough to type.</summary>
    public static bool CanType(string text) => !string.IsNullOrEmpty(text) && text.Length <= TypeCharLimit;

    /// <summary>The paste keys' down and up for <paramref name="mode"/> (Type pastes with Ctrl+V when it falls back).</summary>
    public static IReadOnlyList<KeyStroke> PasteKeys(AppPasteMode mode) => mode switch
    {
        AppPasteMode.CtrlShiftV or AppPasteMode.CtrlShiftVMatchStyle =>
        [
            new(VirtualKeys.Control, false), new(VirtualKeys.Shift, false), new(VirtualKeys.V, false),
            new(VirtualKeys.V, true), new(VirtualKeys.Shift, true), new(VirtualKeys.Control, true),
        ],
        AppPasteMode.ShiftInsert =>
        [
            new(VirtualKeys.Shift, false), new(VkInsert, false), new(VkInsert, true), new(VirtualKeys.Shift, true),
        ],
        _ => [new(VirtualKeys.Control, false), new(VirtualKeys.V, false), new(VirtualKeys.V, true), new(VirtualKeys.Control, true)],
    };

    /// <summary>One Unicode key down and up per UTF-16 unit, as KEYEVENTF_UNICODE takes them; a surrogate pair
    /// goes as its two units, which the receiving window joins.</summary>
    public static IReadOnlyList<KeyStroke> TypeKeys(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var strokes = new List<KeyStroke>(text.Length * 2);
        foreach (var c in text)
        {
            // A newline is typed as Return: a Unicode CR or LF lands as nothing in many edit controls.
            if (c == '\r')
            {
                continue;
            }
            if (c == '\n')
            {
                strokes.Add(new(VkReturn, false));
                strokes.Add(new(VkReturn, true));
                continue;
            }
            strokes.Add(new(0, false, c));
            strokes.Add(new(0, true, c));
        }
        return strokes;
    }

    private const ushort VkReturn = 0x0D;
}
