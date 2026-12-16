using Flash.Kit.Actions;

namespace Flash.Kit.Icons;

/// <summary>The colour family of a rounded-square icon badge; each maps to a pair of <c>color.iconTone</c>
/// gradient tokens, the same families the Mac app paints.</summary>
public enum BadgeTone
{
    /// <summary>Calendar, capture and search.</summary>
    Coral,

    /// <summary>Clipboard, account and security.</summary>
    Indigo,

    /// <summary>Snippets, monitors and updates.</summary>
    Emerald,

    /// <summary>Notes, calculator and packages.</summary>
    Amber,

    /// <summary>Commands, windows and theming.</summary>
    Violet,

    /// <summary>Quicklinks, web and network.</summary>
    Sky,

    /// <summary>Files, folders and contacts.</summary>
    Azure,

    /// <summary>Timers, media and colour.</summary>
    Rose,

    /// <summary>Dictation, MCP and developer tools.</summary>
    Teal,

    /// <summary>Emoji, bookmarks and tasks.</summary>
    Gold,

    /// <summary>General, system and advanced settings.</summary>
    Slate,

    /// <summary>AI, plugins and the store.</summary>
    Magenta,
}

/// <summary>
/// Which badge tone a settings page, a command or a launcher row gets. One table for every surface, so a
/// command keeps its colour from the launcher to the Commands page, and both apps agree on a family's colour.
/// </summary>
public static class BadgeTones
{
    /// <summary>The tone of the settings page <paramref name="pageId"/>; an unknown page is slate.</summary>
    public static BadgeTone ForSettingsPage(string pageId) => pageId switch
    {
        "general" => BadgeTone.Slate,
        "appearance" => BadgeTone.Rose,
        "desktop_shell" => BadgeTone.Sky,
        "account" => BadgeTone.Indigo,
        "commands" => BadgeTone.Violet,
        "theme_studio" => BadgeTone.Violet,
        "widgets" => BadgeTone.Violet,
        "ai" => BadgeTone.Magenta,
        "mcp" => BadgeTone.Teal,
        "dictation" => BadgeTone.Teal,
        "clipboard" => BadgeTone.Indigo,
        "snippets" => BadgeTone.Emerald,
        "quicklinks" => BadgeTone.Sky,
        "files" => BadgeTone.Azure,
        "plugins" => BadgeTone.Magenta,
        "advanced" => BadgeTone.Slate,
        "calendar" => BadgeTone.Coral,
        "timers" => BadgeTone.Rose,
        _ => BadgeTone.Slate,
    };

    /// <summary>The tone of a launcher row of <paramref name="kind"/>: a command by its icon key, any other row
    /// by its kind.</summary>
    public static BadgeTone ForRow(ushort kind, string iconKey) =>
        kind == RecordKinds.Command ? ForIconKey(iconKey) ?? BadgeTone.Violet : ForKind(kind);

    /// <summary>The tone of a Commands page row by its item key (<c>plugin:rest</c>); an app, plugin or unknown
    /// item falls back to its source's tone.</summary>
    public static BadgeTone ForCommandItem(string itemKey, BadgeTone fallback)
    {
        var colon = itemKey.IndexOf(':', StringComparison.Ordinal);
        var plugin = colon < 0 ? "" : itemKey[..colon];
        var rest = itemKey[(colon + 1)..];
        return plugin switch
        {
            "commands" => ForIconKey(rest) ?? BadgeTone.Violet,
            "quicklinks" => ForKind(RecordKinds.Quicklink),
            "snippets" => ForKind(RecordKinds.Snippet),
            "files" => ForKind(RecordKinds.File),
            _ => fallback,
        };
    }

    // Prefix families first, then the single keys a family would colour wrongly.
    private static BadgeTone? ForIconKey(string key)
    {
        if (key.Length == 0)
        {
            return null;
        }
        if (key is "system.monitor" or "tool.battery_health")
        {
            return BadgeTone.Emerald;
        }
        if (key is "tool.snap_zones" or "tool.visual_switcher" or "tool.focus_dim")
        {
            return BadgeTone.Violet;
        }
        if (key is "tool.screen_recorder" or "tool.audio_mixer" or "tool.ambient_noise" or "tool.floating_timer")
        {
            return BadgeTone.Rose;
        }
        if (key is "tool.color_loupe")
        {
            return BadgeTone.Rose;
        }
        if (key is "tool.screen_ocr" or "tool.screen_draw" or "tool.pin_overlay")
        {
            return BadgeTone.Coral;
        }
        if (key is "calculator.history")
        {
            return BadgeTone.Amber;
        }
        foreach (var (prefix, tone) in _prefixes)
        {
            if (key.StartsWith(prefix, StringComparison.Ordinal))
            {
                return tone;
            }
        }
        return null;
    }

    private static readonly (string Prefix, BadgeTone Tone)[] _prefixes =
    [
        ("clipboard.", BadgeTone.Indigo),
        ("calendar.", BadgeTone.Coral),
        ("store.", BadgeTone.Magenta),
        ("plugins.", BadgeTone.Magenta),
        ("capture.", BadgeTone.Coral),
        ("screenshots.", BadgeTone.Coral),
        ("files.", BadgeTone.Azure),
        ("projects.", BadgeTone.Azure),
        ("obsidian.", BadgeTone.Violet),
        ("browsers.", BadgeTone.Sky),
        ("browser.", BadgeTone.Sky),
        ("web.", BadgeTone.Sky),
        ("translate.", BadgeTone.Sky),
        ("define.", BadgeTone.Sky),
        ("timers.", BadgeTone.Rose),
        ("notes.", BadgeTone.Amber),
        ("tasks.", BadgeTone.Gold),
        ("dev.", BadgeTone.Teal),
        ("shell.", BadgeTone.Teal),
        ("security.", BadgeTone.Indigo),
        ("network.", BadgeTone.Sky),
        ("net.", BadgeTone.Sky),
        ("wifi.", BadgeTone.Sky),
        ("bluetooth.", BadgeTone.Sky),
        ("system.", BadgeTone.Slate),
        ("processes.", BadgeTone.Slate),
        ("apps.", BadgeTone.Slate),
        ("navigation.", BadgeTone.Violet),
        ("workspaces.", BadgeTone.Violet),
        ("windows.", BadgeTone.Violet),
        ("hyper.", BadgeTone.Violet),
        ("media.", BadgeTone.Rose),
        ("audio.", BadgeTone.Rose),
        ("color.", BadgeTone.Rose),
        ("emoji.", BadgeTone.Gold),
        ("snippets.", BadgeTone.Emerald),
        ("quicklinks.", BadgeTone.Sky),
        ("dictation.", BadgeTone.Teal),
        ("ai.", BadgeTone.Magenta),
        ("mcp.", BadgeTone.Teal),
        ("studio.", BadgeTone.Violet),
        ("migrator.", BadgeTone.Emerald),
        ("text.", BadgeTone.Teal),
        ("tool.", BadgeTone.Teal),
        ("flash.", BadgeTone.Slate),
    ];

    private static BadgeTone ForKind(ushort kind) => kind switch
    {
        RecordKinds.Clip or RecordKinds.PasswordItem => BadgeTone.Indigo,
        RecordKinds.Plugin or RecordKinds.PluginItem => BadgeTone.Magenta,
        RecordKinds.CalendarEvent => BadgeTone.Coral,
        RecordKinds.Calculator or RecordKinds.Package or RecordKinds.Note or RecordKinds.AppNote or RecordKinds.FlashNote => BadgeTone.Amber,
        RecordKinds.Snippet or RecordKinds.SystemStat or RecordKinds.Process => BadgeTone.Emerald,
        RecordKinds.Quicklink or RecordKinds.WebPage or RecordKinds.Tab or RecordKinds.IpAddress or RecordKinds.SpeedResult
            or RecordKinds.BluetoothDevice or RecordKinds.WifiNetwork => BadgeTone.Sky,
        RecordKinds.File or RecordKinds.Folder or RecordKinds.FileSelection or RecordKinds.Project or RecordKinds.Contact => BadgeTone.Azure,
        RecordKinds.Window or RecordKinds.MenuItem or RecordKinds.Bang => BadgeTone.Violet,
        RecordKinds.Timer or RecordKinds.Screenshot or RecordKinds.Track or RecordKinds.AudioDevice => BadgeTone.Rose,
        RecordKinds.Emoji or RecordKinds.Bookmark or RecordKinds.Reminder or RecordKinds.FlashTask => BadgeTone.Gold,
        RecordKinds.GitRepo or RecordKinds.SshHost or RecordKinds.DevTester or RecordKinds.Script or RecordKinds.TextAction
            or RecordKinds.Generator => BadgeTone.Teal,
        RecordKinds.SettingsPane => BadgeTone.Slate,
        _ => BadgeTone.Indigo,
    };
}
