using Flash.Core;
using Flash.Kit.HotKey;

namespace Flash.Kit.Actions;

/// <summary>One item of the actions panel: an entry of the core's action list for the row, as drawn.</summary>
/// <param name="Action">The core's entry.</param>
/// <param name="Title">The list's name for it, with the front app's name where the core allows it.</param>
/// <param name="Keycaps">The keycaps drawn at its right, in order; empty without a shortcut.</param>
/// <param name="Spoken">The shortcut in words, for screen readers; empty without a shortcut.</param>
public sealed record PanelAction(RowAction Action, string Title, IReadOnlyList<string> Keycaps, string Spoken)
{
    /// <summary>What it does.</summary>
    public RowActionKind Kind => Action.Kind;

    /// <summary>Drawn in the danger colour: entries that delete data, dismiss/hide items, or require confirmation.</summary>
    public bool IsDestructive =>
        Action.Destructive
        || Action.ConfirmTitle.Length > 0
        || Action.Kind is RowActionKind.DeleteClip
            or RowActionKind.DismissWhatsNew
            or RowActionKind.MoveToTrash
            or RowActionKind.UninstallApp
            or RowActionKind.DeleteCalcEntry
            or RowActionKind.DeleteRecentClips
            or RowActionKind.DeleteWebPage
            or RowActionKind.HideSuggestion
            or RowActionKind.ForceQuitApp
            or RowActionKind.CalendarDeleteEvent
            or RowActionKind.CalendarDeleteAll;

    /// <summary>Whether running this entry requires a confirmation dialog first.</summary>
    public bool NeedsConfirmation => Action.ConfirmTitle.Length > 0;

    /// <summary>Optional semantic token icon name from V3 action metadata.</summary>
    public string Icon => Action.Icon;

    /// <summary>Display text including optional V3 section prefix.</summary>
    public string DisplayTitle => Action.Section.Length > 0 ? $"{Action.Section} · {Title}" : Title;

    /// <summary>The screen-reader name: the title and its shortcut in words.</summary>
    public string AccessibleName => Spoken.Length == 0 ? Title : $"{Title}, {Spoken}";

    /// <summary>The item for <paramref name="action"/>; <paramref name="frontApp"/> is the app in front
    /// when the launcher showed, or null.</summary>
    public static PanelAction From(RowAction action, string? frontApp) =>
        new(action, RowActionText.WithFrontApp(action.Title, action, frontApp),
            RowActionText.Keycaps(action.Shortcut), RowActionText.Spoken(action.Shortcut));
}

/// <summary>What the footer names for the selected row: the Enter words, and the Ctrl+Enter words with
/// their keycaps when the row's list has them.</summary>
/// <param name="Enter">The Enter words, or null when the list names none.</param>
/// <param name="Alternate">The Ctrl+Enter words, or null.</param>
/// <param name="AlternateKeycaps">The alternate's keycaps.</param>
/// <param name="AlternateSpoken">The alternate's shortcut in words.</param>
public sealed record FooterWords(string? Enter, string? Alternate, IReadOnlyList<string> AlternateKeycaps, string AlternateSpoken)
{
    /// <summary>A footer that names nothing.</summary>
    public static readonly FooterWords None = new(null, null, [], "");

    /// <summary>The first activation of each pick with footer words, as the header defines the footer.</summary>
    public static FooterWords From(IReadOnlyList<RowAction> actions, string? frontApp)
    {
        var enter = actions.FirstOrDefault(a => a.Kind == RowActionKind.Activate && a.Pick == Pick.Primary && a.Footer.Length > 0);
        var alternate = actions.FirstOrDefault(a => a.Kind == RowActionKind.Activate && a.Pick == Pick.Alternate && a.Footer.Length > 0);
        return new FooterWords(
            enter is null ? null : RowActionText.WithFrontApp(enter.Footer, enter, frontApp),
            alternate is null ? null : RowActionText.WithFrontApp(alternate.Footer, alternate, frontApp),
            alternate is null ? [] : RowActionText.Keycaps(alternate.Shortcut),
            alternate is null ? "" : RowActionText.Spoken(alternate.Shortcut));
    }
}

/// <summary>How the app writes the core's shortcuts and names the front app. The core sends keys and
/// modifier roles, never text, so each app draws them in its own system's words.</summary>
public static class RowActionText
{
    /// <summary>The Enter keycap.</summary>
    public const string EnterCap = "↵";

    // The named keys' numbers in a Shortcut, as the wrapper's Shortcut documents them; the letters are
    // their upper-case codes.

    /// <summary>The number of Enter.</summary>
    public const uint EnterKey = 1;

    /// <summary>The number of Backspace.</summary>
    public const uint BackspaceKey = 2;

    /// <summary>The number of the up arrow.</summary>
    public const uint UpKey = 3;

    /// <summary>The number of the down arrow.</summary>
    public const uint DownKey = 4;

    /// <summary>The number of Tab.</summary>
    public const uint TabKey = 19;

    /// <summary>The number of Space.</summary>
    public const uint SpaceKey = 20;

    /// <summary>The number of F1 (F1..F12 occupy 0x101..0x10C).</summary>
    public const uint F1Key = 0x101;

    /// <summary>The keycaps of a shortcut, modifiers first; empty without one.</summary>
    public static IReadOnlyList<string> Keycaps(Shortcut? shortcut)
    {
        if (shortcut is not { } s)
        {
            return [];
        }
        var caps = new List<string>(4);
        if (s.Primary)
        {
            caps.Add("Ctrl");
        }
        if (s.Shift)
        {
            caps.Add("Shift");
        }
        if (s.Alt)
        {
            caps.Add("Alt");
        }
        caps.Add(KeyCap(s.Key));
        return caps;
    }

    /// <summary>The shortcut in words for a screen reader; empty without one.</summary>
    public static string Spoken(Shortcut? shortcut)
    {
        if (shortcut is not { } s)
        {
            return "";
        }
        var words = new List<string>(4);
        if (s.Primary)
        {
            words.Add("Control");
        }
        if (s.Shift)
        {
            words.Add("Shift");
        }
        if (s.Alt)
        {
            words.Add("Alt");
        }
        words.Add(KeyWord(s.Key));
        return string.Join(' ', words);
    }

    /// <summary>The core's text with the front app's name, where the entry lets the app name it; the
    /// name never goes back to the core and is never logged.</summary>
    public static string WithFrontApp(string text, RowAction action, string? frontApp) =>
        action.NamesFrontApp && !string.IsNullOrWhiteSpace(frontApp) ? $"{text} to {frontApp}" : text;

    /// <summary>The shortcut a key press makes, or null for a key no shortcut can use.</summary>
    /// <param name="virtualKey">The Windows virtual-key code.</param>
    /// <param name="control">Ctrl is down.</param>
    /// <param name="shift">Shift is down.</param>
    /// <param name="alt">Alt is down.</param>
    public static Shortcut? FromKey(int virtualKey, bool control, bool shift, bool alt)
    {
        uint? key = virtualKey switch
        {
            VkReturn => EnterKey,
            VkBack => BackspaceKey,
            VkTab => TabKey,
            VkSpace => SpaceKey,
            VkUp => UpKey,
            VkDown => DownKey,
            >= '0' and <= '9' => (uint)virtualKey,
            // The letter keys' codes are their upper-case ASCII letters, as the core numbers them.
            >= 'A' and <= 'Z' => (uint)virtualKey,
            >= VkF1 and <= VkF12 => F1Key + (uint)(virtualKey - VkF1),
            _ => null,
        };
        return key is { } k ? new Shortcut(k, control, shift, alt) : null;
    }

    // Virtual-key codes as WinUser.h defines them.
    private const int VkBack = 0x08;
    private const int VkTab = 0x09;
    private const int VkReturn = 0x0D;
    private const int VkSpace = 0x20;
    private const int VkUp = 0x26;
    private const int VkDown = 0x28;
    private const int VkF1 = 0x70;
    private const int VkF12 = 0x7B;

    private static string KeyCap(uint key) => key switch
    {
        EnterKey => EnterCap,
        BackspaceKey => "Backspace",
        UpKey => "↑",
        DownKey => "↓",
        5 => "←",
        6 => "→",
        7 => "Del",
        8 => "Home",
        9 => "End",
        10 => "PgUp",
        11 => "PgDn",
        12 => ",",
        13 => ".",
        14 => "/",
        15 => "-",
        16 => "=",
        17 => "[",
        18 => "]",
        TabKey => "Tab",
        SpaceKey => "Space",
        >= F1Key and <= F1Key + 11 => $"F{key - F1Key + 1}",
        _ => ((char)key).ToString(),
    };

    private static string KeyWord(uint key) => key switch
    {
        EnterKey => "Enter",
        BackspaceKey => "Backspace",
        UpKey => "Up",
        DownKey => "Down",
        5 => "Left",
        6 => "Right",
        7 => "Del",
        8 => "Home",
        9 => "End",
        10 => "Page Up",
        11 => "Page Down",
        12 => "Comma",
        13 => "Period",
        14 => "Slash",
        15 => "Minus",
        16 => "Equal",
        17 => "Left Bracket",
        18 => "Right Bracket",
        TabKey => "Tab",
        SpaceKey => "Space",
        >= F1Key and <= F1Key + 11 => $"F{key - F1Key + 1}",
        _ => ((char)key).ToString(),
    };
}

/// <summary>The launcher's own keys, which the recorder refuses so a command hotkey never takes them.</summary>
public static class LauncherKeys
{
    /// <summary>Enter, Ctrl+Enter and Ctrl+K.</summary>
    public static IReadOnlyList<Combo> Reserved { get; } =
    [
        new(HotKeyModifiers.None, "Enter"),
        new(HotKeyModifiers.Control, "Enter"),
        new(HotKeyModifiers.Control, "KeyK"),
    ];
}
